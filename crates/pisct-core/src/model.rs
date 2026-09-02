use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    num::NonZeroU32,
    num::NonZeroU64,
    str::FromStr,
};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

use crate::error::{CoreError, ErrorKind, Phase, Result};
use crate::limits::CoreLimits;
use crate::path::{EntityKind, PlanningPath, ProjectPath, RevisionPath, RoleAttemptPath};

pub use crate::workflow::ActionKind;

const MAX_NAME_BYTES: usize = 64;
const MAX_FINDING_TEXT_BYTES: usize = 16 * 1024;

fn validate_canonical_name(label: &str, value: &str) -> Result<()> {
    if value.is_empty() {
        return Err(CoreError::message(
            ErrorKind::InvalidInput,
            Phase::Normalize,
            format!("{label} cannot be empty"),
        ));
    }
    if value.len() > MAX_NAME_BYTES {
        return Err(CoreError::message(
            ErrorKind::ResourceLimit,
            Phase::Normalize,
            format!("{label} cannot exceed {MAX_NAME_BYTES} bytes"),
        ));
    }
    let bytes = value.as_bytes();
    if !bytes[0].is_ascii_lowercase() && !bytes[0].is_ascii_digit() {
        return Err(CoreError::message(
            ErrorKind::InvalidInput,
            Phase::Normalize,
            format!("{label} must start with a lowercase ASCII letter or digit"),
        ));
    }
    if !bytes[bytes.len() - 1].is_ascii_lowercase() && !bytes[bytes.len() - 1].is_ascii_digit() {
        return Err(CoreError::message(
            ErrorKind::InvalidInput,
            Phase::Normalize,
            format!("{label} must end with a lowercase ASCII letter or digit"),
        ));
    }
    if !bytes.iter().all(|byte| {
        byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
    }) {
        return Err(CoreError::message(
            ErrorKind::InvalidInput,
            Phase::Normalize,
            format!("{label} must contain only lowercase ASCII letters, digits, '-' or '_'"),
        ));
    }
    Ok(())
}

macro_rules! canonical_name {
    ($name:ident, $label:literal, $documentation:literal) => {
        #[doc = $documentation]
        #[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
        pub struct $name(Box<str>);

        impl $name {
            /// Constructs the name only when it is already canonical.
            pub fn new(value: impl Into<Box<str>>) -> Result<Self> {
                let value = value.into();
                validate_canonical_name($label, &value)?;
                Ok(Self(value))
            }

            /// Borrows the canonical spelling.
            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }

            /// Consumes the name without copying its text.
            #[must_use]
            pub fn into_boxed_str(self) -> Box<str> {
                self.0
            }
        }

        impl AsRef<str> for $name {
            fn as_ref(&self) -> &str {
                self.as_str()
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str(self.as_str())
            }
        }

        impl FromStr for $name {
            type Err = CoreError;

            fn from_str(value: &str) -> Result<Self> {
                Self::new(value)
            }
        }

        impl Serialize for $name {
            fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
            where
                S: Serializer,
            {
                serializer.serialize_str(self.as_str())
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
            where
                D: Deserializer<'de>,
            {
                Self::new(Box::<str>::deserialize(deserializer)?).map_err(de::Error::custom)
            }
        }
    };
}

canonical_name!(
    WorkspaceName,
    "workspace name",
    "A portable canonical workspace name."
);
canonical_name!(
    RepositoryName,
    "repository name",
    "A stable canonical repository name within one workspace."
);
canonical_name!(
    ProfileName,
    "profile name",
    "A canonical compiled role-profile name."
);

macro_rules! positive_u32 {
    ($name:ident, $documentation:literal) => {
        #[doc = $documentation]
        #[derive(
            Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize,
        )]
        #[serde(transparent)]
        pub struct $name(NonZeroU32);

        impl $name {
            /// The first value in this monotonic identity space.
            pub const INITIAL: Self = Self(NonZeroU32::MIN);

            /// Constructs a positive value.
            pub fn new(value: u32) -> Result<Self> {
                NonZeroU32::new(value).map_or_else(
                    || {
                        Err(CoreError::message(
                            ErrorKind::InvalidInput,
                            Phase::Normalize,
                            concat!(stringify!($name), " must be positive"),
                        ))
                    },
                    |value| Ok(Self(value)),
                )
            }

            /// Returns the positive integer representation.
            #[must_use]
            pub const fn get(self) -> u32 {
                self.0.get()
            }

            /// Advances without wrapping the integer range.
            #[must_use]
            pub const fn checked_next(self) -> Option<Self> {
                match self.get().checked_add(1) {
                    Some(value) => match NonZeroU32::new(value) {
                        Some(value) => Some(Self(value)),
                        None => None,
                    },
                    None => None,
                }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.get().fmt(formatter)
            }
        }
    };
}

macro_rules! positive_u64 {
    ($name:ident, $documentation:literal) => {
        #[doc = $documentation]
        #[derive(
            Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize,
        )]
        #[serde(transparent)]
        pub struct $name(NonZeroU64);

        impl $name {
            /// The first value in this monotonic identity space.
            pub const INITIAL: Self = Self(NonZeroU64::MIN);

            /// Constructs a positive value.
            pub fn new(value: u64) -> Result<Self> {
                NonZeroU64::new(value).map_or_else(
                    || {
                        Err(CoreError::message(
                            ErrorKind::InvalidInput,
                            Phase::Normalize,
                            concat!(stringify!($name), " must be positive"),
                        ))
                    },
                    |value| Ok(Self(value)),
                )
            }

            /// Returns the positive integer representation.
            #[must_use]
            pub const fn get(self) -> u64 {
                self.0.get()
            }

            /// Advances without wrapping the integer range.
            #[must_use]
            pub const fn checked_next(self) -> Option<Self> {
                match self.get().checked_add(1) {
                    Some(value) => match NonZeroU64::new(value) {
                        Some(value) => Some(Self(value)),
                        None => None,
                    },
                    None => None,
                }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.get().fmt(formatter)
            }
        }
    };
}

