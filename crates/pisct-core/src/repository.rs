//! Portable repository identity, authored Git scopes, and source evidence.
//!
//! Logical authority is expressed only through [`RepositoryKey`] and monotonic
//! repository revisions. Physical checkout identities are retained solely in
//! operational span evidence and never become portable coordination identity.

use std::{
    collections::BTreeSet,
    fmt,
    num::NonZeroU64,
    path::{Path, PathBuf},
};

use pisct_git::{
    BlobEvidence, BlobMode, ChangeScope, CommitEvidence, FileReferenceObservation,
    GitlinkObservation, ObjectFormat, ObjectId, PathSelector, ReferenceName, RepoPath,
    RepositoryObservation, SpanBasis, SpanEvidence, StatusSnapshot, SubmoduleWorktrees,
};
use serde::{Deserialize, Deserializer, Serialize, de};

use crate::{
    CoreError, EffectCheckout, ErrorKind, Phase, RepositoryKey, RepositoryName, Result,
    RoleAttemptPath,
};

macro_rules! positive_u64 {
    ($name:ident, $label:literal, $documentation:literal) => {
        #[doc = $documentation]
        #[derive(
            Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize,
        )]
        #[serde(transparent)]
        pub struct $name(NonZeroU64);

        impl $name {
            /// The first revision in this monotonic identity space.
            pub const INITIAL: Self = Self(NonZeroU64::MIN);

            /// Constructs a positive monotonic revision.
            pub fn new(value: u64) -> Result<Self> {
                NonZeroU64::new(value).map_or_else(
                    || Err(invalid(concat!($label, " must be positive"))),
                    |value| Ok(Self(value)),
                )
            }

            /// Returns the positive integer representation.
            #[must_use]
            pub const fn get(self) -> u64 {
                self.0.get()
            }

            /// Advances without wrapping the revision space.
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

positive_u64!(
    RepositoryRevision,
    "repository revision",
    "A monotonic logical revision of one workspace-scoped repository attachment."
);
positive_u64!(
    WorkspaceEpoch,
    "workspace epoch",
    "A monotonic workspace-wide persisted mutation epoch."
);

/// One authored repository selector. Paths are always relative to a worktree.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GitSelector {
    EntireRepository,
    Exact(RepoPath),
    Subtree(RepoPath),
}

impl GitSelector {
    fn subsumes(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::EntireRepository, _) => true,
            (Self::Exact(left), Self::Exact(right)) => left == right,
            (Self::Subtree(parent), Self::Exact(path) | Self::Subtree(path)) => {
                parent == path || is_descendant(path, parent)
            }
            (Self::Exact(_), Self::EntireRepository | Self::Subtree(_))
            | (Self::Subtree(_), Self::EntireRepository) => false,
        }
    }

    fn intersects(&self, other: &Self) -> bool {
        self.subsumes(other) || other.subsumes(self)
    }

    fn contains_path(&self, path: &RepoPath) -> bool {
        match self {
            Self::EntireRepository => true,
            Self::Exact(selected) => selected == path,
            Self::Subtree(selected) => selected == path || is_descendant(path, selected),
        }
    }
}

/// One portable authored Git scope in a workspace-local named repository.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GitScope {
    repository: RepositoryName,
    selector: GitSelector,
}

impl GitScope {
    #[must_use]
    pub const fn new(repository: RepositoryName, selector: GitSelector) -> Self {
        Self {
            repository,
            selector,
        }
    }

    #[must_use]
    pub const fn repository(&self) -> &RepositoryName {
        &self.repository
    }

    #[must_use]
    pub const fn selector(&self) -> &GitSelector {
        &self.selector
    }

    #[must_use]
    pub fn subsumes(&self, other: &Self) -> bool {
        self.repository == other.repository && self.selector.subsumes(&other.selector)
    }

    #[must_use]
    pub fn intersects(&self, other: &Self) -> bool {
        self.repository == other.repository && self.selector.intersects(&other.selector)
    }

    #[must_use]
    pub fn contains_path(&self, repository: &RepositoryName, path: &RepoPath) -> bool {
        &self.repository == repository && self.selector.contains_path(path)
    }
}

/// One exact effective repository revision for an authored Git scope.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceRevision {
    scope: GitScope,
    repository_revision: RepositoryRevision,
}

impl SourceRevision {
    #[must_use]
    pub const fn new(scope: GitScope, repository_revision: RepositoryRevision) -> Self {
        Self {
            scope,
            repository_revision,
        }
    }

    #[must_use]
    pub const fn scope(&self) -> &GitScope {
        &self.scope
    }

    #[must_use]
    pub const fn repository_revision(&self) -> RepositoryRevision {
        self.repository_revision
    }
}

/// Canonical source authority for a complete set of authored Git scopes.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
pub struct SourceBasis {
    revisions: Box<[SourceRevision]>,
}

impl SourceBasis {
    /// Constructs a canonical source basis. Ordering is normalized and exact
    /// duplicate scopes are rejected. Overlapping scopes remain explicit:
    /// separate before/current planning snapshots may legitimately replace a
    /// broad scope with a narrower one without silently losing either fact.
    pub fn new(mut revisions: Vec<SourceRevision>) -> Result<Self> {
        revisions.sort_by(|left, right| left.scope.cmp(&right.scope));
        validate_source_revisions(&revisions)?;
        Ok(Self {
            revisions: revisions.into_boxed_slice(),
        })
    }

    #[must_use]
    pub fn empty() -> Self {
        Self {
            revisions: Box::new([]),
        }
    }

    #[must_use]
    pub fn revisions(&self) -> &[SourceRevision] {
        &self.revisions
    }

    #[must_use]
    pub fn scopes(&self) -> impl ExactSizeIterator<Item = &GitScope> {
        self.revisions.iter().map(SourceRevision::scope)
    }

    #[must_use]
    pub fn revision_for(&self, scope: &GitScope) -> Option<RepositoryRevision> {
        self.revisions
            .binary_search_by(|candidate| candidate.scope().cmp(scope))
            .ok()
            .map(|index| self.revisions[index].repository_revision())
    }

    /// Returns true when this authority contains every exact scope revision in
    /// `required`. Unrelated repositories and paths do not affect currentness.
    #[must_use]
    pub fn covers(&self, required: &Self) -> bool {
        required.revisions.iter().all(|required| {
            self.revision_for(required.scope()) == Some(required.repository_revision())
        })
    }

    #[must_use]
    pub fn contains_scopes(&self, required: &Self) -> bool {
        required
            .scopes()
            .all(|scope| self.revision_for(scope).is_some())
    }

    #[must_use]
    pub fn has_same_scopes(&self, other: &Self) -> bool {
        self.scopes().eq(other.scopes())
    }

    /// Selects an exact canonical subset. Missing scopes fail closed.
    pub fn subset(&self, scopes: &[GitScope]) -> Result<Self> {
        let mut scopes = scopes.to_vec();
        scopes.sort();
        if scopes.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(invalid("source-basis subset scopes must be unique"));
        }
        let revisions = scopes
            .iter()
            .map(|scope| {
                self.revision_for(scope)
                    .map(|revision| SourceRevision::new(scope.clone(), revision))
                    .ok_or_else(|| stale("source authority is missing an authored Git scope"))
            })
            .collect::<Result<Vec<_>>>()?;
        Self::new(revisions)
    }

    /// Applies one adopted repository impact to the scopes represented by this
    /// basis. This is a pure derivation helper; repository history remains the
    /// authoritative source of the new revision.
    pub fn with_impact(
        &self,
        repository: &RepositoryName,
        impact: &RepositoryImpact,
        revision: RepositoryRevision,
    ) -> Result<Self> {
        let mut values = self.revisions.to_vec();
        for value in &mut values {
            if impact.intersects(value.scope()) && value.scope().repository() == repository {
                value.repository_revision = revision;
            }
        }
        Self::new(values)
    }

    /// Replaces exact scope revisions from a validated partial observation.
    /// Every update must already exist in this complete basis.
    pub fn replacing(&self, updates: &Self) -> Result<Self> {
        let mut values = self.revisions.to_vec();
        for update in updates.revisions() {
            let index = values
                .binary_search_by(|candidate| candidate.scope().cmp(update.scope()))
                .map_err(|_| stale("source update references an unowned Git scope"))?;
            values[index] = update.clone();
        }
        Self::new(values)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceBasisWire {
    revisions: Vec<SourceRevision>,
}

impl<'de> Deserialize<'de> for SourceBasis {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = SourceBasisWire::deserialize(deserializer)?;
        let value = Self::new(wire.revisions.clone()).map_err(de::Error::custom)?;
        if value.revisions.as_ref() != wire.revisions {
            return Err(de::Error::custom(
                "source revisions must be strictly scope-sorted and canonical",
            ));
        }
        Ok(value)
    }
}

/// Exact repository paths changed by one adopted logical revision.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct RepositoryPaths {
    paths: Box<[RepoPath]>,
}

