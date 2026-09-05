use super::*;

/// Exact workspace-epoch precondition frozen into a repository preview.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub enum WorkspaceGuard {
    /// The workspace has no persisted mutation epoch yet.
    Absent,
    /// The workspace must still have this exact epoch.
    Exact(WorkspaceEpoch),
}

impl WorkspaceGuard {
    /// Returns the epoch produced by one successful guarded mutation.
    pub(crate) fn result_epoch(self) -> crate::Result<WorkspaceEpoch> {
        match self {
            Self::Absent => Ok(WorkspaceEpoch::INITIAL),
            Self::Exact(epoch) => epoch
                .checked_next()
                .ok_or_else(|| resource_limit("workspace mutation epoch is exhausted")),
        }
    }
}

/// Reads one current workspace-local repository attachment.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct RepositoryQuery {
    repository: RepositoryKey,
}

impl RepositoryQuery {
    #[must_use]
    pub const fn new(repository: RepositoryKey) -> Self {
        Self { repository }
    }

    #[must_use]
    pub const fn repository(&self) -> &RepositoryKey {
        &self.repository
    }
}

/// Observes a proposed first attachment, adoption, or reattachment without
/// mutating repository authority.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct RepositoryPreviewQuery {
    repository: RepositoryKey,
    worktree: PathBuf,
}

impl RepositoryPreviewQuery {
    pub fn new(repository: RepositoryKey, worktree: PathBuf) -> crate::Result<Self> {
        validate_worktree_argument(&worktree)?;
        Ok(Self {
            repository,
            worktree,
        })
    }

    #[must_use]
    pub const fn repository(&self) -> &RepositoryKey {
        &self.repository
    }

    #[must_use]
    pub fn worktree(&self) -> &Path {
        &self.worktree
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
struct RepositoryPreviewQueryWire {
    repository: RepositoryKey,
    worktree: PathBuf,
}

#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(
    RepositoryPreviewQuery,
    RepositoryPreviewQueryWire,
    "RepositoryPreviewQuery"
);

impl<'de> Deserialize<'de> for RepositoryPreviewQuery {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = RepositoryPreviewQueryWire::deserialize(deserializer)?;
        Self::new(wire.repository, wire.worktree).map_err(serde::de::Error::custom)
    }
}

/// One live lifecycle owner which intersects a proposed repository change.
#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct RepositoryBlockingOwner {
    project: ProjectKey,
    execution: crate::ExecutionReference,
}

impl RepositoryBlockingOwner {
    #[must_use]
    pub const fn new(project: ProjectKey, execution: crate::ExecutionReference) -> Self {
        Self { project, execution }
    }

    #[must_use]
    pub const fn project(&self) -> &ProjectKey {
        &self.project
    }

    #[must_use]
    pub const fn execution(&self) -> &crate::ExecutionReference {
        &self.execution
    }
}

/// Compact logical preview of a repository change.
///
/// Exact Git observations remain owner-private transient evidence. A preview
/// therefore must be confirmed through the same live owner, which reobserves
/// the requested worktree before committing any authority change.
#[derive(Clone, Eq, PartialEq, Serialize)]
pub struct RepositoryChangePreview {
    repository: RepositoryKey,
    guard: WorkspaceGuard,
    previous_revision: Option<RepositoryRevision>,
    next_revision: RepositoryRevision,
    kind: RepositoryChangeKind,
    head: crate::RepositoryHeadIdentity,
    impact: RepositoryImpact,
    affected_projects: Box<[ProjectKey]>,
    blockers: Box<[RepositoryBlockingOwner]>,
}

impl fmt::Debug for RepositoryChangePreview {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RepositoryChangePreview")
            .field("repository", &self.repository)
            .field("guard", &self.guard)
            .field("previous_revision", &self.previous_revision)
            .field("next_revision", &self.next_revision)
            .field("kind", &self.kind)
            .field("impact", &self.impact)
            .field("affected_project_count", &self.affected_projects.len())
            .field("blocker_count", &self.blockers.len())
            .finish_non_exhaustive()
    }
}