positive_u64!(ProjectEpoch, "A project-local persisted mutation epoch.");
positive_u32!(
    ProjectRevision,
    "A published project-scoped planning revision."
);
positive_u64!(DraftRevision, "A stale-guarded mutable draft revision.");
positive_u32!(AttemptNumber, "A monotonic W/R attempt number.");
positive_u32!(
    FindingNumber,
    "A finding number local to one review attempt."
);
positive_u32!(
    EffectAttemptNumber,
    "A monotonic external-effect checkout number."
);

/// Role that owns a path-scoped agent attempt.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RoleKind {
    Worker,
    Reviewer,
}

impl RoleKind {
    /// Returns the canonical role-attempt path prefix.
    #[must_use]
    pub const fn prefix(self) -> char {
        match self {
            Self::Worker => 'W',
            Self::Reviewer => 'R',
        }
    }
}

/// Authority class that may perform one declared workflow action.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutorKind {
    Worker,
    Reviewer,
    ExternalEffect,
    Coordinator,
}

impl ExecutorKind {
    /// Returns the role required by a role-owned executor.
    #[must_use]
    pub const fn role(self) -> Option<RoleKind> {
        match self {
            Self::Worker => Some(RoleKind::Worker),
            Self::Reviewer => Some(RoleKind::Reviewer),
            Self::ExternalEffect | Self::Coordinator => None,
        }
    }
}

/// Reusable verification tier selected by the compiled lifecycle.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum VerificationProfile {
    None,
    Task,
    Cycle,
    Initiative,
    Project,
}

/// One compiled role profile and its only valid role.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RoleProfile {
    name: ProfileName,
    role: RoleKind,
}

impl RoleProfile {
    #[must_use]
    pub const fn new(name: ProfileName, role: RoleKind) -> Self {
        Self { name, role }
    }

    #[must_use]
    pub const fn name(&self) -> &ProfileName {
        &self.name
    }

    #[must_use]
    pub const fn role(&self) -> RoleKind {
        self.role
    }
}

/// Closed relationship between an older and newer planning identity.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LineageKind {
    Supersedes,
    Reopens,
    Remediates,
    SplitFrom,
    MergedFrom,
}

/// Stable category of an immutable review finding.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FindingKind {
    Correctness,
    Planning,
    Verification,
    Scope,
    Safety,
    Process,
    Architecture,
}

/// Remediation direction identified by an architectural review.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ArchitecturalChangeKind {
    Consolidation,
    Decomposition,
}

/// Whether a finding blocks its reviewed transition.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FindingSeverity {
    Advisory,
    Blocking,
}

/// Immutable nonempty review-finding text.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct FindingText(Box<str>);

impl FindingText {
    /// Preserves exact LF-normalized Markdown text after intrinsic validation.
    pub fn new(value: impl Into<Box<str>>) -> Result<Self> {
        let value = value.into();
        if value.is_empty() || value.trim() != &*value {
            return Err(CoreError::message(
                ErrorKind::InvalidInput,
                Phase::Normalize,
                "finding text must be nonempty with no surrounding whitespace",
            ));
        }
        if value.len() > MAX_FINDING_TEXT_BYTES {
            return Err(CoreError::message(
                ErrorKind::ResourceLimit,
                Phase::Normalize,
                format!("finding text cannot exceed {MAX_FINDING_TEXT_BYTES} bytes"),
            ));
        }
        if value.contains('\0') || value.contains('\r') {
            return Err(CoreError::message(
                ErrorKind::InvalidInput,
                Phase::Normalize,
                "finding text must be UTF-8 Markdown with LF line endings",
            ));
        }
        Ok(Self(value))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for FindingText {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for FindingText {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for FindingText {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        Self::new(Box::<str>::deserialize(deserializer)?).map_err(de::Error::custom)
    }
}

/// Verdict of a correctness or planning review.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewVerdict {
    Accepted,
    ChangesRequested,
    Blocked,
}

/// Initiative-closure architectural review verdict.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ArchitecturalReviewVerdict {
    Clean,
    Report,
    ReportWithEscalations,
    Blocked,
}

/// Read-only disposition of one disputed finding.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AdjudicationVerdict {
    Uphold,
    Dismiss,
}

/// How a coordinator binds one blocking finding to authorized follow-up work.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ResolutionKind {
    SameVersionRetry,
    ConfirmedReplacement,
    Remediation,
}

/// Terminal submission state for one checked-out external effect.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectStatus {
    Succeeded,
    Failed,
    Blocked,
    Interrupted,
}

/// Immutable identity of one published project-scoped candidate.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CandidateReference {
    project: ProjectPath,
    revision: ProjectRevision,
}

impl CandidateReference {
    #[must_use]
    pub const fn new(project: ProjectPath, revision: ProjectRevision) -> Self {
        Self { project, revision }
    }

    #[must_use]
    pub const fn project(self) -> ProjectPath {
        self.project
    }

    #[must_use]
    pub const fn revision(self) -> ProjectRevision {
        self.revision
    }
}

/// One exact predecessor edge in an accepted task or cycle graph.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
pub struct Dependency {
    predecessor: RevisionPath,
    dependent: RevisionPath,
}