impl RepositoryPaths {
    pub fn new(paths: Vec<RepoPath>) -> Result<Self> {
        if paths.is_empty() || paths.windows(2).any(|pair| pair[0] >= pair[1]) {
            return Err(invalid(
                "repository impact paths must be nonempty, strictly sorted, and unique",
            ));
        }
        Ok(Self {
            paths: paths.into_boxed_slice(),
        })
    }

    #[must_use]
    pub fn paths(&self) -> &[RepoPath] {
        &self.paths
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RepositoryPathsWire {
    paths: Vec<RepoPath>,
}

impl<'de> Deserialize<'de> for RepositoryPaths {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = RepositoryPathsWire::deserialize(deserializer)?;
        Self::new(wire.paths).map_err(de::Error::custom)
    }
}

/// Logical impact of adopting or reattaching one repository observation.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RepositoryImpact {
    None,
    Paths(RepositoryPaths),
    EntireRepository,
}

impl RepositoryImpact {
    #[must_use]
    pub fn intersects(&self, scope: &GitScope) -> bool {
        match self {
            Self::None => false,
            Self::EntireRepository => true,
            Self::Paths(paths) => paths
                .paths()
                .iter()
                .any(|path| scope.selector.contains_path(path)),
        }
    }
}

/// Why one immutable logical repository revision was established.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RepositoryChangeKind {
    Attach,
    Adopt,
    Reattach,
}

/// Minimal immutable Git head identity used to bind a repository preview to
/// one natural confirmation meaning. It intentionally excludes tree, status,
/// administrative paths, and commit-DAG evidence.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RepositoryHeadIdentity {
    reference: ReferenceName,
    commit: ObjectId,
}

impl RepositoryHeadIdentity {
    #[must_use]
    pub const fn new(reference: ReferenceName, commit: ObjectId) -> Self {
        Self { reference, commit }
    }

    #[must_use]
    pub const fn reference(&self) -> &ReferenceName {
        &self.reference
    }

    #[must_use]
    pub const fn commit(&self) -> &ObjectId {
        &self.commit
    }
}

/// Exact lifecycle owner whose terminal return established a revision.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RepositoryChangeProvenance {
    Role(RoleAttemptPath),
    Effect(EffectCheckout),
}

/// Platform family used to interpret one persisted UTF-8 worktree location.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum WorktreePlatform {
    Unix,
    Windows,
}

impl WorktreePlatform {
    #[must_use]
    pub const fn current() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else {
            Self::Unix
        }
    }
}

/// Portable, platform-tagged spelling of one physical worktree root.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
pub(crate) struct WorktreeLocation {
    platform: WorktreePlatform,
    path: Box<str>,
}

impl WorktreeLocation {
    pub fn new(platform: WorktreePlatform, path: impl Into<Box<str>>) -> Result<Self> {
        let path = path.into();
        validate_worktree_location(platform, &path)?;
        Ok(Self { platform, path })
    }

    pub(crate) fn from_native(path: &Path) -> Result<Self> {
        let path = path.to_str().ok_or_else(|| {
            invalid("repository worktree root must have a portable UTF-8 spelling")
        })?;
        #[cfg(windows)]
        let path = path.replace('\\', "/");
        #[cfg(not(windows))]
        let path = path.to_owned();
        Self::new(WorktreePlatform::current(), path)
    }

    #[cfg(test)]
    fn from_stored_identity_path(path: &Path) -> Result<Self> {
        let authored = path.to_str().ok_or_else(|| {
            invalid("repository worktree root must have a portable UTF-8 spelling")
        })?;
        let normalized = authored.replace('\\', "/");
        let bytes = normalized.as_bytes();
        let platform = if normalized.starts_with("//")
            || (bytes.len() >= 3
                && bytes[0].is_ascii_alphabetic()
                && bytes[1] == b':'
                && bytes[2] == b'/')
        {
            WorktreePlatform::Windows
        } else {
            WorktreePlatform::Unix
        };
        Self::new(platform, normalized)
    }

    #[must_use]
    #[cfg(test)]
    pub const fn platform(&self) -> WorktreePlatform {
        self.platform
    }

    #[must_use]
    #[cfg(test)]
    pub fn as_str(&self) -> &str {
        &self.path
    }

    pub(crate) fn native_path(&self) -> Result<PathBuf> {
        if self.platform != WorktreePlatform::current() {
            return Err(CoreError::message(
                ErrorKind::Unavailable,
                Phase::Repository,
                "repository attachment belongs to another host platform and must be reattached",
            ));
        }
        #[cfg(windows)]
        let path = self.path.replace('/', "\\");
        #[cfg(not(windows))]
        let path = self.path.to_string();
        Ok(PathBuf::from(path))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WorktreeLocationWire {
    platform: WorktreePlatform,
    path: Box<str>,
}

impl<'de> Deserialize<'de> for WorktreeLocation {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = WorktreeLocationWire::deserialize(deserializer)?;
        Self::new(wire.platform, wire.path).map_err(de::Error::custom)
    }
}

/// Identity-independent repository snapshot safe to decode on another host.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub(crate) struct PortableRepositorySnapshot {
    object_format: ObjectFormat,
    reference: ReferenceName,
    commit: ObjectId,
    tree: ObjectId,
    status: StatusSnapshot,
}

impl PortableRepositorySnapshot {
    pub(crate) fn new(
        object_format: ObjectFormat,
        reference: ReferenceName,
        commit: ObjectId,
        tree: ObjectId,
        status: StatusSnapshot,
    ) -> Result<Self> {
        if commit.format() != object_format || tree.format() != object_format || !status.is_clean()
        {
            return Err(invalid(
                "portable repository snapshot must be clean and use one object format",
            ));
        }
        Ok(Self {
            object_format,
            reference,
            commit,
            tree,
            status,
        })
    }

    pub(crate) fn from_observation(observation: &RepositoryObservation) -> Result<Self> {
        Self::new(
            observation.identity().object_format(),
            observation.head().reference().clone(),
            observation.head().commit().clone(),
            observation.head().tree().clone(),
            observation.status().clone(),
        )
    }

    pub(crate) fn matches(&self, observation: &RepositoryObservation) -> bool {
        Self::from_observation(observation).is_ok_and(|candidate| candidate == *self)
    }

    fn matches_span_end(&self, evidence: &SpanEvidence) -> bool {
        self.object_format == evidence.identity().object_format()
            && self.reference == *evidence.reference()
            && self.commit == *evidence.head()
            && self.tree == *evidence.head_tree()
    }

    fn matches_portable_span_end(&self, evidence: &PortableSpanEvidence) -> bool {
        self.object_format == evidence.identity.object_format
            && self.reference == *evidence.reference()
            && self.commit == *evidence.head()
            && self.tree == *evidence.head_tree()
    }

    fn head_identity(&self) -> RepositoryHeadIdentity {
        RepositoryHeadIdentity::new(self.reference.clone(), self.commit.clone())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PortableRepositorySnapshotWire {
    object_format: ObjectFormat,
    reference: ReferenceName,
    commit: ObjectId,
    tree: ObjectId,
    status: StatusSnapshot,
}

impl<'de> Deserialize<'de> for PortableRepositorySnapshot {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = PortableRepositorySnapshotWire::deserialize(deserializer)?;
        Self::new(
            wire.object_format,
            wire.reference,
            wire.commit,
            wire.tree,
            wire.status,
        )
        .map_err(de::Error::custom)
    }
}

/// Portable storage form of Git's physical repository identity.
///
/// `pisct-git` intentionally validates paths against the running platform.
/// Coordination history must instead remain decodable after a workspace is
/// moved to another operating system, so stored paths carry their originating
/// platform and are converted back to `pisct-git` only on that platform.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
struct PortableRepositoryIdentity {
    repository_directory: WorktreeLocation,
    worktree_root: WorktreeLocation,
    git_directory: WorktreeLocation,
    object_format: ObjectFormat,
}

impl PortableRepositoryIdentity {
    fn from_observation(observation: &RepositoryObservation) -> Result<Self> {
        let identity = observation.identity();
        Self::new(
            WorktreeLocation::from_native(identity.repository_directory())?,
            WorktreeLocation::from_native(identity.worktree_root())?,
            WorktreeLocation::from_native(identity.git_directory())?,
            identity.object_format(),
        )
    }

    fn new(
        repository_directory: WorktreeLocation,
        worktree_root: WorktreeLocation,
        git_directory: WorktreeLocation,
        object_format: ObjectFormat,
    ) -> Result<Self> {
        if repository_directory.platform != worktree_root.platform
            || repository_directory.platform != git_directory.platform
        {
            return Err(invalid(
                "repository identity paths must belong to one platform",
            ));
        }
        Ok(Self {
            repository_directory,
            worktree_root,
            git_directory,
            object_format,
        })
    }

    fn native_paths(&self) -> Result<(PathBuf, PathBuf, PathBuf)> {
        Ok((
            self.repository_directory.native_path()?,
            self.worktree_root.native_path()?,
            self.git_directory.native_path()?,
        ))
    }