/// Grouped normalized inputs for a repository preview.
pub(crate) struct RepositoryChangePreviewParts {
    pub repository: RepositoryKey,
    pub guard: WorkspaceGuard,
    pub previous_revision: Option<RepositoryRevision>,
    pub next_revision: RepositoryRevision,
    pub kind: RepositoryChangeKind,
    pub head: crate::RepositoryHeadIdentity,
    pub impact: RepositoryImpact,
    pub affected_projects: Vec<ProjectKey>,
    pub blockers: Vec<RepositoryBlockingOwner>,
}

impl RepositoryChangePreview {
    pub(crate) fn new(parts: RepositoryChangePreviewParts) -> crate::Result<Self> {
        let RepositoryChangePreviewParts {
            repository,
            guard,
            previous_revision,
            next_revision,
            kind,
            head,
            impact,
            affected_projects,
            blockers,
        } = parts;
        let expected_next = previous_revision
            .map_or(
                Some(RepositoryRevision::INITIAL),
                RepositoryRevision::checked_next,
            )
            .ok_or_else(|| resource_limit("repository revision is exhausted"))?;
        if next_revision != expected_next {
            return Err(invalid(
                "repository preview does not consume the exact next revision",
            ));
        }
        let valid_shape = matches!(
            (previous_revision, kind, &impact),
            (
                None,
                RepositoryChangeKind::Attach,
                RepositoryImpact::EntireRepository
            ) | (
                Some(_),
                RepositoryChangeKind::Adopt,
                RepositoryImpact::Paths(_) | RepositoryImpact::EntireRepository
            ) | (
                Some(_),
                RepositoryChangeKind::Reattach,
                RepositoryImpact::None | RepositoryImpact::EntireRepository
            )
        );
        if !valid_shape {
            return Err(invalid(
                "repository preview kind, predecessor, and impact contradict one another",
            ));
        }
        if affected_projects.windows(2).any(|pair| pair[0] >= pair[1])
            || affected_projects
                .iter()
                .any(|project| project.workspace() != repository.workspace())
            || blockers.windows(2).any(|pair| pair[0] >= pair[1])
            || blockers.iter().any(|blocker| {
                blocker.project().workspace() != repository.workspace()
                    || blocker.execution().project() != blocker.project()
                    || (!matches!(impact, RepositoryImpact::None)
                        && affected_projects.binary_search(blocker.project()).is_err())
            })
        {
            return Err(invalid(
                "repository preview projects and blockers must be canonical and workspace-local",
            ));
        }
        Ok(Self {
            repository,
            guard,
            previous_revision,
            next_revision,
            kind,
            head,
            impact,
            affected_projects: affected_projects.into_boxed_slice(),
            blockers: blockers.into_boxed_slice(),
        })
    }

    #[must_use]
    pub const fn repository(&self) -> &RepositoryKey {
        &self.repository
    }

    #[must_use]
    pub const fn guard(&self) -> WorkspaceGuard {
        self.guard
    }

    #[must_use]
    pub const fn previous_revision(&self) -> Option<RepositoryRevision> {
        self.previous_revision
    }

    #[must_use]
    pub const fn next_revision(&self) -> RepositoryRevision {
        self.next_revision
    }

    #[must_use]
    pub const fn kind(&self) -> RepositoryChangeKind {
        self.kind
    }

    #[must_use]
    pub const fn head(&self) -> &crate::RepositoryHeadIdentity {
        &self.head
    }

    #[must_use]
    pub const fn impact(&self) -> &RepositoryImpact {
        &self.impact
    }

    #[must_use]
    pub fn affected_projects(&self) -> &[ProjectKey] {
        &self.affected_projects
    }