impl Dependency {
    /// Constructs a same-cycle task edge or same-sequence cycle edge.
    pub fn new(predecessor: RevisionPath, dependent: RevisionPath) -> Result<Self> {
        let valid_scope = match (predecessor.path(), dependent.path()) {
            (PlanningPath::Task(left), PlanningPath::Task(right)) => left.cycle() == right.cycle(),
            (PlanningPath::Cycle(left), PlanningPath::Cycle(right)) => {
                left.sequence() == right.sequence()
            }
            _ => false,
        };
        if !valid_scope {
            return Err(invalid(
                "dependencies must connect tasks in one cycle or cycles in one sequence",
            ));
        }
        if predecessor == dependent {
            return Err(invalid("a dependency cannot point to itself"));
        }
        Ok(Self {
            predecessor,
            dependent,
        })
    }

    #[must_use]
    pub const fn predecessor(self) -> RevisionPath {
        self.predecessor
    }

    #[must_use]
    pub const fn dependent(self) -> RevisionPath {
        self.dependent
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DependencyWire {
    predecessor: RevisionPath,
    dependent: RevisionPath,
}

impl<'de> Deserialize<'de> for Dependency {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = DependencyWire::deserialize(deserializer)?;
        Self::new(value.predecessor, value.dependent).map_err(de::Error::custom)
    }
}

/// One immutable, project-local planning lineage edge.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
pub struct Lineage {
    kind: LineageKind,
    source: RevisionPath,
    target: RevisionPath,
    established_in: ProjectRevision,
}

impl Lineage {
    /// Constructs an intrinsically valid edge. Graph ordering and acyclicity are
    /// checked contextually against the complete accepted project revision.
    pub fn new(
        kind: LineageKind,
        source: RevisionPath,
        target: RevisionPath,
        established_in: ProjectRevision,
    ) -> Result<Self> {
        if source.path().project() != target.path().project() {
            return Err(invalid("lineage cannot cross project boundaries"));
        }
        if source == target {
            return Err(invalid("lineage source and target must differ"));
        }
        match kind {
            LineageKind::Supersedes | LineageKind::Reopens => {
                if source.path() != target.path() || source.version() >= target.version() {
                    return Err(invalid(
                        "supersedes and reopens require a newer version of the same path",
                    ));
                }
            }
            LineageKind::SplitFrom | LineageKind::MergedFrom => {
                if source.path() == target.path() || source.path().kind() != target.path().kind() {
                    return Err(invalid(
                        "split and merge lineage require distinct paths of the same kind",
                    ));
                }
            }
            LineageKind::Remediates => {}
        }
        Ok(Self {
            kind,
            source,
            target,
            established_in,
        })
    }

    #[must_use]
    pub const fn kind(self) -> LineageKind {
        self.kind
    }

    #[must_use]
    pub const fn source(self) -> RevisionPath {
        self.source
    }

    #[must_use]
    pub const fn target(self) -> RevisionPath {
        self.target
    }

    #[must_use]
    pub const fn established_in(self) -> ProjectRevision {
        self.established_in
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LineageWire {
    kind: LineageKind,
    source: RevisionPath,
    target: RevisionPath,
    established_in: ProjectRevision,
}

impl<'de> Deserialize<'de> for Lineage {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = LineageWire::deserialize(deserializer)?;
        Self::new(value.kind, value.source, value.target, value.established_in)
            .map_err(de::Error::custom)
    }
}

/// Checks one immutable-revision graph without recursion.
pub(crate) fn revision_graph_is_acyclic(
    edges: impl IntoIterator<Item = (RevisionPath, RevisionPath)>,
) -> bool {
    let mut incoming = BTreeMap::<RevisionPath, usize>::new();
    let mut outgoing = BTreeMap::<RevisionPath, Vec<RevisionPath>>::new();
    for (source, target) in edges {
        incoming.entry(source).or_default();
        *incoming.entry(target).or_default() += 1;
        outgoing.entry(source).or_default().push(target);
    }
    let mut ready = incoming
        .iter()
        .filter_map(|(node, degree)| (*degree == 0).then_some(*node))
        .collect::<BTreeSet<_>>();
    let mut visited = 0usize;
    while let Some(node) = ready.pop_first() {
        visited += 1;
        for target in outgoing.get(&node).into_iter().flatten() {
            let degree = incoming
                .get_mut(target)
                .expect("every graph target is initialized above");
            *degree -= 1;
            if *degree == 0 {
                ready.insert(*target);
            }
        }
    }
    visited == incoming.len()
}

/// Checks canonical project-local lineage against its exact accepted project
/// generation. An absent generation admits only an empty lineage set.
pub(crate) fn lineage_is_contextually_valid(
    lineage: &[Lineage],
    project: ProjectPath,
    accepted_generation: Option<u32>,
) -> bool {
    let Some(accepted_generation) = accepted_generation else {
        return lineage.is_empty();
    };
    !lineage.windows(2).any(|pair| pair[0] >= pair[1])
        && lineage.iter().all(|edge| {
            edge.source().path().project() == project
                && edge.target().path().project() == project
                && edge.established_in().get() <= accepted_generation
        })
        && revision_graph_is_acyclic(lineage.iter().map(|edge| (edge.source(), edge.target())))
}

/// One immutable typed finding returned by a reviewer.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Finding {
    number: FindingNumber,
    kind: FindingKind,
    severity: FindingSeverity,
    subject: RevisionPath,
    text: FindingText,
}

impl Finding {
    #[must_use]
    pub const fn new(
        number: FindingNumber,
        kind: FindingKind,
        severity: FindingSeverity,
        subject: RevisionPath,
        text: FindingText,
    ) -> Self {
        Self {
            number,
            kind,
            severity,
            subject,
            text,
        }
    }