    fn validation_paths() -> (PathBuf, PathBuf, PathBuf) {
        let root = if cfg!(windows) {
            PathBuf::from("C:\\")
        } else {
            PathBuf::from("/")
        };
        (root.clone(), root.clone(), root)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PortableRepositoryIdentityWire {
    repository_directory: WorktreeLocation,
    worktree_root: WorktreeLocation,
    git_directory: WorktreeLocation,
    object_format: ObjectFormat,
}

impl<'de> Deserialize<'de> for PortableRepositoryIdentity {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = PortableRepositoryIdentityWire::deserialize(deserializer)?;
        Self::new(
            wire.repository_directory,
            wire.worktree_root,
            wire.git_directory,
            wire.object_format,
        )
        .map_err(de::Error::custom)
    }
}

/// Portable, strictly validated storage form of one complete observation.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
struct PortableRepositoryObservation {
    identity: PortableRepositoryIdentity,
    snapshot: PortableRepositorySnapshot,
    gitlinks: Box<[GitlinkObservation]>,
    submodule_worktrees: SubmoduleWorktrees,
}

impl PortableRepositoryObservation {
    fn from_native(observation: &RepositoryObservation) -> Result<Self> {
        Self::new(
            PortableRepositoryIdentity::from_observation(observation)?,
            PortableRepositorySnapshot::from_observation(observation)?,
            observation.gitlinks().to_vec(),
            observation.submodule_worktrees(),
        )
    }

    fn new(
        identity: PortableRepositoryIdentity,
        snapshot: PortableRepositorySnapshot,
        gitlinks: Vec<GitlinkObservation>,
        submodule_worktrees: SubmoduleWorktrees,
    ) -> Result<Self> {
        if identity.object_format != snapshot.object_format
            || gitlinks
                .windows(2)
                .any(|pair| pair[0].path() >= pair[1].path())
            || gitlinks
                .iter()
                .any(|link| link.commit().format() != identity.object_format)
        {
            return Err(invalid(
                "portable repository observation has inconsistent identity, objects, or gitlinks",
            ));
        }
        Ok(Self {
            identity,
            snapshot,
            gitlinks: gitlinks.into_boxed_slice(),
            submodule_worktrees,
        })
    }

    fn native(&self) -> Result<RepositoryObservation> {
        self.native_with_paths(self.identity.native_paths()?)
    }

    fn validation_native(&self) -> Result<RepositoryObservation> {
        self.native_with_paths(PortableRepositoryIdentity::validation_paths())
    }

    fn native_with_paths(
        &self,
        paths: (PathBuf, PathBuf, PathBuf),
    ) -> Result<RepositoryObservation> {
        let (repository_directory, worktree_root, git_directory) = paths;
        #[derive(Serialize)]
        struct IdentityWire<'a> {
            repository_directory: &'a Path,
            worktree_root: &'a Path,
            git_directory: &'a Path,
            object_format: ObjectFormat,
        }
        #[derive(Serialize)]
        struct HeadWire<'a> {
            reference: &'a ReferenceName,
            commit: &'a ObjectId,
            tree: &'a ObjectId,
        }
        #[derive(Serialize)]
        struct ObservationWire<'a> {
            identity: IdentityWire<'a>,
            head: HeadWire<'a>,
            status: &'a StatusSnapshot,
            gitlinks: &'a [GitlinkObservation],
            submodule_worktrees: SubmoduleWorktrees,
        }
        let wire = ObservationWire {
            identity: IdentityWire {
                repository_directory: &repository_directory,
                worktree_root: &worktree_root,
                git_directory: &git_directory,
                object_format: self.identity.object_format,
            },
            head: HeadWire {
                reference: &self.snapshot.reference,
                commit: &self.snapshot.commit,
                tree: &self.snapshot.tree,
            },
            status: &self.snapshot.status,
            gitlinks: &self.gitlinks,
            submodule_worktrees: self.submodule_worktrees,
        };
        serde_json::from_value(serde_json::to_value(wire).map_err(|error| {
            CoreError::with_source(
                ErrorKind::CorruptState,
                Phase::Repository,
                "cannot encode native repository observation",
                error,
            )
        })?)
        .map_err(|error| {
            CoreError::with_source(
                ErrorKind::CorruptState,
                Phase::Repository,
                "cannot reconstruct native repository observation",
                error,
            )
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PortableRepositoryObservationWire {
    identity: PortableRepositoryIdentity,
    snapshot: PortableRepositorySnapshot,
    gitlinks: Vec<GitlinkObservation>,
    submodule_worktrees: SubmoduleWorktrees,
}

impl<'de> Deserialize<'de> for PortableRepositoryObservation {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = PortableRepositoryObservationWire::deserialize(deserializer)?;
        Self::new(
            wire.identity,
            wire.snapshot,
            wire.gitlinks,
            wire.submodule_worktrees,
        )
        .map_err(de::Error::custom)
    }
}

/// Portable persistence boundary for a `pisct-git` span basis.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
struct PortableSpanBasis {
    observation: PortableRepositoryObservation,
    scope: ChangeScope,
}

impl PortableSpanBasis {
    fn from_native(basis: &SpanBasis) -> Result<Self> {
        Ok(Self {
            observation: PortableRepositoryObservation::from_native(basis.observation())?,
            scope: basis.scope().clone(),
        })
    }

    fn native(&self) -> Result<SpanBasis> {
        SpanBasis::capture(&self.observation.native()?, self.scope.clone()).map_err(map_basis_error)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PortableSpanBasisWire {
    observation: PortableRepositoryObservation,
    scope: ChangeScope,
}

impl<'de> Deserialize<'de> for PortableSpanBasis {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = PortableSpanBasisWire::deserialize(deserializer)?;
        let value = Self {
            observation: wire.observation,
            scope: wire.scope,
        };
        SpanBasis::capture(
            &value
                .observation
                .validation_native()
                .map_err(de::Error::custom)?,
            value.scope.clone(),
        )
        .map_err(de::Error::custom)?;
        Ok(value)
    }
}

/// Portable persistence boundary for deterministic Git span evidence.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
struct PortableSpanEvidence {
    identity: PortableRepositoryIdentity,
    reference: ReferenceName,
    base: ObjectId,
    head: ObjectId,
    head_tree: ObjectId,
    scope: ChangeScope,
    commits: Box<[CommitEvidence]>,
}

impl PortableSpanEvidence {
    fn from_native(evidence: &SpanEvidence) -> Result<Self> {
        let identity = evidence.identity();
        let value = Self {
            identity: PortableRepositoryIdentity::new(
                WorktreeLocation::from_native(identity.repository_directory())?,
                WorktreeLocation::from_native(identity.worktree_root())?,
                WorktreeLocation::from_native(identity.git_directory())?,
                identity.object_format(),
            )?,
            reference: evidence.reference().clone(),
            base: evidence.base().clone(),
            head: evidence.head().clone(),
            head_tree: evidence.head_tree().clone(),
            scope: evidence.scope().clone(),
            commits: evidence.commits().to_vec().into_boxed_slice(),
        };
        value.validate()?;
        Ok(value)
    }

    fn validate(&self) -> Result<()> {
        self.native_with_paths(PortableRepositoryIdentity::validation_paths())?;
        Ok(())
    }

    fn native_with_paths(&self, paths: (PathBuf, PathBuf, PathBuf)) -> Result<SpanEvidence> {
        let (repository_directory, worktree_root, git_directory) = paths;
        #[derive(Serialize)]
        struct IdentityWire<'a> {
            repository_directory: &'a Path,
            worktree_root: &'a Path,
            git_directory: &'a Path,
            object_format: ObjectFormat,
        }
        #[derive(Serialize)]
        struct EvidenceWire<'a> {
            identity: IdentityWire<'a>,
            reference: &'a ReferenceName,
            base: &'a ObjectId,
            head: &'a ObjectId,
            head_tree: &'a ObjectId,
            scope: &'a ChangeScope,
            commits: &'a [CommitEvidence],
        }
        let wire = EvidenceWire {
            identity: IdentityWire {
                repository_directory: &repository_directory,
                worktree_root: &worktree_root,
                git_directory: &git_directory,
                object_format: self.identity.object_format,
            },
            reference: &self.reference,
            base: &self.base,
            head: &self.head,
            head_tree: &self.head_tree,
            scope: &self.scope,
            commits: &self.commits,
        };
        serde_json::from_value(serde_json::to_value(wire).map_err(|error| {
            CoreError::with_source(
                ErrorKind::CorruptState,
                Phase::Repository,
                "cannot encode portable repository span evidence",
                error,
            )
        })?)
        .map_err(|error| {
            CoreError::with_source(
                ErrorKind::CorruptState,
                Phase::Repository,
                "portable repository span evidence is invalid",
                error,
            )
        })
    }

    const fn reference(&self) -> &ReferenceName {
        &self.reference
    }

    const fn base(&self) -> &ObjectId {
        &self.base
    }

    const fn head(&self) -> &ObjectId {
        &self.head
    }

    const fn head_tree(&self) -> &ObjectId {
        &self.head_tree
    }

    const fn scope(&self) -> &ChangeScope {
        &self.scope
    }

    fn commits(&self) -> &[CommitEvidence] {
        &self.commits
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PortableSpanEvidenceWire {
    identity: PortableRepositoryIdentity,
    reference: ReferenceName,
    base: ObjectId,
    head: ObjectId,
    head_tree: ObjectId,
    scope: ChangeScope,
    commits: Vec<CommitEvidence>,
}

impl<'de> Deserialize<'de> for PortableSpanEvidence {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = PortableSpanEvidenceWire::deserialize(deserializer)?;
        let value = Self {
            identity: wire.identity,
            reference: wire.reference,
            base: wire.base,
            head: wire.head,
            head_tree: wire.head_tree,
            scope: wire.scope,
            commits: wire.commits.into_boxed_slice(),
        };
        value.validate().map_err(de::Error::custom)?;
        Ok(value)
    }
}

/// One immutable Git-basis document in a repository's contiguous history.
#[derive(Clone, Eq, PartialEq, Serialize)]
pub(crate) struct RepositoryBasis {
    repository: RepositoryKey,
    revision: RepositoryRevision,
    predecessor: Option<RepositoryRevision>,
    established_workspace_epoch: WorkspaceEpoch,
    kind: RepositoryChangeKind,
    whole_repository_basis: PortableSpanBasis,
    impact: RepositoryImpact,
    provenance: Option<RepositoryChangeProvenance>,
    span_proof: Option<PortableSpanEvidence>,
}

impl fmt::Debug for RepositoryBasis {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RepositoryBasis")
            .field("repository", &self.repository)
            .field("revision", &self.revision)
            .field("predecessor", &self.predecessor)
            .field(
                "established_workspace_epoch",
                &self.established_workspace_epoch,
            )
            .field("kind", &self.kind)
            .field("impact", &self.impact)
            .field("provenance", &self.provenance)
            .finish_non_exhaustive()
    }
}

/// Grouped constructor input for one immutable repository basis.
///
/// Physical observations are deliberately crate-private: callers outside the
/// core receive only the portable logical revision established from them.
pub(crate) struct RepositoryBasisParts {
    pub(crate) repository: RepositoryKey,
    pub(crate) revision: RepositoryRevision,
    pub(crate) predecessor: Option<RepositoryRevision>,
    pub(crate) established_workspace_epoch: WorkspaceEpoch,
    pub(crate) kind: RepositoryChangeKind,
    pub(crate) observation: RepositoryObservation,
    pub(crate) impact: RepositoryImpact,
    pub(crate) provenance: Option<RepositoryChangeProvenance>,
}

impl RepositoryBasis {
    pub(crate) fn new(parts: RepositoryBasisParts) -> Result<Self> {
        Self::new_with_span_proof(parts, None)
    }

