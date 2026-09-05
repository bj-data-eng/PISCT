use std::path::{Path, PathBuf};

use pisct_git::{
    ChangeScope, CommitEvidence, GitlinkObservation, ObjectFormat, ObjectId, ReferenceName,
    RepositoryObservation, SpanBasis, SpanEvidence, StatusSnapshot, SubmoduleWorktrees,
};
use serde::{Deserialize, Deserializer, Serialize, de};

use crate::{CoreError, ErrorKind, Phase, Result};

/// Minimal immutable Git head identity used to bind a repository preview to
/// one natural confirmation meaning. It intentionally excludes tree, status,
/// administrative paths, and commit-DAG evidence.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub struct RepositoryHeadIdentity {
    #[cfg_attr(
        feature = "json-schema",
        schemars(with = "crate::schema::ReferenceNameSchema")
    )]
    reference: ReferenceName,
    #[cfg_attr(
        feature = "json-schema",
        schemars(with = "crate::schema::ObjectIdSchema")
    )]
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

/// Platform family used to interpret one persisted UTF-8 worktree location.
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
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
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
pub(crate) struct WorktreeLocation {
    platform: WorktreePlatform,
    #[cfg_attr(feature = "json-schema", schemars(length(min = 1, max = 4096)))]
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
    pub(super) reference: ReferenceName,
    pub(super) commit: ObjectId,
    tree: ObjectId,
    pub(super) status: StatusSnapshot,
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

    pub(super) fn matches_span_end(&self, evidence: &SpanEvidence) -> bool {
        self.object_format == evidence.identity().object_format()
            && self.reference == *evidence.reference()
            && self.commit == *evidence.head()
            && self.tree == *evidence.head_tree()
    }

    pub(super) fn matches_portable_span_end(&self, evidence: &PortableSpanEvidence) -> bool {
        self.object_format == evidence.identity.object_format
            && self.reference == *evidence.reference()
            && self.commit == *evidence.head()
            && self.tree == *evidence.head_tree()
    }

    pub(super) fn head_identity(&self) -> RepositoryHeadIdentity {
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
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub(super) struct PortableRepositoryIdentity {
    repository_directory: WorktreeLocation,
    pub(super) worktree_root: WorktreeLocation,
    git_directory: WorktreeLocation,
    #[cfg_attr(
        feature = "json-schema",
        schemars(with = "crate::schema::ObjectFormatSchema")
    )]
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
pub(super) struct PortableRepositoryObservation {
    pub(super) identity: PortableRepositoryIdentity,
    pub(super) snapshot: PortableRepositorySnapshot,
    gitlinks: Box<[GitlinkObservation]>,
    submodule_worktrees: SubmoduleWorktrees,
}

impl PortableRepositoryObservation {
    pub(super) fn from_native(observation: &RepositoryObservation) -> Result<Self> {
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

    pub(super) fn native(&self) -> Result<RepositoryObservation> {
        self.native_with_paths(self.identity.native_paths()?)
    }

    pub(super) fn validation_native(&self) -> Result<RepositoryObservation> {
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
pub(super) struct PortableSpanBasis {
    pub(super) observation: PortableRepositoryObservation,
    pub(super) scope: ChangeScope,
}

impl PortableSpanBasis {
    pub(super) fn from_native(basis: &SpanBasis) -> Result<Self> {
        Ok(Self {
            observation: PortableRepositoryObservation::from_native(basis.observation())?,
            scope: basis.scope().clone(),
        })
    }

    pub(super) fn native(&self) -> Result<SpanBasis> {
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
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub(super) struct PortableSpanEvidence {
    pub(super) identity: PortableRepositoryIdentity,
    #[cfg_attr(
        feature = "json-schema",
        schemars(with = "crate::schema::ReferenceNameSchema")
    )]
    reference: ReferenceName,
    #[cfg_attr(
        feature = "json-schema",
        schemars(with = "crate::schema::ObjectIdSchema")
    )]
    base: ObjectId,
    #[cfg_attr(
        feature = "json-schema",
        schemars(with = "crate::schema::ObjectIdSchema")
    )]
    head: ObjectId,
    #[cfg_attr(
        feature = "json-schema",
        schemars(with = "crate::schema::ObjectIdSchema")
    )]
    head_tree: ObjectId,
    #[cfg_attr(
        feature = "json-schema",
        schemars(with = "crate::schema::ChangeScopeSchema")
    )]
    scope: ChangeScope,
    #[cfg_attr(
        feature = "json-schema",
        schemars(with = "Vec<crate::schema::CommitEvidenceSchema>")
    )]
    commits: Box<[CommitEvidence]>,
}

impl PortableSpanEvidence {
    pub(super) fn from_native(evidence: &SpanEvidence) -> Result<Self> {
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

    pub(super) const fn reference(&self) -> &ReferenceName {
        &self.reference
    }

    pub(super) const fn base(&self) -> &ObjectId {
        &self.base
    }

    pub(super) const fn head(&self) -> &ObjectId {
        &self.head
    }

    pub(super) const fn head_tree(&self) -> &ObjectId {
        &self.head_tree
    }

    pub(super) const fn scope(&self) -> &ChangeScope {
        &self.scope
    }

    pub(super) fn commits(&self) -> &[CommitEvidence] {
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

pub(super) const MAX_WORKTREE_LOCATION_BYTES: usize = 4096;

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