    #[must_use]
    pub const fn number(&self) -> FindingNumber {
        self.number
    }

    #[must_use]
    pub const fn kind(&self) -> FindingKind {
        self.kind
    }

    #[must_use]
    pub const fn severity(&self) -> FindingSeverity {
        self.severity
    }

    #[must_use]
    pub const fn subject(&self) -> RevisionPath {
        self.subject
    }

    #[must_use]
    pub const fn text(&self) -> &FindingText {
        &self.text
    }
}

/// One architectural-review finding and its required remediation direction.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ArchitecturalFinding {
    change_kind: ArchitecturalChangeKind,
    finding: Finding,
}

impl ArchitecturalFinding {
    #[must_use]
    pub const fn new(change_kind: ArchitecturalChangeKind, finding: Finding) -> Self {
        Self {
            change_kind,
            finding,
        }
    }

    #[must_use]
    pub const fn change_kind(&self) -> ArchitecturalChangeKind {
        self.change_kind
    }

    #[must_use]
    pub const fn finding(&self) -> &Finding {
        &self.finding
    }

    #[must_use]
    pub const fn number(&self) -> FindingNumber {
        self.finding.number()
    }

    #[must_use]
    pub const fn kind(&self) -> FindingKind {
        self.finding.kind()
    }

    #[must_use]
    pub const fn severity(&self) -> FindingSeverity {
        self.finding.severity()
    }

    #[must_use]
    pub const fn subject(&self) -> RevisionPath {
        self.finding.subject()
    }

    #[must_use]
    pub const fn text(&self) -> &FindingText {
        self.finding.text()
    }
}

/// Exact immutable identity of a finding within one reviewer attempt.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
pub struct FindingReference {
    review: RoleAttemptPath,
    number: FindingNumber,
}

impl FindingReference {
    pub fn new(review: RoleAttemptPath, number: FindingNumber) -> Result<Self> {
        if review.role() != RoleKind::Reviewer {
            return Err(invalid("a finding must belong to a reviewer attempt"));
        }
        Ok(Self { review, number })
    }

    #[must_use]
    pub const fn review(self) -> RoleAttemptPath {
        self.review
    }

    #[must_use]
    pub const fn number(self) -> FindingNumber {
        self.number
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FindingReferenceWire {
    review: RoleAttemptPath,
    number: FindingNumber,
}

impl<'de> Deserialize<'de> for FindingReference {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = FindingReferenceWire::deserialize(deserializer)?;
        Self::new(value.review, value.number).map_err(de::Error::custom)
    }
}

/// Immutable correctness or planning review decision.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ReviewDecision {
    attempt: RoleAttemptPath,
    verdict: ReviewVerdict,
    findings: Box<[Finding]>,
}

impl ReviewDecision {
    pub fn new(
        attempt: RoleAttemptPath,
        verdict: ReviewVerdict,
        findings: impl Into<Box<[Finding]>>,
        limits: &CoreLimits,
    ) -> Result<Self> {
        if attempt.role() != RoleKind::Reviewer {
            return Err(invalid("a review decision requires a reviewer attempt"));
        }
        let findings = findings.into();
        validate_findings(attempt, &findings, limits)?;
        let has_blocking = findings
            .iter()
            .any(|finding| finding.severity() == FindingSeverity::Blocking);
        match verdict {
            ReviewVerdict::Accepted if has_blocking => {
                return Err(invalid(
                    "an accepted review cannot retain blocking findings",
                ));
            }
            ReviewVerdict::ChangesRequested if !has_blocking => {
                return Err(invalid(
                    "changes_requested requires at least one blocking finding",
                ));
            }
            ReviewVerdict::Blocked if has_blocking => {
                return Err(invalid(
                    "a blocked review cannot allocate blocking findings",
                ));
            }
            ReviewVerdict::Accepted | ReviewVerdict::ChangesRequested | ReviewVerdict::Blocked => {}
        }
        Ok(Self {
            attempt,
            verdict,
            findings,
        })
    }

    #[must_use]
    pub const fn attempt(&self) -> RoleAttemptPath {
        self.attempt
    }

    #[must_use]
    pub const fn verdict(&self) -> ReviewVerdict {
        self.verdict
    }

    #[must_use]
    pub fn findings(&self) -> &[Finding] {
        &self.findings
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReviewDecisionWire {
    attempt: RoleAttemptPath,
    verdict: ReviewVerdict,
    findings: Box<[Finding]>,
}

impl<'de> Deserialize<'de> for ReviewDecision {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = ReviewDecisionWire::deserialize(deserializer)?;
        Self::new(
            value.attempt,
            value.verdict,
            value.findings,
            &CoreLimits::intrinsic_decode(),
        )
        .map_err(de::Error::custom)
    }
}

/// Immutable initiative architectural-review decision.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ArchitecturalReviewDecision {
    attempt: RoleAttemptPath,
    verdict: ArchitecturalReviewVerdict,
    findings: Box<[ArchitecturalFinding]>,
}