    pub(crate) fn new_with_span_proof(
        parts: RepositoryBasisParts,
        span_proof: Option<SpanEvidence>,
    ) -> Result<Self> {
        let RepositoryBasisParts {
            repository,
            revision,
            predecessor,
            established_workspace_epoch,
            kind,
            observation,
            impact,
            provenance,
        } = parts;
        let expected_predecessor = revision
            .get()
            .checked_sub(1)
            .and_then(NonZeroU64::new)
            .map(RepositoryRevision);
        if predecessor != expected_predecessor {
            return Err(invalid(
                "repository basis predecessor must be the exact prior revision",
            ));
        }
        let shape_is_valid = match (kind, &impact, revision, provenance, &span_proof) {
            (
                RepositoryChangeKind::Attach,
                RepositoryImpact::EntireRepository,
                RepositoryRevision::INITIAL,
                None,
                None,
            ) => true,
            (RepositoryChangeKind::Adopt, RepositoryImpact::Paths(_), _, None, Some(_))
                if revision != RepositoryRevision::INITIAL =>
            {
                true
            }
            (RepositoryChangeKind::Adopt, RepositoryImpact::Paths(_), _, Some(_), None)
                if revision != RepositoryRevision::INITIAL =>
            {
                true
            }
            (RepositoryChangeKind::Adopt, RepositoryImpact::EntireRepository, _, None, None)
                if revision != RepositoryRevision::INITIAL =>
            {
                true
            }
            (
                RepositoryChangeKind::Reattach,
                RepositoryImpact::None | RepositoryImpact::EntireRepository,
                _,
                None,
                None,
            ) if revision != RepositoryRevision::INITIAL => true,
            _ => false,
        };
        if !shape_is_valid {
            return Err(invalid(
                "repository change kind, impact, revision, and provenance contradict one another",
            ));
        }
        let snapshot = PortableRepositorySnapshot::from_observation(&observation)?;
        if let Some(proof) = span_proof.as_ref()
            && (!snapshot.matches_span_end(proof) || span_impact(proof)? != impact)
        {
            return Err(invalid(
                "repository span proof does not exactly prove its adopted observation and path impact",
            ));
        }
        let whole_repository_basis = PortableSpanBasis::from_native(
            &SpanBasis::capture(&observation, ChangeScope::entire_repository()).map_err(
                |error| {
                    CoreError::with_source(
                        ErrorKind::InvalidInput,
                        Phase::Repository,
                        "repository basis requires a clean complete observation",
                        error,
                    )
                },
            )?,
        )?;
        let span_proof = span_proof
            .as_ref()
            .map(PortableSpanEvidence::from_native)
            .transpose()?;
        Ok(Self {
            repository,
            revision,
            predecessor,
            established_workspace_epoch,
            kind,
            whole_repository_basis,
            impact,
            provenance,
            span_proof,
        })
    }

    #[must_use]
    pub const fn repository(&self) -> &RepositoryKey {
        &self.repository
    }

    #[must_use]
    pub const fn revision(&self) -> RepositoryRevision {
        self.revision
    }

    #[must_use]
    pub const fn predecessor(&self) -> Option<RepositoryRevision> {
        self.predecessor
    }

    #[must_use]
    pub const fn established_workspace_epoch(&self) -> WorkspaceEpoch {
        self.established_workspace_epoch
    }

    #[must_use]
    pub const fn kind(&self) -> RepositoryChangeKind {
        self.kind
    }

    pub(crate) fn snapshot(&self) -> Result<PortableRepositorySnapshot> {
        Ok(self.whole_repository_basis.observation.snapshot.clone())
    }

    pub(crate) fn head_identity(&self) -> RepositoryHeadIdentity {
        self.whole_repository_basis
            .observation
            .snapshot
            .head_identity()
    }

    pub(crate) fn location(&self) -> WorktreeLocation {
        self.whole_repository_basis
            .observation
            .identity
            .worktree_root
            .clone()
    }

    pub(crate) fn native_span_basis(&self) -> Result<SpanBasis> {
        self.whole_repository_basis.native()
    }

    #[must_use]
    pub const fn impact(&self) -> &RepositoryImpact {
        &self.impact
    }

    #[must_use]
    pub const fn provenance(&self) -> Option<RepositoryChangeProvenance> {
        self.provenance
    }