    #[must_use]
    pub fn blockers(&self) -> &[RepositoryBlockingOwner] {
        &self.blockers
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
struct RepositoryChangePreviewWire {
    repository: RepositoryKey,
    guard: WorkspaceGuard,
    previous_revision: Option<RepositoryRevision>,
    next_revision: RepositoryRevision,
    kind: RepositoryChangeKind,
    head: crate::RepositoryHeadIdentity,
    impact: RepositoryImpact,
    affected_projects: Vec<ProjectKey>,
    blockers: Vec<RepositoryBlockingOwner>,
}

#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(
    RepositoryChangePreview,
    RepositoryChangePreviewWire,
    "RepositoryChangePreview"
);

impl<'de> Deserialize<'de> for RepositoryChangePreview {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = RepositoryChangePreviewWire::deserialize(deserializer)?;
        Self::new(RepositoryChangePreviewParts {
            repository: wire.repository,
            guard: wire.guard,
            previous_revision: wire.previous_revision,
            next_revision: wire.next_revision,
            kind: wire.kind,
            head: wire.head,
            impact: wire.impact,
            affected_projects: wire.affected_projects,
            blockers: wire.blockers,
        })
        .map_err(serde::de::Error::custom)
    }
}

/// Confirms exactly one previously observed repository change.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ConfirmRepository {
    preview: RepositoryChangePreview,
    worktree: PathBuf,
}

impl ConfirmRepository {
    pub fn new(preview: RepositoryChangePreview, worktree: PathBuf) -> crate::Result<Self> {
        validate_worktree_argument(&worktree)?;
        Ok(Self { preview, worktree })
    }

    #[must_use]
    pub const fn preview(&self) -> &RepositoryChangePreview {
        &self.preview
    }

    #[must_use]
    pub fn worktree(&self) -> &Path {
        &self.worktree
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
struct ConfirmRepositoryWire {
    preview: RepositoryChangePreview,
    worktree: PathBuf,
}

#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(
    ConfirmRepository,
    ConfirmRepositoryWire,
    "ConfirmRepository"
);

impl<'de> Deserialize<'de> for ConfirmRepository {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = ConfirmRepositoryWire::deserialize(deserializer)?;
        Self::new(wire.preview, wire.worktree).map_err(serde::de::Error::custom)
    }
}

/// Reads one repository-explicit live file reference at an exact logical basis.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct RepositoryFileReferenceQuery {
    repository: RepositoryKey,
    revision: RepositoryRevision,
    #[cfg_attr(
        feature = "json-schema",
        schemars(with = "crate::schema::RepoPathSchema")
    )]
    path: RepoPath,
    #[cfg_attr(
        feature = "json-schema",
        schemars(with = "crate::schema::SymlinkPolicySchema")
    )]
    symlink_policy: SymlinkPolicy,
}

impl RepositoryFileReferenceQuery {
    #[must_use]
    pub const fn new(
        repository: RepositoryKey,
        revision: RepositoryRevision,
        path: RepoPath,
        symlink_policy: SymlinkPolicy,
    ) -> Self {
        Self {
            repository,
            revision,
            path,
            symlink_policy,
        }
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
    pub const fn path(&self) -> &RepoPath {
        &self.path
    }

    #[must_use]
    pub const fn symlink_policy(&self) -> SymlinkPolicy {
        self.symlink_policy
    }
}

/// Reads one immutable blob from the current exact logical repository basis.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct RepositoryBlobQuery {
    repository: RepositoryKey,
    revision: RepositoryRevision,
    #[cfg_attr(
        feature = "json-schema",
        schemars(with = "crate::schema::RepoPathSchema")
    )]
    path: RepoPath,
    #[cfg_attr(
        feature = "json-schema",
        schemars(with = "crate::schema::BlobRequirementSchema")
    )]
    requirement: BlobRequirement,
}

impl RepositoryBlobQuery {
    #[must_use]
    pub const fn new(
        repository: RepositoryKey,
        revision: RepositoryRevision,
        path: RepoPath,
        requirement: BlobRequirement,
    ) -> Self {
        Self {
            repository,
            revision,
            path,
            requirement,
        }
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
    pub const fn path(&self) -> &RepoPath {
        &self.path
    }

    #[must_use]
    pub const fn requirement(&self) -> BlobRequirement {
        self.requirement
    }
}

fn validate_worktree_argument(path: &Path) -> crate::Result<()> {
    if !path.is_absolute() || path.to_str().is_none() {
        return Err(invalid(
            "repository worktree argument must be an absolute UTF-8 path",
        ));
    }
    Ok(())
}