impl ArchitecturalReviewDecision {
    pub fn new(
        attempt: RoleAttemptPath,
        verdict: ArchitecturalReviewVerdict,
        findings: impl Into<Box<[ArchitecturalFinding]>>,
        limits: &CoreLimits,
    ) -> Result<Self> {
        if attempt.role() != RoleKind::Reviewer
            || attempt.revision().path().kind() != EntityKind::Initiative
        {
            return Err(invalid(
                "an architectural-review decision requires a reviewer attempt on an initiative",
            ));
        }
        let findings = findings.into();
        validate_architectural_findings(attempt, &findings, limits)?;
        let has_blocking = findings
            .iter()
            .any(|finding| finding.severity() == FindingSeverity::Blocking);
        match verdict {
            ArchitecturalReviewVerdict::Clean if !findings.is_empty() => {
                return Err(invalid(
                    "a clean architectural review cannot contain findings",
                ));
            }
            ArchitecturalReviewVerdict::Report if findings.is_empty() || has_blocking => {
                return Err(invalid(
                    "an architectural-review report requires advisory findings and no escalations",
                ));
            }
            ArchitecturalReviewVerdict::ReportWithEscalations if !has_blocking => {
                return Err(invalid(
                    "report_with_escalations requires a blocking finding",
                ));
            }
            ArchitecturalReviewVerdict::Blocked if has_blocking => {
                return Err(invalid(
                    "a blocked architectural review cannot allocate escalation findings",
                ));
            }
            ArchitecturalReviewVerdict::Clean
            | ArchitecturalReviewVerdict::Report
            | ArchitecturalReviewVerdict::ReportWithEscalations
            | ArchitecturalReviewVerdict::Blocked => {}
        }
        Ok(Self {
            attempt,
            verdict,
            findings,
        })
    }

    #[must_use]
    pub const fn attempt(&self) -> RoleAttemptPath {
        self.attempt
    }

    #[must_use]
    pub const fn verdict(&self) -> ArchitecturalReviewVerdict {
        self.verdict
    }

    #[must_use]
    pub fn findings(&self) -> &[ArchitecturalFinding] {
        &self.findings
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ArchitecturalReviewDecisionWire {
    attempt: RoleAttemptPath,
    verdict: ArchitecturalReviewVerdict,
    findings: Box<[ArchitecturalFinding]>,
}

impl<'de> Deserialize<'de> for ArchitecturalReviewDecision {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = ArchitecturalReviewDecisionWire::deserialize(deserializer)?;
        Self::new(
            value.attempt,
            value.verdict,
            value.findings,
            &CoreLimits::intrinsic_decode(),
        )
        .map_err(de::Error::custom)
    }
}

/// Immutable read-only disposition of one disputed finding.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
pub struct AdjudicationDecision {
    attempt: RoleAttemptPath,
    finding: FindingReference,
    verdict: AdjudicationVerdict,
}

impl AdjudicationDecision {
    pub fn new(
        attempt: RoleAttemptPath,
        finding: FindingReference,
        verdict: AdjudicationVerdict,
    ) -> Result<Self> {
        if attempt.role() != RoleKind::Reviewer {
            return Err(invalid("adjudication requires a reviewer attempt"));
        }
        if attempt.revision() != finding.review().revision() {
            return Err(invalid(
                "adjudication must target the exact revision reviewed by the disputed finding",
            ));
        }
        Ok(Self {
            attempt,
            finding,
            verdict,
        })
    }

    #[must_use]
    pub const fn attempt(self) -> RoleAttemptPath {
        self.attempt
    }

    #[must_use]
    pub const fn finding(self) -> FindingReference {
        self.finding
    }

    #[must_use]
    pub const fn verdict(self) -> AdjudicationVerdict {
        self.verdict
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AdjudicationDecisionWire {
    attempt: RoleAttemptPath,
    finding: FindingReference,
    verdict: AdjudicationVerdict,
}

impl<'de> Deserialize<'de> for AdjudicationDecision {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = AdjudicationDecisionWire::deserialize(deserializer)?;
        Self::new(value.attempt, value.finding, value.verdict).map_err(de::Error::custom)
    }
}

/// Project-local resolution of one exact blocking finding.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct FindingResolution {
    finding: FindingReference,
    kind: ResolutionKind,
    targets: Box<[RevisionPath]>,
}

impl FindingResolution {
    pub fn new(
        finding: FindingReference,
        kind: ResolutionKind,
        targets: impl Into<Box<[RevisionPath]>>,
        limits: &CoreLimits,
    ) -> Result<Self> {
        let targets = targets.into();
        if targets.is_empty() {
            return Err(invalid("a finding resolution requires at least one target"));
        }
        if targets.len() > limits.max_remediation_targets() {
            return Err(resource_limit("finding resolution target limit exceeded"));
        }
        if targets.windows(2).any(|pair| pair[0] >= pair[1]) {
            return Err(invalid(
                "finding resolution targets must be strictly sorted and unique",
            ));
        }
        let project = finding.review().revision().path().project();
        if targets
            .iter()
            .any(|target| target.path().project() != project)
        {
            return Err(invalid(
                "finding resolution cannot cross project boundaries",
            ));
        }
        if kind == ResolutionKind::SameVersionRetry && targets.len() != 1 {
            return Err(invalid(
                "same-version retry requires exactly one project-local target",
            ));
        }
        Ok(Self {
            finding,
            kind,
            targets,
        })
    }

    #[must_use]
    pub const fn finding(&self) -> FindingReference {
        self.finding
    }

    #[must_use]
    pub const fn kind(&self) -> ResolutionKind {
        self.kind
    }