    const fn span_proof(&self) -> Option<&PortableSpanEvidence> {
        self.span_proof.as_ref()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RepositoryBasisWire {
    repository: RepositoryKey,
    revision: RepositoryRevision,
    predecessor: Option<RepositoryRevision>,
    established_workspace_epoch: WorkspaceEpoch,
    kind: RepositoryChangeKind,
    whole_repository_basis: PortableSpanBasis,
    impact: RepositoryImpact,
    provenance: Option<RepositoryChangeProvenance>,
    span_proof: Option<PortableSpanEvidence>,
}

impl<'de> Deserialize<'de> for RepositoryBasis {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = RepositoryBasisWire::deserialize(deserializer)?;
        let expected_predecessor = wire
            .revision
            .get()
            .checked_sub(1)
            .and_then(NonZeroU64::new)
            .map(RepositoryRevision);
        if wire.predecessor != expected_predecessor {
            return Err(de::Error::custom(
                "repository basis predecessor must be the exact prior revision",
            ));
        }
        let shape_is_valid = match (
            wire.kind,
            &wire.impact,
            wire.revision,
            wire.provenance,
            &wire.span_proof,
        ) {
            (
                RepositoryChangeKind::Attach,
                RepositoryImpact::EntireRepository,
                RepositoryRevision::INITIAL,
                None,
                None,
            ) => true,
            (RepositoryChangeKind::Adopt, RepositoryImpact::Paths(_), _, None, Some(_))
                if wire.revision != RepositoryRevision::INITIAL =>
            {
                true
            }
            (RepositoryChangeKind::Adopt, RepositoryImpact::Paths(_), _, Some(_), None)
                if wire.revision != RepositoryRevision::INITIAL =>
            {
                true
            }
            (RepositoryChangeKind::Adopt, RepositoryImpact::EntireRepository, _, None, None)
                if wire.revision != RepositoryRevision::INITIAL =>
            {
                true
            }
            (
                RepositoryChangeKind::Reattach,
                RepositoryImpact::None | RepositoryImpact::EntireRepository,
                _,
                None,
                None,
            ) if wire.revision != RepositoryRevision::INITIAL => true,
            _ => false,
        };
        if !shape_is_valid {
            return Err(de::Error::custom(
                "repository basis change shape is not canonical",
            ));
        }
        let snapshot = &wire.whole_repository_basis.observation.snapshot;
        let proof_is_invalid = wire.span_proof.as_ref().is_some_and(|proof| {
            !snapshot.matches_portable_span_end(proof)
                || !matches!(portable_span_impact(proof), Ok(ref impact) if impact == &wire.impact)
        });
        if !wire.whole_repository_basis.scope.is_entire_repository() || proof_is_invalid {
            return Err(de::Error::custom(
                "repository basis physical evidence is internally inconsistent",
            ));
        }
        Ok(Self {
            repository: wire.repository,
            revision: wire.revision,
            predecessor: wire.predecessor,
            established_workspace_epoch: wire.established_workspace_epoch,
            kind: wire.kind,
            whole_repository_basis: wire.whole_repository_basis,
            impact: wire.impact,
            provenance: wire.provenance,
            span_proof: wire.span_proof,
        })
    }
}

/// Compact public pointer to the current logical repository attachment.
///
/// Physical locations and Git observations remain private immutable evidence
/// in [`RepositoryBasis`]; queries never serialize them as public authority.
#[derive(Clone, Eq, PartialEq, Serialize)]
pub struct RepositoryAttachment {
    repository: RepositoryKey,
    current_revision: RepositoryRevision,
    result_workspace_epoch: WorkspaceEpoch,
}

impl fmt::Debug for RepositoryAttachment {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RepositoryAttachment")
            .field("repository", &self.repository)
            .field("current_revision", &self.current_revision)
            .field("result_workspace_epoch", &self.result_workspace_epoch)
            .finish_non_exhaustive()
    }
}

impl RepositoryAttachment {
    #[must_use]
    pub(crate) fn from_basis(basis: &RepositoryBasis) -> Self {
        Self {
            repository: basis.repository.clone(),
            current_revision: basis.revision,
            result_workspace_epoch: basis.established_workspace_epoch,
        }
    }

    #[must_use]
    pub const fn repository(&self) -> &RepositoryKey {
        &self.repository
    }

    #[must_use]
    pub const fn current_revision(&self) -> RepositoryRevision {
        self.current_revision
    }

    #[must_use]
    pub const fn result_workspace_epoch(&self) -> WorkspaceEpoch {
        self.result_workspace_epoch
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RepositoryAttachmentWire {
    repository: RepositoryKey,
    current_revision: RepositoryRevision,
    result_workspace_epoch: WorkspaceEpoch,
}

impl<'de> Deserialize<'de> for RepositoryAttachment {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = RepositoryAttachmentWire::deserialize(deserializer)?;
        Ok(Self {
            repository: wire.repository,
            current_revision: wire.current_revision,
            result_workspace_epoch: wire.result_workspace_epoch,
        })
    }
}

/// Complete contiguous logical history for one repository attachment.
#[derive(Clone, Eq, PartialEq)]
pub(crate) struct RepositoryLedger {
    attachment: RepositoryAttachment,
    history: Box<[RepositoryBasis]>,
}

impl fmt::Debug for RepositoryLedger {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RepositoryLedger")
            .field("attachment", &self.attachment)
            .field("history_len", &self.history.len())
            .finish()
    }
}

impl RepositoryLedger {
    pub fn new(attachment: RepositoryAttachment, history: Vec<RepositoryBasis>) -> Result<Self> {
        if history.is_empty() {
            return Err(corrupt(
                "an attached repository has no immutable basis history",
            ));
        }
        for (index, basis) in history.iter().enumerate() {
            let expected = RepositoryRevision::new(
                u64::try_from(index)
                    .ok()
                    .and_then(|value| value.checked_add(1))
                    .ok_or_else(|| corrupt("basis history index overflowed"))?,
            )
            .map_err(|_| corrupt("basis history revision overflowed"))?;
            if basis.repository() != attachment.repository() || basis.revision() != expected {
                return Err(corrupt(
                    "repository basis history is not contiguous for its attachment",
                ));
            }
            if let Some(previous) = index.checked_sub(1).and_then(|index| history.get(index)) {
                if previous.established_workspace_epoch() >= basis.established_workspace_epoch() {
                    return Err(corrupt(
                        "repository basis workspace epochs are not strictly increasing",
                    ));
                }
                match basis.kind() {
                    RepositoryChangeKind::Attach => {
                        return Err(corrupt(
                            "only the first repository basis can attach the repository",
                        ));
                    }
                    RepositoryChangeKind::Adopt => {
                        if basis.location() != previous.location()
                            || basis.snapshot()? == previous.snapshot()?
                        {
                            return Err(corrupt(
                                "repository adoption must change source at the current attachment",
                            ));
                        }
                        if let RepositoryImpact::Paths(_) = basis.impact()
                            && basis.provenance().is_none()
                        {
                            let proof = basis.span_proof().ok_or_else(|| {
                                corrupt("path-scoped repository adoption lacks span proof")
                            })?;
                            if proof.base() != &previous.snapshot()?.commit
                                || proof.reference() != &previous.snapshot()?.reference
                                || proof.identity
                                    != previous.whole_repository_basis.observation.identity
                                || basis.whole_repository_basis.observation.identity
                                    != proof.identity
                                || !basis.snapshot()?.matches_portable_span_end(proof)
                                || basis.snapshot()?.status != previous.snapshot()?.status
                                || portable_span_impact(proof).map_err(as_corrupt)?
                                    != *basis.impact()
                            {
                                return Err(corrupt(
                                    "path-scoped repository adoption proof contradicts its predecessor or result",
                                ));
                            }
                        }
                    }
                    RepositoryChangeKind::Reattach => {
                        if basis.location() == previous.location() {
                            return Err(corrupt(
                                "repository reattachment must change the physical worktree location",
                            ));
                        }
                        let equivalent = basis.snapshot()? == previous.snapshot()?;
                        if equivalent != matches!(basis.impact(), RepositoryImpact::None) {
                            return Err(corrupt(
                                "repository reattachment impact contradicts portable source equivalence",
                            ));
                        }
                    }
                }
            } else if basis.kind() != RepositoryChangeKind::Attach {
                return Err(corrupt("first repository basis is not an attachment"));
            }
        }
        let latest = history.last().expect("history is nonempty");
        if latest.revision() != attachment.current_revision()
            || latest.established_workspace_epoch() != attachment.result_workspace_epoch()
        {
            return Err(corrupt(
                "repository attachment pointer disagrees with its latest immutable basis",
            ));
        }
        Ok(Self {
            attachment,
            history: history.into_boxed_slice(),
        })
    }

    #[must_use]
    pub const fn repository(&self) -> &RepositoryKey {
        self.attachment.repository()
    }

    #[must_use]
    pub const fn attachment(&self) -> &RepositoryAttachment {
        &self.attachment
    }

    #[must_use]
    pub fn current_basis(&self) -> &RepositoryBasis {
        self.history
            .last()
            .expect("ledger construction requires a basis")
    }

    #[must_use]
    pub fn history(&self) -> &[RepositoryBasis] {
        &self.history
    }

    #[must_use]
    pub fn basis(&self, revision: RepositoryRevision) -> Option<&RepositoryBasis> {
        usize::try_from(revision.get() - 1)
            .ok()
            .and_then(|index| self.history.get(index))
    }

    /// Returns the newest logical revision whose adopted content can affect
    /// this exact authored scope. Equivalent reattachments do not advance
    /// scope currentness, while the initial attachment establishes all paths.
    pub fn effective_revision(&self, scope: &GitScope) -> Result<RepositoryRevision> {
        self.effective_revision_through(scope, self.attachment.current_revision())
    }

    fn effective_revision_through(
        &self,
        scope: &GitScope,
        through: RepositoryRevision,
    ) -> Result<RepositoryRevision> {
        if scope.repository() != self.repository().repository() {
            return Err(invalid(
                "Git scope belongs to a different repository attachment",
            ));
        }
        let count = usize::try_from(through.get())
            .map_err(|_| corrupt("repository revision does not fit history indexing"))?;
        if count > self.history.len() {
            return Err(corrupt(
                "repository effective-revision query exceeds immutable history",
            ));
        }
        Ok(self
            .history
            .iter()
            .take(count)
            .rev()
            .find(|basis| {
                basis.revision() == RepositoryRevision::INITIAL || basis.impact().intersects(scope)
            })
            .map_or(RepositoryRevision::INITIAL, RepositoryBasis::revision))
    }

