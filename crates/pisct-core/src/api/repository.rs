use super::*;

/// Exact workspace-epoch precondition frozen into a repository preview.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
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
struct RepositoryPreviewQueryWire {
    repository: RepositoryKey,
    worktree: PathBuf,
}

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
/// Exact Git observations travel separately in a [`RepositoryPreviewFile`].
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

/// Bounded, non-authoritative evidence for confirmation in a fresh invocation.
///
/// Ordinary output uses [`Self::preview`]. This explicit file also carries the
/// original passive observation and span proof; confirmation must reobserve
/// the repository and check current authority before accepting it.
#[derive(Clone, Eq, PartialEq, Serialize)]
pub struct RepositoryPreviewFile {
    preview: Box<RepositoryChangePreview>,
    observation: Box<pisct_git::RepositoryObservation>,
    span_proof: Option<Box<pisct_git::SpanEvidence>>,
}

impl fmt::Debug for RepositoryPreviewFile {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RepositoryPreviewFile")
            .field("preview", &self.preview)
            .finish_non_exhaustive()
    }
}

impl RepositoryPreviewFile {
    /// Maximum encoded size accepted by this explicit evidence-file contract.
    pub const MAX_BYTES: usize = 64 * 1024 * 1024;

    pub(crate) fn new(
        preview: RepositoryChangePreview,
        observation: pisct_git::RepositoryObservation,
        span_proof: Option<pisct_git::SpanEvidence>,
    ) -> crate::Result<Self> {
        validate_worktree_argument(observation.identity().worktree_root())?;
        if !observation.status().entries().is_empty()
            || preview.head().commit() != observation.head().commit()
            || preview.head().reference() != observation.head().reference()
        {
            return Err(invalid(
                "repository preview contradicts its frozen observation",
            ));
        }
        crate::repository::RepositoryBasis::new_with_span_proof(
            crate::repository::RepositoryBasisParts {
                repository: preview.repository().clone(),
                revision: preview.next_revision(),
                predecessor: preview.previous_revision(),
                established_workspace_epoch: preview.guard().result_epoch()?,
                kind: preview.kind(),
                observation: observation.clone(),
                impact: preview.impact().clone(),
                provenance: None,
            },
            span_proof.clone(),
        )?;
        let file = Self {
            preview: Box::new(preview),
            observation: Box::new(observation),
            span_proof: span_proof.map(Box::new),
        };
        let bytes = serde_json::to_vec(&file).map_err(|error| invalid(error.to_string()))?;
        if bytes.len() > Self::MAX_BYTES {
            return Err(resource_limit(
                "repository preview file exceeds its encoded byte bound",
            ));
        }
        Ok(file)
    }

    /// Compact intent, guards, impact, and blocking owners.
    #[must_use]
    pub fn preview(&self) -> &RepositoryChangePreview {
        &self.preview
    }

    /// Exact canonical root captured in the passive observation.
    #[must_use]
    pub fn worktree(&self) -> &Path {
        self.observation.identity().worktree_root()
    }

    pub(crate) fn observation(&self) -> &pisct_git::RepositoryObservation {
        &self.observation
    }
    pub(crate) fn span_proof(&self) -> Option<&pisct_git::SpanEvidence> {
        self.span_proof.as_deref()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RepositoryPreviewFileWire {
    preview: RepositoryChangePreview,
    observation: pisct_git::RepositoryObservation,
    span_proof: Option<pisct_git::SpanEvidence>,
}

impl<'de> Deserialize<'de> for RepositoryPreviewFile {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = RepositoryPreviewFileWire::deserialize(deserializer)?;
        Self::new(wire.preview, wire.observation, wire.span_proof).map_err(serde::de::Error::custom)
    }
}

/// Confirms exactly one previously observed repository change.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ConfirmRepository {
    preview: RepositoryPreviewFile,
}

impl ConfirmRepository {
    pub fn new(preview: RepositoryPreviewFile) -> crate::Result<Self> {
        Ok(Self { preview })
    }

    #[must_use]
    pub const fn preview(&self) -> &RepositoryPreviewFile {
        &self.preview
    }

    #[must_use]
    pub fn worktree(&self) -> &Path {
        self.preview.worktree()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfirmRepositoryWire {
    preview: RepositoryPreviewFile,
}

impl<'de> Deserialize<'de> for ConfirmRepository {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = ConfirmRepositoryWire::deserialize(deserializer)?;
        Self::new(wire.preview).map_err(serde::de::Error::custom)
    }
}

/// Reads one repository-explicit live file reference at an exact logical basis.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RepositoryFileReferenceQuery {
    repository: RepositoryKey,
    revision: RepositoryRevision,

    path: RepoPath,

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
pub struct RepositoryBlobQuery {
    repository: RepositoryKey,
    revision: RepositoryRevision,

    path: RepoPath,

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