    #[must_use]
    pub fn targets(&self) -> &[RevisionPath] {
        &self.targets
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FindingResolutionWire {
    finding: FindingReference,
    kind: ResolutionKind,
    targets: Box<[RevisionPath]>,
}

impl<'de> Deserialize<'de> for FindingResolution {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = FindingResolutionWire::deserialize(deserializer)?;
        Self::new(
            value.finding,
            value.kind,
            value.targets,
            &CoreLimits::intrinsic_decode(),
        )
        .map_err(de::Error::custom)
    }
}

/// One explicit checkout of an external operation.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
pub struct EffectCheckout {
    target: RevisionPath,
    action: ActionKind,
    attempt: EffectAttemptNumber,
}

impl EffectCheckout {
    /// Constructs a checkout only for an action active in this binary.
    pub fn new(
        target: RevisionPath,
        action: ActionKind,
        attempt: EffectAttemptNumber,
    ) -> Result<Self> {
        let Some(spec) = crate::workflow::action_spec(action) else {
            return Err(invalid("external effect action is not active"));
        };
        Self::validate(target, action, attempt, spec)
    }

    /// Reconstructs persisted history for a known action, including inactive actions.
    pub(crate) fn from_known(
        target: RevisionPath,
        action: ActionKind,
        attempt: EffectAttemptNumber,
    ) -> Result<Self> {
        let Some(spec) = crate::workflow::known_action_spec(action) else {
            return Err(invalid("external effect action is not declared"));
        };
        Self::validate(target, action, attempt, spec)
    }

    fn validate(
        target: RevisionPath,
        action: ActionKind,
        attempt: EffectAttemptNumber,
        spec: &crate::workflow::ActionSpec,
    ) -> Result<Self> {
        if spec.executor() != ExecutorKind::ExternalEffect
            || !spec.target().matches(target.path().kind())
        {
            return Err(invalid("external effect has the wrong target kind"));
        }
        Ok(Self {
            target,
            action,
            attempt,
        })
    }

    #[must_use]
    pub const fn target(self) -> RevisionPath {
        self.target
    }

    #[must_use]
    pub const fn action(self) -> ActionKind {
        self.action
    }

    #[must_use]
    pub const fn attempt(self) -> EffectAttemptNumber {
        self.attempt
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EffectCheckoutWire {
    target: RevisionPath,
    action: ActionKind,
    attempt: EffectAttemptNumber,
}

impl<'de> Deserialize<'de> for EffectCheckout {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = EffectCheckoutWire::deserialize(deserializer)?;
        Self::from_known(value.target, value.action, value.attempt).map_err(de::Error::custom)
    }
}

/// Terminal result of one exact checked-out effect.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EffectOutcome {
    checkout: EffectCheckout,
    status: EffectStatus,
}

impl EffectOutcome {
    #[must_use]
    pub const fn new(checkout: EffectCheckout, status: EffectStatus) -> Self {
        Self { checkout, status }
    }

    #[must_use]
    pub const fn checkout(self) -> EffectCheckout {
        self.checkout
    }