    /// Proves that one persisted logical source revision was an effective
    /// authority point for its exact scope in this immutable ledger. The
    /// revision may be stale today; it may not be nonexistent or a
    /// reattachment/path adoption that never affected the scope.
    pub(crate) fn validate_historical_source_revision(
        &self,
        source: &SourceRevision,
    ) -> Result<()> {
        if source.scope().repository() != self.repository().repository()
            || self.basis(source.repository_revision()).is_none()
            || self.effective_revision_through(source.scope(), source.repository_revision())?
                != source.repository_revision()
        {
            return Err(corrupt(
                "persisted source revision is not effective in its repository history",
            ));
        }
        Ok(())
    }

    /// Validates a frozen physical assignment basis even when its owner is
    /// still live or returns without an adopted span. The baseline must be an
    /// exact historical repository observation, and each logical scope must
    /// have been effective at that observation's ledger revision.
    pub(crate) fn validate_assignment_span(&self, assignment: &RepositorySpanBasis) -> Result<()> {
        if assignment.repository() != self.repository() {
            return Err(corrupt(
                "repository assignment span belongs to another repository",
            ));
        }
        let mut matched_effective_baseline = false;
        for captured in self.history.iter().filter(|basis| {
            basis.whole_repository_basis.observation == assignment.portable_basis().observation
        }) {
            let mut all_sources_were_effective = true;
            for source in assignment.source_basis().revisions() {
                if source.scope().repository() != self.repository().repository()
                    || self.effective_revision_through(source.scope(), captured.revision())?
                        != source.repository_revision()
                {
                    all_sources_were_effective = false;
                    break;
                }
            }
            if all_sources_were_effective {
                matched_effective_baseline = true;
                break;
            }
        }
        if !matched_effective_baseline {
            return Err(corrupt(
                "repository assignment span has no historical physical baseline at which its source was effective",
            ));
        }
        Ok(())
    }

    /// Cross-validates the repository-history half of one completed worker
    /// span. The lifecycle assignment and result are immutable, but only the
    /// repository ledger can prove that their logical successor was adopted
    /// with the exact physical start/end and path impact.
    pub(crate) fn validate_role_span(
        &self,
        assignment: &RepositorySpanBasis,
        evidence: &RepositorySpanEvidence,
        attempt: RoleAttemptPath,
    ) -> Result<()> {
        self.validate_owner_span(
            assignment,
            evidence,
            RepositoryChangeProvenance::Role(attempt),
        )
    }

    pub(crate) fn validate_effect_span(
        &self,
        assignment: &RepositorySpanBasis,
        evidence: &RepositorySpanEvidence,
        checkout: EffectCheckout,
    ) -> Result<()> {
        self.validate_owner_span(
            assignment,
            evidence,
            RepositoryChangeProvenance::Effect(checkout),
        )
    }

    fn validate_owner_span(
        &self,
        assignment: &RepositorySpanBasis,
        evidence: &RepositorySpanEvidence,
        provenance: RepositoryChangeProvenance,
    ) -> Result<()> {
        let assignment_basis = assignment.portable_basis();
        let span = evidence.portable_evidence();
        if assignment.repository() != self.repository()
            || evidence.repository() != self.repository()
            || assignment.source_basis() != evidence.before_basis()
            || assignment_basis.observation.identity != span.identity
            || &assignment_basis.observation.snapshot.commit != span.base()
            || &assignment_basis.scope != span.scope()
            || &assignment_basis.observation.snapshot.reference != span.reference()
        {
            return Err(corrupt(
                "repository span disagrees with its frozen physical assignment basis",
            ));
        }
        let revision = evidence.adopted_revision().map_err(as_corrupt)?;
        let adopted = self
            .basis(revision)
            .ok_or_else(|| corrupt("repository span references a missing adopted basis"))?;
        let predecessor = adopted
            .predecessor()
            .and_then(|revision| self.basis(revision))
            .ok_or_else(|| corrupt("repository span lacks its predecessor basis"))?;
        let impact = evidence.impact().map_err(as_corrupt)?;
        for before in assignment.source_basis().revisions() {
            if self.effective_revision_through(before.scope(), predecessor.revision())?
                != before.repository_revision()
            {
                return Err(corrupt(
                    "repository span did not start from the effective predecessor authority",
                ));
            }
        }
        let expected_after =
            advance_source_basis_for_impact(assignment.source_basis(), revision, &impact)?;
        if adopted.kind() != RepositoryChangeKind::Adopt
            || adopted.provenance() != Some(provenance)
            || adopted.impact() != &impact
            || evidence.after_basis() != &expected_after
            || adopted.span_proof().is_some()
            || predecessor.snapshot()? != assignment_basis.observation.snapshot
            || predecessor.whole_repository_basis.observation.identity
                != assignment_basis.observation.identity
            || adopted.whole_repository_basis.observation.identity != span.identity
            || !adopted.snapshot()?.matches_portable_span_end(span)
            || adopted.snapshot()?.status != assignment_basis.observation.snapshot.status
        {
            return Err(corrupt(
                "adopted repository basis contradicts its exact owner span evidence",
            ));
        }
        Ok(())
    }
}

/// Physical checkout basis supplied only to a source-mutating assignment.
#[derive(Clone, Eq, PartialEq, Serialize)]
pub(crate) struct RepositorySpanBasis {
    repository: RepositoryKey,
    source_basis: SourceBasis,
    basis: PortableSpanBasis,
}

impl fmt::Debug for RepositorySpanBasis {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RepositorySpanBasis")
            .field("repository", &self.repository)
            .field("source_basis", &self.source_basis)
            .finish_non_exhaustive()
    }
}

impl RepositorySpanBasis {
    pub(crate) fn new(
        repository: RepositoryKey,
        source_basis: SourceBasis,
        basis: SpanBasis,
    ) -> Result<Self> {
        validate_operational_scopes(
            &repository,
            source_basis.scopes().cloned().collect(),
            basis.scope(),
        )?;
        Ok(Self {
            repository,
            source_basis,
            basis: PortableSpanBasis::from_native(&basis)?,
        })
    }

    #[must_use]
    pub const fn repository(&self) -> &RepositoryKey {
        &self.repository
    }

    #[must_use]
    pub const fn source_basis(&self) -> &SourceBasis {
        &self.source_basis
    }

    #[must_use]
    const fn portable_basis(&self) -> &PortableSpanBasis {
        &self.basis
    }

    pub(crate) fn native_basis(&self) -> Result<SpanBasis> {
        self.basis.native()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RepositorySpanBasisWire {
    repository: RepositoryKey,
    source_basis: SourceBasis,
    basis: PortableSpanBasis,
}

impl<'de> Deserialize<'de> for RepositorySpanBasis {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = RepositorySpanBasisWire::deserialize(deserializer)?;
        validate_operational_scopes(
            &wire.repository,
            wire.source_basis.scopes().cloned().collect(),
            &wire.basis.scope,
        )
        .map_err(de::Error::custom)?;
        Ok(Self {
            repository: wire.repository,
            source_basis: wire.source_basis,
            basis: wire.basis,
        })
    }
}

/// Repository-explicit evidence for one successfully derived physical span.
#[derive(Clone, Eq, PartialEq, Serialize)]
pub(crate) struct RepositorySpanEvidence {
    repository: RepositoryKey,
    before_basis: SourceBasis,
    after_basis: SourceBasis,
    evidence: PortableSpanEvidence,
}

impl fmt::Debug for RepositorySpanEvidence {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RepositorySpanEvidence")
            .field("repository", &self.repository)
            .field("before_basis", &self.before_basis)
            .field("after_basis", &self.after_basis)
            .finish_non_exhaustive()
    }
}

impl RepositorySpanEvidence {
    pub(crate) fn new(
        repository: RepositoryKey,
        before_basis: SourceBasis,
        after_basis: SourceBasis,
        evidence: SpanEvidence,
    ) -> Result<Self> {
        Self::from_portable(
            repository,
            before_basis,
            after_basis,
            PortableSpanEvidence::from_native(&evidence)?,
        )
    }

    fn from_portable(
        repository: RepositoryKey,
        before_basis: SourceBasis,
        after_basis: SourceBasis,
        evidence: PortableSpanEvidence,
    ) -> Result<Self> {
        if !before_basis.has_same_scopes(&after_basis)
            || before_basis == after_basis
            || before_basis.revisions().iter().any(|before| {
                after_basis
                    .revision_for(before.scope())
                    .is_none_or(|after| after < before.repository_revision())
            })
        {
            return Err(invalid(
                "repository span evidence must establish changed authority for the same exact scopes",
            ));
        }
        validate_operational_scopes(
            &repository,
            before_basis.scopes().cloned().collect(),
            evidence.scope(),
        )?;
        let value = Self {
            repository,
            before_basis,
            after_basis,
            evidence,
        };
        value.validate_logical_impact()?;
        Ok(value)
    }

    #[must_use]
    pub const fn repository(&self) -> &RepositoryKey {
        &self.repository
    }

    #[must_use]
    pub const fn before_basis(&self) -> &SourceBasis {
        &self.before_basis
    }

    #[must_use]
    pub const fn after_basis(&self) -> &SourceBasis {
        &self.after_basis
    }

    #[must_use]
    const fn portable_evidence(&self) -> &PortableSpanEvidence {
        &self.evidence
    }

    fn impact(&self) -> Result<RepositoryImpact> {
        portable_span_impact(&self.evidence)
    }

    fn adopted_revision(&self) -> Result<RepositoryRevision> {
        let revisions = self
            .before_basis
            .revisions()
            .iter()
            .filter_map(|before| {
                self.after_basis
                    .revision_for(before.scope())
                    .filter(|after| *after != before.repository_revision())
            })
            .collect::<BTreeSet<_>>();
        if revisions.len() != 1 {
            return Err(invalid(
                "repository span evidence must establish one exact adopted revision",
            ));
        }
        Ok(*revisions.iter().next().expect("one revision exists"))
    }

    fn validate_logical_impact(&self) -> Result<()> {
        let impact = self.impact()?;
        let adopted = self.adopted_revision()?;
        for before in self.before_basis.revisions() {
            let after = self
                .after_basis
                .revision_for(before.scope())
                .expect("equal scope sets were checked");
            let changed = after != before.repository_revision();
            if changed != impact.intersects(before.scope()) || changed && after != adopted {
                return Err(invalid(
                    "repository span logical revisions do not exactly match its changed paths",
                ));
            }
        }
        Ok(())
    }
}

pub(crate) fn span_impact(evidence: &SpanEvidence) -> Result<RepositoryImpact> {
    impact_from_commits(evidence.commits())
}

fn portable_span_impact(evidence: &PortableSpanEvidence) -> Result<RepositoryImpact> {
    impact_from_commits(evidence.commits())
}

fn impact_from_commits(commits: &[CommitEvidence]) -> Result<RepositoryImpact> {
    let paths = commits
        .iter()
        .flat_map(|commit| commit.parent_diffs())
        .flat_map(|diff| diff.changes())
        .map(|change| change.path().clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    Ok(RepositoryImpact::Paths(RepositoryPaths::new(paths)?))
}

fn advance_source_basis_for_impact(
    before: &SourceBasis,
    next: RepositoryRevision,
    impact: &RepositoryImpact,
) -> Result<SourceBasis> {
    SourceBasis::new(
        before
            .revisions()
            .iter()
            .map(|revision| {
                SourceRevision::new(
                    revision.scope().clone(),
                    if impact.intersects(revision.scope()) {
                        next
                    } else {
                        revision.repository_revision()
                    },
                )
            })
            .collect(),
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RepositorySpanEvidenceWire {
    repository: RepositoryKey,
    before_basis: SourceBasis,
    after_basis: SourceBasis,
    evidence: PortableSpanEvidence,
}

impl<'de> Deserialize<'de> for RepositorySpanEvidence {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = RepositorySpanEvidenceWire::deserialize(deserializer)?;
        Self::from_portable(
            wire.repository,
            wire.before_basis,
            wire.after_basis,
            wire.evidence,
        )
        .map_err(de::Error::custom)
    }
}

/// Repository-explicit live file-reference observation.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RepositoryFileReference {
    repository: RepositoryKey,
    repository_revision: RepositoryRevision,
    observation: FileReferenceObservation,
}

impl RepositoryFileReference {
    #[must_use]
    pub const fn new(
        repository: RepositoryKey,
        repository_revision: RepositoryRevision,
        observation: FileReferenceObservation,
    ) -> Self {
        Self {
            repository,
            repository_revision,
            observation,
        }
    }

    #[must_use]
    pub const fn repository(&self) -> &RepositoryKey {
        &self.repository
    }

    #[must_use]
    pub const fn repository_revision(&self) -> RepositoryRevision {
        self.repository_revision
    }

    #[must_use]
    pub const fn observation(&self) -> &FileReferenceObservation {
        &self.observation
    }
}

/// Repository-explicit immutable blob evidence.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct RepositoryBlobEvidence {
    repository: RepositoryKey,
    repository_revision: RepositoryRevision,
    path: RepoPath,
    mode: BlobMode,
    content: Box<[u8]>,
}

impl RepositoryBlobEvidence {
    const MAX_CONTENT_BYTES: usize = 16 * 1024 * 1024;

    pub(crate) fn new(
        repository: RepositoryKey,
        repository_revision: RepositoryRevision,
        evidence: BlobEvidence,
    ) -> Result<Self> {
        if evidence.content().len() > Self::MAX_CONTENT_BYTES {
            return Err(CoreError::message(
                ErrorKind::ResourceLimit,
                Phase::Repository,
                "repository blob result exceeds the public evidence limit",
            ));
        }
        Ok(Self {
            repository,
            repository_revision,
            path: evidence.path().clone(),
            mode: evidence.mode(),
            content: evidence.content().into(),
        })
    }

    #[must_use]
    pub const fn repository(&self) -> &RepositoryKey {
        &self.repository
    }

    #[must_use]
    pub const fn repository_revision(&self) -> RepositoryRevision {
        self.repository_revision
    }

    #[must_use]
    pub const fn path(&self) -> &RepoPath {
        &self.path
    }

    #[must_use]
    pub const fn mode(&self) -> BlobMode {
        self.mode
    }

    #[must_use]
    pub fn content(&self) -> &[u8] {
        &self.content
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RepositoryBlobEvidenceWire {
    repository: RepositoryKey,
    repository_revision: RepositoryRevision,
    path: RepoPath,
    mode: BlobMode,
    content: BoundedRepositoryBlobContent,
}

struct BoundedRepositoryBlobContent(Vec<u8>);

impl<'de> Deserialize<'de> for BoundedRepositoryBlobContent {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct Visitor;

        impl<'de> de::Visitor<'de> for Visitor {
            type Value = BoundedRepositoryBlobContent;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(
                    formatter,
                    "at most {} repository blob bytes",
                    RepositoryBlobEvidence::MAX_CONTENT_BYTES
                )
            }

            fn visit_seq<A>(self, mut sequence: A) -> std::result::Result<Self::Value, A::Error>
            where
                A: de::SeqAccess<'de>,
            {
                let mut bytes = Vec::new();
                while let Some(byte) = sequence.next_element::<u8>()? {
                    if bytes.len() == RepositoryBlobEvidence::MAX_CONTENT_BYTES {
                        return Err(de::Error::custom(
                            "repository blob result exceeds the public evidence limit",
                        ));
                    }
                    bytes.push(byte);
                }
                Ok(BoundedRepositoryBlobContent(bytes))
            }
        }

        deserializer.deserialize_seq(Visitor)
    }
}

impl<'de> Deserialize<'de> for RepositoryBlobEvidence {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = RepositoryBlobEvidenceWire::deserialize(deserializer)?;
        if wire.mode == BlobMode::Symlink {
            if wire.content.0.len() > MAX_WORKTREE_LOCATION_BYTES {
                return Err(de::Error::custom(
                    "repository symlink target exceeds the path limit",
                ));
            }
            std::str::from_utf8(&wire.content.0)
                .map_err(|_| de::Error::custom("repository symlink target is not UTF-8"))?;
        }
        Ok(Self {
            repository: wire.repository,
            repository_revision: wire.repository_revision,
            path: wire.path,
            mode: wire.mode,
            content: wire.content.0.into_boxed_slice(),
        })
    }
}

pub(crate) fn normalize_scopes(mut scopes: Vec<GitScope>) -> Result<Box<[GitScope]>> {
    scopes.sort();
    if scopes.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(invalid("Git scopes must be unique"));
    }
    for (index, scope) in scopes.iter().enumerate() {
        if scopes
            .iter()
            .enumerate()
            .any(|(other_index, other)| index != other_index && other.subsumes(scope))
        {
            return Err(invalid(
                "Git scopes cannot contain redundant exact or descendant authority",
            ));
        }
    }
    Ok(scopes.into_boxed_slice())
}

pub(crate) fn change_scope(scopes: &[GitScope]) -> Result<ChangeScope> {
    if scopes.is_empty() {
        return Err(invalid("an operational Git scope cannot be empty"));
    }
    if scopes
        .iter()
        .any(|scope| matches!(scope.selector(), GitSelector::EntireRepository))
    {
        return Ok(ChangeScope::entire_repository());
    }
    let selectors = scopes.iter().map(|scope| match scope.selector() {
        GitSelector::EntireRepository => unreachable!("handled above"),
        GitSelector::Exact(path) => PathSelector::exact(path.clone()),
        GitSelector::Subtree(path) => PathSelector::subtree(path.clone()),
    });
    ChangeScope::paths(selectors).map_err(invalid)
}