    #[must_use]
    pub const fn status(self) -> EffectStatus {
        self.status
    }
}

fn validate_findings(
    attempt: RoleAttemptPath,
    findings: &[Finding],
    limits: &CoreLimits,
) -> Result<()> {
    if findings.len() > limits.max_findings_per_review() {
        return Err(resource_limit("review finding limit exceeded"));
    }
    if findings
        .windows(2)
        .any(|pair| pair[0].number() >= pair[1].number())
    {
        return Err(invalid(
            "review findings must be strictly sorted by number and unique",
        ));
    }
    let project = attempt.revision().path().project();
    if findings
        .iter()
        .any(|finding| finding.subject().path().project() != project)
    {
        return Err(invalid("review findings cannot cross project boundaries"));
    }
    Ok(())
}

fn validate_architectural_findings(
    attempt: RoleAttemptPath,
    findings: &[ArchitecturalFinding],
    limits: &CoreLimits,
) -> Result<()> {
    if findings.len() > limits.max_findings_per_review() {
        return Err(resource_limit("review finding limit exceeded"));
    }
    if findings
        .windows(2)
        .any(|pair| pair[0].number() >= pair[1].number())
    {
        return Err(invalid(
            "review findings must be strictly sorted by number and unique",
        ));
    }
    let project = attempt.revision().path().project();
    if findings
        .iter()
        .any(|finding| finding.subject().path().project() != project)
    {
        return Err(invalid("review findings cannot cross project boundaries"));
    }
    Ok(())
}

fn invalid(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::InvalidInput, Phase::Normalize, message)
}

fn resource_limit(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::ResourceLimit, Phase::Normalize, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn revision(path: &str) -> RevisionPath {
        path.parse().expect("revision")
    }

    fn reviewer(path: &str) -> RoleAttemptPath {
        path.parse().expect("reviewer attempt")
    }

    #[test]
    fn names_are_portable_canonical_slugs() {
        assert_eq!(
            WorkspaceName::new("surgeist-layout")
                .expect("valid")
                .as_str(),
            "surgeist-layout"
        );
        for invalid in ["", "Upper", "ends-", "has space", "naive.cafe"] {
            assert!(WorkspaceName::new(invalid).is_err(), "accepted {invalid:?}");
        }
    }

    #[test]
    fn positive_revisions_never_admit_zero_or_wrap() {
        assert!(DraftRevision::new(0).is_err());
        assert_eq!(DraftRevision::INITIAL.get(), 1);
        assert_eq!(
            DraftRevision::INITIAL.checked_next().expect("next").get(),
            2
        );
        assert!(
            DraftRevision::new(u64::MAX)
                .expect("positive")
                .checked_next()
                .is_none()
        );
    }

    #[test]
    fn role_prefixes_are_exact() {
        assert_eq!(RoleKind::Worker.prefix(), 'W');
        assert_eq!(RoleKind::Reviewer.prefix(), 'R');
    }

    #[test]
    fn strict_deserialization_rechecks_intrinsic_validity() {
        assert!(serde_json::from_str::<WorkspaceName>("\"Not_Canonical\"").is_err());
        assert!(serde_json::from_str::<DraftRevision>("0").is_err());
        assert!(serde_json::from_str::<FindingText>("\" padded \"").is_err());
        assert!(
            serde_json::from_str::<RoleProfile>(
                r#"{"name":"worker","role":"worker","extra":true}"#
            )
            .is_err()
        );
    }

    #[test]
    fn architectural_change_kinds_have_closed_canonical_wire_forms() {
        assert_eq!(
            serde_json::to_string(&ArchitecturalChangeKind::Consolidation)
                .expect("serialize consolidation"),
            r#""consolidation""#
        );
        assert_eq!(
            serde_json::to_string(&ArchitecturalChangeKind::Decomposition)
                .expect("serialize decomposition"),
            r#""decomposition""#
        );
        let retired_term = ["sp", "rawl"].concat();
        let retired_value = serde_json::to_string(&retired_term).expect("retired wire value");
        assert!(serde_json::from_str::<ArchitecturalChangeKind>(&retired_value).is_err());
        assert!(serde_json::from_str::<FindingKind>(&retired_value).is_err());
        let retired_action =
            serde_json::to_string(&format!("{retired_term}_review")).expect("retired action value");
        assert!(serde_json::from_str::<ActionKind>(&retired_action).is_err());

        let value = ArchitecturalFinding::new(
            ArchitecturalChangeKind::Consolidation,
            Finding::new(
                FindingNumber::INITIAL,
                FindingKind::Architecture,
                FindingSeverity::Advisory,
                revision("P01/I01/V01"),
                FindingText::new("Two validators own the same invariant.").expect("text"),
            ),
        );
        let mut wire = serde_json::to_value(&value).expect("serialize finding");
        wire.as_object_mut().expect("object").remove("change_kind");
        assert!(serde_json::from_value::<ArchitecturalFinding>(wire).is_err());

        let mut wire = serde_json::to_value(&value).expect("serialize finding");
        wire["change_kind"] = serde_json::Value::String("unknown".to_owned());
        assert!(serde_json::from_value::<ArchitecturalFinding>(wire).is_err());

        let mut wire = serde_json::to_value(&value).expect("serialize finding");
        wire["extra"] = serde_json::Value::Bool(true);
        assert!(serde_json::from_value::<ArchitecturalFinding>(wire).is_err());
    }

    #[test]
    fn architectural_review_verdicts_depend_on_severity_not_direction() {
        let attempt = reviewer("P01/I01/V01/R01");
        let finding = |number, change_kind, severity| {
            ArchitecturalFinding::new(
                change_kind,
                Finding::new(
                    FindingNumber::new(number).expect("finding number"),
                    FindingKind::Architecture,
                    severity,
                    revision("P01/I01/V01"),
                    FindingText::new(format!("Architectural finding {number}."))
                        .expect("finding text"),
                ),
            )
        };
        for change_kind in [
            ArchitecturalChangeKind::Consolidation,
            ArchitecturalChangeKind::Decomposition,
        ] {
            assert!(
                ArchitecturalReviewDecision::new(
                    attempt,
                    ArchitecturalReviewVerdict::Report,
                    vec![finding(1, change_kind, FindingSeverity::Advisory)],
                    &CoreLimits::default(),
                )
                .is_ok()
            );
            assert!(
                ArchitecturalReviewDecision::new(
                    attempt,
                    ArchitecturalReviewVerdict::ReportWithEscalations,
                    vec![finding(1, change_kind, FindingSeverity::Blocking)],
                    &CoreLimits::default(),
                )
                .is_ok()
            );
        }
        assert!(
            ArchitecturalReviewDecision::new(
                attempt,
                ArchitecturalReviewVerdict::Clean,
                vec![finding(
                    1,
                    ArchitecturalChangeKind::Consolidation,
                    FindingSeverity::Advisory,
                )],
                &CoreLimits::default(),
            )
            .is_err()
        );
        assert!(
            ArchitecturalReviewDecision::new(
                attempt,
                ArchitecturalReviewVerdict::Blocked,
                vec![finding(
                    1,
                    ArchitecturalChangeKind::Decomposition,
                    FindingSeverity::Blocking,
                )],
                &CoreLimits::default(),
            )
            .is_err()
        );

        let unsorted = vec![
            finding(
                2,
                ArchitecturalChangeKind::Consolidation,
                FindingSeverity::Advisory,
            ),
            finding(
                1,
                ArchitecturalChangeKind::Decomposition,
                FindingSeverity::Advisory,
            ),
        ];
        assert!(
            ArchitecturalReviewDecision::new(
                attempt,
                ArchitecturalReviewVerdict::Report,
                unsorted,
                &CoreLimits::default(),
            )
            .is_err()
        );

        let duplicate = vec![
            finding(
                1,
                ArchitecturalChangeKind::Consolidation,
                FindingSeverity::Advisory,
            ),
            finding(
                1,
                ArchitecturalChangeKind::Decomposition,
                FindingSeverity::Advisory,
            ),
        ];
        assert!(
            ArchitecturalReviewDecision::new(
                attempt,
                ArchitecturalReviewVerdict::Report,
                duplicate,
                &CoreLimits::default(),
            )
            .is_err()
        );

        let cross_project = ArchitecturalFinding::new(
            ArchitecturalChangeKind::Decomposition,
            Finding::new(
                FindingNumber::INITIAL,
                FindingKind::Architecture,
                FindingSeverity::Advisory,
                revision("P02/I01/V01"),
                FindingText::new("This subject belongs to another project.").expect("text"),
            ),
        );
        assert!(
            ArchitecturalReviewDecision::new(
                attempt,
                ArchitecturalReviewVerdict::Report,
                vec![cross_project],
                &CoreLimits::default(),
            )
            .is_err()
        );

        let limits = CoreLimits::default();
        let over_limit = (1..=limits.max_findings_per_review() + 1)
            .map(|number| {
                finding(
                    u32::try_from(number).expect("finding number fits"),
                    ArchitecturalChangeKind::Consolidation,
                    FindingSeverity::Advisory,
                )
            })
            .collect::<Vec<_>>();
        assert!(
            ArchitecturalReviewDecision::new(
                attempt,
                ArchitecturalReviewVerdict::Report,
                over_limit,
                &limits,
            )
            .is_err()
        );
    }

    #[test]
    fn dependencies_are_limited_to_their_local_graph() {
        let predecessor = revision("P01/I01/S01/C01/T01/V01");
        let dependent = revision("P01/I01/S01/C01/T02/V01");
        assert!(Dependency::new(predecessor, dependent).is_ok());
        assert!(Dependency::new(predecessor, predecessor).is_err());
        assert!(Dependency::new(predecessor, revision("P01/I01/S01/C02/T02/V01")).is_err());
        assert!(
            Dependency::new(
                revision("P01/I01/S01/C01/V01"),
                revision("P01/I01/S02/C02/V01")
            )
            .is_err()
        );
    }

    #[test]
    fn lineage_distinguishes_same_path_and_cross_path_relations() {
        let old = revision("P01/I01/V01");
        let new = revision("P01/I01/V02");
        assert!(Lineage::new(LineageKind::Supersedes, old, new, ProjectRevision::INITIAL).is_ok());
        assert!(
            Lineage::new(
                LineageKind::Supersedes,
                old,
                revision("P01/I02/V01"),
                ProjectRevision::INITIAL
            )
            .is_err()
        );
        assert!(
            Lineage::new(
                LineageKind::SplitFrom,
                old,
                revision("P01/I02/V01"),
                ProjectRevision::INITIAL
            )
            .is_ok()
        );
    }

    #[test]
    fn review_verdicts_cannot_contradict_findings() {
        let attempt = reviewer("P01/I01/S01/C01/T01/V01/R01");
        let blocking = Finding::new(
            FindingNumber::INITIAL,
            FindingKind::Correctness,
            FindingSeverity::Blocking,
            attempt.revision(),
            FindingText::new("The behavior is incomplete.").expect("text"),
        );
        assert!(
            ReviewDecision::new(
                attempt,
                ReviewVerdict::Accepted,
                vec![blocking.clone()],
                &CoreLimits::default()
            )
            .is_err()
        );
        assert!(
            ReviewDecision::new(
                attempt,
                ReviewVerdict::ChangesRequested,
                vec![blocking],
                &CoreLimits::default()
            )
            .is_ok()
        );
        assert!(
            ReviewDecision::new(
                attempt,
                ReviewVerdict::ChangesRequested,
                Vec::<Finding>::new(),
                &CoreLimits::default()
            )
            .is_err()
        );
    }

    #[test]
    fn architectural_review_and_effects_enforce_their_target_kinds() {
        let initiative_review = reviewer("P01/I01/V01/R01");
        assert!(
            ArchitecturalReviewDecision::new(
                initiative_review,
                ArchitecturalReviewVerdict::Clean,
                Vec::<ArchitecturalFinding>::new(),
                &CoreLimits::default()
            )
            .is_ok()
        );
        assert!(
            ArchitecturalReviewDecision::new(
                reviewer("P01/I01/S01/C01/V01/R01"),
                ArchitecturalReviewVerdict::Clean,
                Vec::<ArchitecturalFinding>::new(),
                &CoreLimits::default()
            )
            .is_err()
        );
        assert!(
            EffectCheckout::new(
                revision("P01/I01/S01/C01/V01"),
                ActionKind::CycleCleanup,
                EffectAttemptNumber::INITIAL
            )
            .is_ok()
        );
        assert!(
            EffectCheckout::new(
                revision("P01/I01/V01"),
                ActionKind::CycleCleanup,
                EffectAttemptNumber::INITIAL
            )
            .is_err()
        );
    }

    #[test]
    fn adjudication_requires_the_disputed_reviews_exact_revision() {
        let source_review = reviewer("P01/I01/S01/C01/T01/V01/R01");
        let finding = FindingReference::new(source_review, FindingNumber::INITIAL)
            .expect("finding reference");
        let exact_attempt = reviewer("P01/I01/S01/C01/T01/V01/R02");
        let decision =
            AdjudicationDecision::new(exact_attempt, finding, AdjudicationVerdict::Dismiss)
                .expect("exact source revision");

        for wrong_revision in ["P01/I01/S01/C01/T02/V01/R02", "P01/I01/S01/C01/T01/V02/R02"] {
            assert!(
                AdjudicationDecision::new(
                    reviewer(wrong_revision),
                    finding,
                    AdjudicationVerdict::Dismiss,
                )
                .is_err(),
                "accepted adjudication for {wrong_revision}"
            );

            let mut wire = serde_json::to_value(decision).expect("serialize decision");
            wire["attempt"] = serde_json::Value::String(wrong_revision.to_owned());
            assert!(
                serde_json::from_value::<AdjudicationDecision>(wire).is_err(),
                "decoded adjudication for {wrong_revision}"
            );
        }
    }
}