fn validate_source_revisions(revisions: &[SourceRevision]) -> Result<()> {
    if revisions
        .windows(2)
        .any(|pair| pair[0].scope() >= pair[1].scope())
    {
        return Err(invalid(
            "source revisions must have strictly sorted, unique scopes",
        ));
    }
    Ok(())
}

fn validate_operational_scopes(
    repository: &RepositoryKey,
    scopes: Vec<GitScope>,
    physical: &ChangeScope,
) -> Result<Box<[GitScope]>> {
    let scopes = normalize_scopes(scopes)?;
    if scopes
        .iter()
        .any(|scope| scope.repository() != repository.repository())
    {
        return Err(invalid(
            "operational Git scopes belong to a different repository key",
        ));
    }
    if &change_scope(&scopes)? != physical {
        return Err(invalid(
            "physical span scope differs from its logical authored Git scopes",
        ));
    }
    Ok(scopes)
}

fn is_descendant(path: &RepoPath, ancestor: &RepoPath) -> bool {
    path.as_str()
        .strip_prefix(ancestor.as_str())
        .is_some_and(|suffix| suffix.starts_with('/'))
}

const MAX_WORKTREE_LOCATION_BYTES: usize = 4096;

fn validate_worktree_location(platform: WorktreePlatform, path: &str) -> Result<()> {
    if path.is_empty()
        || path.len() > MAX_WORKTREE_LOCATION_BYTES
        || path.chars().any(char::is_control)
        || path.contains('\\')
    {
        return Err(invalid(
            "worktree location must be a canonical absolute UTF-8 path",
        ));
    }
    let components_are_canonical = |components: &str| {
        components
            .split('/')
            .all(|component| !component.is_empty() && component != "." && component != "..")
    };
    let canonical = match platform {
        WorktreePlatform::Unix => {
            path == "/" || path.strip_prefix('/').is_some_and(components_are_canonical)
        }
        WorktreePlatform::Windows => {
            let bytes = path.as_bytes();
            let drive = bytes.len() >= 3
                && bytes[0].is_ascii_alphabetic()
                && bytes[1] == b':'
                && bytes[2] == b'/'
                && (bytes.len() == 3 || components_are_canonical(&path[3..]));
            let unc = path.strip_prefix("//").is_some_and(|remainder| {
                let mut components = remainder.split('/');
                let server = components.next();
                let share = components.next();
                server.is_some_and(|value| !value.is_empty() && value != "." && value != "..")
                    && share.is_some_and(|value| !value.is_empty() && value != "." && value != "..")
                    && components.all(|value| !value.is_empty() && value != "." && value != "..")
            });
            drive || unc
        }
    };
    if !canonical {
        return Err(invalid(
            "worktree location is not canonical and absolute for its declared platform",
        ));
    }
    Ok(())
}

fn map_basis_error(error: pisct_git::GitError) -> CoreError {
    CoreError::with_source(
        ErrorKind::CorruptState,
        Phase::Decode,
        "persisted portable repository basis cannot be reconstructed on this host",
        error,
    )
}

fn invalid(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::InvalidInput, Phase::Repository, message)
}

fn stale(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::Stale, Phase::Repository, message)
}

fn corrupt(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::CorruptState, Phase::Decode, message)
}

fn as_corrupt(error: CoreError) -> CoreError {
    CoreError::with_source(
        ErrorKind::CorruptState,
        Phase::Decode,
        "persisted repository evidence violates its domain contract",
        error,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WorkspaceName;

    fn repository_name() -> RepositoryName {
        RepositoryName::new("core").expect("repository")
    }

    fn scope(selector: GitSelector) -> GitScope {
        GitScope::new(repository_name(), selector)
    }

    #[test]
    fn source_basis_is_scope_local_and_strict_on_the_wire() {
        let task = scope(GitSelector::Subtree(
            RepoPath::parse("src/task").expect("path"),
        ));
        let docs = scope(GitSelector::Exact(
            RepoPath::parse("README.md").expect("path"),
        ));
        let authority = SourceBasis::new(vec![
            SourceRevision::new(task.clone(), RepositoryRevision::new(2).expect("revision")),
            SourceRevision::new(docs.clone(), RepositoryRevision::INITIAL),
        ])
        .expect("basis");
        let required = SourceBasis::new(vec![SourceRevision::new(
            task.clone(),
            RepositoryRevision::new(2).expect("revision"),
        )])
        .expect("required");
        assert!(authority.covers(&required));
        let stale = SourceBasis::new(vec![SourceRevision::new(task, RepositoryRevision::INITIAL)])
            .expect("stale");
        assert!(!authority.covers(&stale));

        let mut wire = serde_json::to_value(&authority).expect("serialize");
        wire["revisions"]
            .as_array_mut()
            .expect("revisions")
            .reverse();
        assert!(serde_json::from_value::<SourceBasis>(wire).is_err());
    }

    #[test]
    fn source_basis_preserves_explicit_overlap_across_planning_snapshots() {
        let repository = repository_name();
        let entire = GitScope::new(repository.clone(), GitSelector::EntireRepository);
        let task = GitScope::new(
            repository,
            GitSelector::Subtree(RepoPath::parse("src/task").expect("path")),
        );
        let basis = SourceBasis::new(vec![
            SourceRevision::new(entire.clone(), RepositoryRevision::INITIAL),
            SourceRevision::new(task.clone(), RepositoryRevision::new(2).expect("revision")),
        ])
        .expect("overlapping before/current scopes remain explicit");
        assert_eq!(
            basis.revision_for(&entire),
            Some(RepositoryRevision::INITIAL)
        );
        assert_eq!(
            basis.revision_for(&task),
            Some(RepositoryRevision::new(2).expect("revision"))
        );
    }

    #[test]
    fn scope_normalization_rejects_redundant_descendants() {
        let repository = repository_name();
        let parent = GitScope::new(
            repository.clone(),
            GitSelector::Subtree(RepoPath::parse("src").expect("path")),
        );
        let child = GitScope::new(
            repository,
            GitSelector::Exact(RepoPath::parse("src/lib.rs").expect("path")),
        );
        assert!(normalize_scopes(vec![parent.clone(), child]).is_err());
        assert!(
            SourceBasis::new(vec![
                SourceRevision::new(parent.clone(), RepositoryRevision::INITIAL),
                SourceRevision::new(parent, RepositoryRevision::INITIAL),
            ])
            .is_err()
        );
    }

    #[test]
    fn repository_key_remains_logical_across_physical_reattachment() {
        let key = RepositoryKey::new(
            WorkspaceName::new("workspace").expect("workspace"),
            repository_name(),
        );
        let encoded = serde_json::to_value(&key).expect("serialize");
        assert_eq!(
            serde_json::from_value::<RepositoryKey>(encoded).expect("round trip"),
            key
        );
        assert_eq!(RepositoryRevision::INITIAL.get(), 1);
        assert!(RepositoryRevision::new(0).is_err());
    }

    #[test]
    fn worktree_locations_are_canonical_portable_and_strict() {
        for location in [
            WorktreeLocation::new(WorktreePlatform::Unix, "/").expect("Unix root"),
            WorktreeLocation::new(WorktreePlatform::Unix, "/workspace/repository")
                .expect("Unix path"),
            WorktreeLocation::new(WorktreePlatform::Windows, "C:/").expect("drive root"),
            WorktreeLocation::new(WorktreePlatform::Windows, "//server/share/repository")
                .expect("UNC path"),
        ] {
            let wire = serde_json::to_value(&location).expect("serialize");
            assert_eq!(
                serde_json::from_value::<WorktreeLocation>(wire).expect("round trip"),
                location
            );
        }
        for invalid in [
            (WorktreePlatform::Unix, "/workspace//repository"),
            (WorktreePlatform::Unix, "/workspace/../repository"),
            (WorktreePlatform::Windows, "C://repository"),
            (WorktreePlatform::Windows, "//server"),
            (WorktreePlatform::Windows, "C:/repository\nother"),
        ] {
            assert!(WorktreeLocation::new(invalid.0, invalid.1).is_err());
        }
        assert_eq!(
            WorktreeLocation::from_stored_identity_path(Path::new("C:\\workspace\\repository"))
                .expect("foreign Windows identity"),
            WorktreeLocation::new(WorktreePlatform::Windows, "C:/workspace/repository")
                .expect("portable Windows identity")
        );
        let foreign = WorktreeLocation::new(
            if WorktreePlatform::current() == WorktreePlatform::Unix {
                WorktreePlatform::Windows
            } else {
                WorktreePlatform::Unix
            },
            if WorktreePlatform::current() == WorktreePlatform::Unix {
                "C:/workspace/repository"
            } else {
                "/workspace/repository"
            },
        )
        .expect("foreign location");
        assert_eq!(
            foreign
                .native_path()
                .expect_err("reattachment required")
                .kind(),
            ErrorKind::Unavailable
        );

        let mut wire = serde_json::to_value(&foreign).expect("serialize");
        wire["extra"] = serde_json::json!(true);
        assert!(serde_json::from_value::<WorktreeLocation>(wire).is_err());
    }
}
