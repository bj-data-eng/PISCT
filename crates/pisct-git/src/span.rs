use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    ops::ControlFlow,
};

use gix::bstr::{BStr, ByteSlice};
use serde::{Deserialize, Serialize};

use crate::{
    ErrorKind, GitError, GitLimits, GitRuntime, ObjectId, Phase, RepoPath, RepositoryIdentity,
    RepositoryObservation, StatusSnapshot, backend,
};

/// How one canonical repository path participates in a change scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PathSelectorKind {
    Subtree,
    Exact,
}

/// One exact-file or subtree selector in a [`ChangeScope`].
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "PathSelectorWire")]
pub struct PathSelector {
    kind: PathSelectorKind,
    path: RepoPath,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PathSelectorWire {
    kind: PathSelectorKind,
    path: RepoPath,
}

impl TryFrom<PathSelectorWire> for PathSelector {
    type Error = String;

    fn try_from(value: PathSelectorWire) -> Result<Self, Self::Error> {
        Ok(Self {
            kind: value.kind,
            path: value.path,
        })
    }
}

impl PathSelector {
    /// Select exactly one repository path.
    pub fn exact(path: RepoPath) -> Self {
        Self {
            kind: PathSelectorKind::Exact,
            path,
        }
    }

    /// Select one repository path and all of its descendants.
    pub fn subtree(path: RepoPath) -> Self {
        Self {
            kind: PathSelectorKind::Subtree,
            path,
        }
    }

    pub const fn kind(&self) -> PathSelectorKind {
        self.kind
    }

    pub const fn path(&self) -> &RepoPath {
        &self.path
    }

    fn matches(&self, path: &RepoPath) -> bool {
        path == &self.path
            || (self.kind == PathSelectorKind::Subtree
                && is_descendant(path.as_str(), self.path.as_str()))
    }
}

/// A canonical set of paths authorized to appear in derived commit evidence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "ChangeScopeWire")]
pub struct ChangeScope {
    kind: ChangeScopeKind,
    selectors: Vec<PathSelector>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ChangeScopeKind {
    EntireRepository,
    Paths,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChangeScopeWire {
    kind: ChangeScopeKind,
    selectors: Vec<PathSelector>,
}

impl TryFrom<ChangeScopeWire> for ChangeScope {
    type Error = String;

    fn try_from(value: ChangeScopeWire) -> Result<Self, Self::Error> {
        match value.kind {
            ChangeScopeKind::EntireRepository => {
                if !value.selectors.is_empty() {
                    return Err(
                        "an entire-repository scope cannot contain path selectors".to_owned()
                    );
                }
                Ok(Self::entire_repository())
            }
            ChangeScopeKind::Paths => {
                let normalized = normalize_selectors(value.selectors.clone())?;
                if normalized != value.selectors {
                    return Err(
                        "path selectors must be sorted, unique, and free of redundant descendants"
                            .to_owned(),
                    );
                }
                Ok(Self {
                    kind: ChangeScopeKind::Paths,
                    selectors: value.selectors,
                })
            }
        }
    }
}

impl ChangeScope {
    /// Select every path represented by the superproject tree.
    pub const fn entire_repository() -> Self {
        Self {
            kind: ChangeScopeKind::EntireRepository,
            selectors: Vec::new(),
        }
    }

    /// Construct a normalized nonempty exact/subtree selection.
    pub fn paths(selectors: impl IntoIterator<Item = PathSelector>) -> Result<Self, String> {
        Ok(Self {
            kind: ChangeScopeKind::Paths,
            selectors: normalize_selectors(selectors.into_iter().collect())?,
        })
    }

    /// Return `true` when every superproject path is selected.
    pub const fn is_entire_repository(&self) -> bool {
        matches!(self.kind, ChangeScopeKind::EntireRepository)
    }

    /// Return the canonical selectors, or an empty slice for the entire repository.
    pub fn selectors(&self) -> &[PathSelector] {
        &self.selectors
    }

    fn matches(&self, path: &RepoPath) -> bool {
        self.is_entire_repository() || self.selectors.iter().any(|selector| selector.matches(path))
    }
}

fn normalize_selectors(mut selectors: Vec<PathSelector>) -> Result<Vec<PathSelector>, String> {
    if selectors.is_empty() {
        return Err("a path-scoped change scope must contain at least one selector".to_owned());
    }
    selectors.sort_by(|left, right| {
        left.path
            .cmp(&right.path)
            .then_with(|| left.kind.cmp(&right.kind))
    });
    selectors.dedup();
    let mut normalized = Vec::<PathSelector>::with_capacity(selectors.len());
    for selector in selectors {
        if normalized.iter().any(|existing| {
            existing.kind == PathSelectorKind::Subtree
                && (existing.path == selector.path
                    || is_descendant(selector.path.as_str(), existing.path.as_str()))
        }) {
            continue;
        }
        normalized.push(selector);
    }
    Ok(normalized)
}

fn is_descendant(path: &str, ancestor: &str) -> bool {
    path.strip_prefix(ancestor)
        .is_some_and(|suffix| suffix.starts_with('/'))
}

/// Immutable repository observation and path scope from which a span begins.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "SpanBasisWire")]
pub struct SpanBasis {
    observation: RepositoryObservation,
    scope: ChangeScope,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SpanBasisWire {
    observation: RepositoryObservation,
    scope: ChangeScope,
}

impl TryFrom<SpanBasisWire> for SpanBasis {
    type Error = String;

    fn try_from(value: SpanBasisWire) -> Result<Self, Self::Error> {
        validate_basis(&value.observation, &value.scope)?;
        Ok(Self {
            observation: value.observation,
            scope: value.scope,
        })
    }
}

impl SpanBasis {
    /// Capture a pure, immutable span basis from a complete passive observation.
    pub fn capture(
        observation: &RepositoryObservation,
        scope: ChangeScope,
    ) -> Result<Self, GitError> {
        validate_basis(observation, &scope)
            .map_err(|message| GitError::new(ErrorKind::InvalidInput, Phase::Basis, message))?;
        Ok(Self {
            observation: observation.clone(),
            scope,
        })
    }

    pub const fn observation(&self) -> &RepositoryObservation {
        &self.observation
    }

    pub const fn scope(&self) -> &ChangeScope {
        &self.scope
    }

    pub const fn identity(&self) -> &RepositoryIdentity {
        self.observation.identity()
    }

    pub const fn base_commit(&self) -> &ObjectId {
        self.observation.head().commit()
    }

    pub const fn base_tree(&self) -> &ObjectId {
        self.observation.head().tree()
    }

    pub const fn baseline_status(&self) -> &StatusSnapshot {
        self.observation.status()
    }
}

fn validate_basis(observation: &RepositoryObservation, scope: &ChangeScope) -> Result<(), String> {
    for entry in observation.status().entries() {
        if scope.matches(entry.path()) {
            return Err(format!(
                "scope-owned path '{}' is dirty in the basis observation",
                entry.path()
            ));
        }
    }
    if scope.is_entire_repository() {
        return Ok(());
    }
    validate_scope_gitlinks(observation, scope)
}

fn validate_scope_gitlinks(
    observation: &RepositoryObservation,
    scope: &ChangeScope,
) -> Result<(), String> {
    for selector in scope.selectors() {
        for gitlink in observation.gitlinks() {
            let selects_inside = is_descendant(selector.path().as_str(), gitlink.path().as_str());
            let treats_gitlink_as_subtree =
                selector.kind() == PathSelectorKind::Subtree && selector.path() == gitlink.path();
            if selects_inside || treats_gitlink_as_subtree {
                return Err(format!(
                    "scope selector '{}' crosses gitlink '{}'",
                    selector.path(),
                    gitlink.path()
                ));
            }
        }
    }
    Ok(())
}

/// Stable, non-tree Git entry modes represented by path evidence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TreeEntryMode {
    Regular,
    Executable,
    Symlink,
    Gitlink,
}

/// Object identity and mode on one side of a path change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "TreeEntryStateWire")]
pub struct TreeEntryState {
    mode: TreeEntryMode,
    object: ObjectId,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TreeEntryStateWire {
    mode: TreeEntryMode,
    object: ObjectId,
}

impl TryFrom<TreeEntryStateWire> for TreeEntryState {
    type Error = String;

    fn try_from(value: TreeEntryStateWire) -> Result<Self, Self::Error> {
        Ok(Self {
            mode: value.mode,
            object: value.object,
        })
    }
}

impl TreeEntryState {
    fn new(mode: TreeEntryMode, object: ObjectId) -> Self {
        Self { mode, object }
    }

    pub const fn mode(&self) -> TreeEntryMode {
        self.mode
    }

    pub const fn object(&self) -> &ObjectId {
        &self.object
    }
}

/// Stable classification for one tree path change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PathChangeKind {
    Added,
    Modified,
    Deleted,
    TypeChanged,
}

/// One canonical non-tree path change relative to one commit parent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "PathChangeWire")]
pub struct PathChange {
    kind: PathChangeKind,
    path: RepoPath,
    before: Option<TreeEntryState>,
    after: Option<TreeEntryState>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PathChangeWire {
    kind: PathChangeKind,
    path: RepoPath,
    before: Option<TreeEntryState>,
    after: Option<TreeEntryState>,
}

impl TryFrom<PathChangeWire> for PathChange {
    type Error = String;

    fn try_from(value: PathChangeWire) -> Result<Self, Self::Error> {
        let change = Self::new(value.path, value.before, value.after)?;
        if change.kind != value.kind {
            return Err("path-change kind does not match its before/after states".to_owned());
        }
        Ok(change)
    }
}

impl PathChange {
    fn new(
        path: RepoPath,
        before: Option<TreeEntryState>,
        after: Option<TreeEntryState>,
    ) -> Result<Self, String> {
        if before
            .as_ref()
            .zip(after.as_ref())
            .is_some_and(|(before, after)| before.object().format() != after.object().format())
        {
            return Err("path-change entry states use different object formats".to_owned());
        }
        let kind = match (&before, &after) {
            (None, Some(_)) => PathChangeKind::Added,
            (Some(_), None) => PathChangeKind::Deleted,
            (Some(before), Some(after)) if before != after => {
                if before.mode() == after.mode() {
                    PathChangeKind::Modified
                } else {
                    PathChangeKind::TypeChanged
                }
            }
            (None, None) => {
                return Err("a path change must contain at least one entry state".to_owned());
            }
            (Some(_), Some(_)) => {
                return Err("a modification must change object identity or entry mode".to_owned());
            }
        };
        Ok(Self {
            kind,
            path,
            before,
            after,
        })
    }

    pub const fn kind(&self) -> PathChangeKind {
        self.kind
    }

    pub const fn path(&self) -> &RepoPath {
        &self.path
    }

    pub const fn before(&self) -> Option<&TreeEntryState> {
        self.before.as_ref()
    }

    pub const fn after(&self) -> Option<&TreeEntryState> {
        self.after.as_ref()
    }
}

/// Structural changes from one actual parent, or from the empty tree for a root commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "ParentDiffWire")]
pub struct ParentDiff {
    parent: Option<ObjectId>,
    changes: Vec<PathChange>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ParentDiffWire {
    parent: Option<ObjectId>,
    changes: Vec<PathChange>,
}

impl TryFrom<ParentDiffWire> for ParentDiff {
    type Error = String;

    fn try_from(value: ParentDiffWire) -> Result<Self, Self::Error> {
        Self::new(value.parent, value.changes)
    }
}

impl ParentDiff {
    fn new(parent: Option<ObjectId>, changes: Vec<PathChange>) -> Result<Self, String> {
        if changes
            .windows(2)
            .any(|pair| pair[0].path() >= pair[1].path())
        {
            return Err("parent-diff changes must be strictly sorted by path".to_owned());
        }
        let mut format = parent.as_ref().map(ObjectId::format);
        for state in changes
            .iter()
            .flat_map(|change| [change.before(), change.after()])
            .flatten()
        {
            match format {
                Some(expected) if state.object().format() != expected => {
                    return Err("parent diff contains mixed object formats".to_owned());
                }
                None => format = Some(state.object().format()),
                Some(_) => {}
            }
        }
        Ok(Self { parent, changes })
    }

    pub const fn parent(&self) -> Option<&ObjectId> {
        self.parent.as_ref()
    }

    pub fn changes(&self) -> &[PathChange] {
        &self.changes
    }
}

/// One commit and one ordered structural diff for each actual parent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "CommitEvidenceWire")]
pub struct CommitEvidence {
    object: ObjectId,
    tree: ObjectId,
    parents: Vec<ObjectId>,
    subject: String,
    parent_diffs: Vec<ParentDiff>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CommitEvidenceWire {
    object: ObjectId,
    tree: ObjectId,
    parents: Vec<ObjectId>,
    subject: String,
    parent_diffs: Vec<ParentDiff>,
}

impl TryFrom<CommitEvidenceWire> for CommitEvidence {
    type Error = String;

    fn try_from(value: CommitEvidenceWire) -> Result<Self, Self::Error> {
        Self::new(
            value.object,
            value.tree,
            value.parents,
            value.subject,
            value.parent_diffs,
        )
    }
}

impl CommitEvidence {
    fn new(
        object: ObjectId,
        tree: ObjectId,
        parents: Vec<ObjectId>,
        subject: String,
        parent_diffs: Vec<ParentDiff>,
    ) -> Result<Self, String> {
        let format = object.format();
        if tree.format() != format || parents.iter().any(|parent| parent.format() != format) {
            return Err("commit, tree, and parent object formats must match".to_owned());
        }
        if parents.iter().collect::<BTreeSet<_>>().len() != parents.len() {
            return Err("commit parents must be unique while preserving header order".to_owned());
        }
        if subject.contains(['\r', '\n']) {
            return Err("commit subject must be exactly one line".to_owned());
        }
        if parents.is_empty() {
            if parent_diffs.len() != 1 || parent_diffs[0].parent().is_some() {
                return Err("a root commit must contain one empty-tree parent diff".to_owned());
            }
        } else if parent_diffs.len() != parents.len()
            || parent_diffs
                .iter()
                .zip(&parents)
                .any(|(diff, parent)| diff.parent() != Some(parent))
        {
            return Err("parent diffs must match actual parents in commit-header order".to_owned());
        }
        for diff in &parent_diffs {
            for change in diff.changes() {
                for state in [change.before(), change.after()].into_iter().flatten() {
                    if state.object().format() != format {
                        return Err("path-change object format differs from its commit".to_owned());
                    }
                }
            }
        }
        Ok(Self {
            object,
            tree,
            parents,
            subject,
            parent_diffs,
        })
    }

    pub const fn object(&self) -> &ObjectId {
        &self.object
    }

    pub const fn tree(&self) -> &ObjectId {
        &self.tree
    }

    pub fn parents(&self) -> &[ObjectId] {
        &self.parents
    }

    pub fn subject(&self) -> &str {
        &self.subject
    }

    pub fn parent_diffs(&self) -> &[ParentDiff] {
        &self.parent_diffs
    }
}

/// Deterministically ordered evidence for `base..HEAD`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "SpanEvidenceWire")]
pub struct SpanEvidence {
    identity: RepositoryIdentity,
    reference: crate::ReferenceName,
    base: ObjectId,
    head: ObjectId,
    head_tree: ObjectId,
    scope: ChangeScope,
    commits: Vec<CommitEvidence>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SpanEvidenceWire {
    identity: RepositoryIdentity,
    reference: crate::ReferenceName,
    base: ObjectId,
    head: ObjectId,
    head_tree: ObjectId,
    scope: ChangeScope,
    commits: Vec<CommitEvidence>,
}

impl TryFrom<SpanEvidenceWire> for SpanEvidence {
    type Error = String;

    fn try_from(value: SpanEvidenceWire) -> Result<Self, Self::Error> {
        Self::new(
            value.identity,
            value.reference,
            value.base,
            value.head,
            value.head_tree,
            value.scope,
            value.commits,
        )
    }
}

impl SpanEvidence {
    fn new(
        identity: RepositoryIdentity,
        reference: crate::ReferenceName,
        base: ObjectId,
        head: ObjectId,
        head_tree: ObjectId,
        scope: ChangeScope,
        commits: Vec<CommitEvidence>,
    ) -> Result<Self, String> {
        let format = identity.object_format();
        if [base.format(), head.format(), head_tree.format()]
            .into_iter()
            .any(|candidate| candidate != format)
        {
            return Err("span object formats differ from the repository identity".to_owned());
        }
        if commits.is_empty() {
            return Err("span evidence cannot be empty".to_owned());
        }
        if head == base || commits.iter().any(|commit| commit.object() == &base) {
            return Err("the basis commit cannot appear in a nonempty derived span".to_owned());
        }
        if commits
            .iter()
            .any(|commit| commit.object().format() != format)
        {
            return Err("span commit format differs from repository identity".to_owned());
        }
        if commits.last().map(CommitEvidence::object) != Some(&head)
            || commits.last().map(CommitEvidence::tree) != Some(&head_tree)
        {
            return Err("span HEAD must be the final topologically ordered commit".to_owned());
        }
        for commit in &commits {
            for diff in commit.parent_diffs() {
                if diff
                    .changes()
                    .iter()
                    .any(|change| !scope.matches(change.path()))
                {
                    return Err("span contains an out-of-scope path change".to_owned());
                }
            }
        }
        validate_topological_order(&commits)?;
        validate_span_connectivity(&base, &head, &commits)?;
        Ok(Self {
            identity,
            reference,
            base,
            head,
            head_tree,
            scope,
            commits,
        })
    }

    pub const fn identity(&self) -> &RepositoryIdentity {
        &self.identity
    }

    pub const fn reference(&self) -> &crate::ReferenceName {
        &self.reference
    }

    pub const fn base(&self) -> &ObjectId {
        &self.base
    }

    pub const fn head(&self) -> &ObjectId {
        &self.head
    }

    pub const fn head_tree(&self) -> &ObjectId {
        &self.head_tree
    }

    pub const fn scope(&self) -> &ChangeScope {
        &self.scope
    }

    pub fn commits(&self) -> &[CommitEvidence] {
        &self.commits
    }
}

impl GitRuntime {
    /// Derive bounded, deterministic structural evidence from a captured basis to current HEAD.
    pub async fn derive_span(&self, basis: &SpanBasis) -> Result<SpanEvidence, GitError> {
        let basis = basis.clone();
        self.run_blocking(Phase::Span, move |limits| {
            derive_span_blocking(&basis, limits)
        })
        .await
    }

    /// Re-derive and exactly compare immutable span evidence.
    pub async fn verify_span(
        &self,
        basis: &SpanBasis,
        evidence: &SpanEvidence,
    ) -> Result<(), GitError> {
        let basis = basis.clone();
        let evidence = evidence.clone();
        self.run_blocking(Phase::Span, move |limits| {
            let actual = derive_span_blocking(&basis, limits)?;
            if actual != evidence {
                return Err(GitError::new(
                    ErrorKind::IdentityChanged,
                    Phase::Span,
                    "recorded span differs from freshly derived repository evidence",
                ));
            }
            Ok(())
        })
        .await
    }
}

fn derive_span_blocking(basis: &SpanBasis, limits: &GitLimits) -> Result<SpanEvidence, GitError> {
    derive_span_blocking_with_probe(basis, limits, || {})
}

fn derive_span_blocking_with_probe(
    basis: &SpanBasis,
    limits: &GitLimits,
    between_observations: impl FnOnce(),
) -> Result<SpanEvidence, GitError> {
    if basis
        .scope()
        .selectors()
        .iter()
        .any(|selector| selector.path().as_str().len() > limits.max_path_bytes())
    {
        return Err(GitError::new(
            ErrorKind::ResourceLimit,
            Phase::Basis,
            "change-scope selector exceeds max_path_bytes",
        ));
    }
    let before = backend::inspect_worktree(basis.identity().worktree_root(), limits)?;
    validate_current_observation(basis, &before)?;
    let opened = backend::open_identity(before.identity(), limits)?;
    let evidence = derive_from_repository(&opened.repository, basis, &before, limits)?;
    between_observations();
    let after = backend::inspect_worktree(basis.identity().worktree_root(), limits)?;
    if after != before {
        return Err(GitError::new(
            ErrorKind::Unstable,
            Phase::Span,
            "repository identity, HEAD, tree, status, or gitlinks changed during span derivation",
        ));
    }
    Ok(evidence)
}

fn validate_current_observation(
    basis: &SpanBasis,
    current: &RepositoryObservation,
) -> Result<(), GitError> {
    if current.identity() != basis.identity() {
        return Err(GitError::new(
            ErrorKind::IdentityChanged,
            Phase::Basis,
            "repository identity changed since basis capture",
        ));
    }
    if current.head().reference() != basis.observation().head().reference() {
        return Err(GitError::new(
            ErrorKind::IdentityChanged,
            Phase::Basis,
            "symbolic HEAD reference changed since basis capture",
        ));
    }
    if current.status() != basis.baseline_status() {
        let dirty_owned = current
            .status()
            .entries()
            .iter()
            .find(|entry| basis.scope().matches(entry.path()));
        let message = dirty_owned.map_or_else(
            || "pre-existing out-of-scope status changed since basis capture".to_owned(),
            |entry| format!("scope-owned path '{}' is uncommitted", entry.path()),
        );
        return Err(GitError::new(ErrorKind::Unstable, Phase::Status, message));
    }
    validate_scope_gitlinks(current, basis.scope())
        .map_err(|message| GitError::new(ErrorKind::InvalidInput, Phase::Basis, message))?;
    Ok(())
}

#[derive(Debug)]
struct RawCommit {
    object: ObjectId,
    tree: ObjectId,
    parents: Vec<ObjectId>,
    subject: String,
}

fn derive_from_repository(
    repository: &gix::Repository,
    basis: &SpanBasis,
    current: &RepositoryObservation,
    limits: &GitLimits,
) -> Result<SpanEvidence, GitError> {
    let base_id = basis.base_commit().to_gix().map_err(invalid_span_object)?;
    let head_id = current
        .head()
        .commit()
        .to_gix()
        .map_err(invalid_span_object)?;
    let base = load_commit(repository, base_id, limits, false)?;
    if &base.tree != basis.base_tree() {
        return Err(GitError::new(
            ErrorKind::IdentityChanged,
            Phase::Basis,
            "basis commit no longer has the recorded tree",
        ));
    }

    let excluded = collect_ancestry(repository, base_id)?;
    let (raw_commits, reached_base) =
        collect_span_commits(repository, head_id, base_id, &excluded, limits)?;
    if !reached_base {
        return Err(GitError::new(
            ErrorKind::InvalidInput,
            Phase::Span,
            "submission HEAD is not descended from the basis commit",
        ));
    }
    if raw_commits.is_empty() {
        return Err(GitError::new(
            ErrorKind::InvalidInput,
            Phase::Span,
            "submission contains no commits after the basis",
        ));
    }

    let order = topological_order(&raw_commits)?;
    let mut total_changes = 0usize;
    let mut commits = Vec::with_capacity(order.len());
    for object in order {
        let raw = raw_commits.get(&object).ok_or_else(|| {
            GitError::new(
                ErrorKind::Backend,
                Phase::Span,
                "topological commit disappeared",
            )
        })?;
        let commit = repository
            .find_commit(raw.object.to_gix().map_err(invalid_span_object)?)
            .map_err(|error| backend::backend(Phase::Span, "cannot reopen span commit", error))?;
        let tree = commit.tree().map_err(|error| {
            backend::backend(Phase::Span, "cannot read span commit tree", error)
        })?;
        let mut parent_diffs = Vec::with_capacity(raw.parents.len().max(1));
        if raw.parents.is_empty() {
            let empty = repository.empty_tree();
            let changes = diff_trees(
                repository,
                &empty,
                &tree,
                basis.scope(),
                limits,
                &mut total_changes,
            )?;
            parent_diffs.push(ParentDiff::new(None, changes).map_err(evidence_model)?);
        } else {
            for parent in &raw.parents {
                let parent_commit = repository
                    .find_commit(parent.to_gix().map_err(invalid_span_object)?)
                    .map_err(|error| {
                        backend::backend(Phase::Span, "cannot read span parent commit", error)
                    })?;
                let parent_tree = parent_commit.tree().map_err(|error| {
                    backend::backend(Phase::Span, "cannot read span parent tree", error)
                })?;
                let changes = diff_trees(
                    repository,
                    &parent_tree,
                    &tree,
                    basis.scope(),
                    limits,
                    &mut total_changes,
                )?;
                parent_diffs
                    .push(ParentDiff::new(Some(parent.clone()), changes).map_err(evidence_model)?);
            }
        }
        commits.push(
            CommitEvidence::new(
                raw.object.clone(),
                raw.tree.clone(),
                raw.parents.clone(),
                raw.subject.clone(),
                parent_diffs,
            )
            .map_err(evidence_model)?,
        );
    }

    SpanEvidence::new(
        current.identity().clone(),
        current.head().reference().clone(),
        basis.base_commit().clone(),
        current.head().commit().clone(),
        current.head().tree().clone(),
        basis.scope().clone(),
        commits,
    )
    .map_err(evidence_model)
}

fn collect_ancestry(
    repository: &gix::Repository,
    start: gix::ObjectId,
) -> Result<BTreeSet<gix::ObjectId>, GitError> {
    let mut seen = BTreeSet::new();
    let mut pending = vec![start];
    while let Some(object) = pending.pop() {
        if !seen.insert(object) {
            continue;
        }
        let commit = repository.find_commit(object).map_err(|error| {
            backend::backend(Phase::Span, "cannot traverse basis ancestry", error)
        })?;
        let parents = commit
            .parent_ids()
            .map(|parent| parent.detach())
            .collect::<Vec<_>>();
        pending.extend(parents);
    }
    Ok(seen)
}

fn collect_span_commits(
    repository: &gix::Repository,
    head: gix::ObjectId,
    base: gix::ObjectId,
    excluded: &BTreeSet<gix::ObjectId>,
    limits: &GitLimits,
) -> Result<(BTreeMap<ObjectId, RawCommit>, bool), GitError> {
    let mut seen = BTreeSet::<gix::ObjectId>::new();
    let mut pending = vec![head];
    let mut commits = BTreeMap::new();
    let mut reached_base = false;
    while let Some(object) = pending.pop() {
        if object == base {
            reached_base = true;
        }
        if excluded.contains(&object) || !seen.insert(object) {
            continue;
        }
        if seen.len() > limits.max_span_commits() {
            return Err(GitError::new(
                ErrorKind::ResourceLimit,
                Phase::Span,
                "derived span exceeds max_span_commits",
            ));
        }
        let raw = load_commit(repository, object, limits, true)?;
        pending.extend(
            raw.parents
                .iter()
                .map(ObjectId::to_gix)
                .collect::<Result<Vec<_>, _>>()
                .map_err(invalid_span_object)?,
        );
        commits.insert(raw.object.clone(), raw);
    }
    Ok((commits, reached_base))
}

fn load_commit(
    repository: &gix::Repository,
    object: gix::ObjectId,
    limits: &GitLimits,
    read_subject: bool,
) -> Result<RawCommit, GitError> {
    let commit = repository
        .find_commit(object)
        .map_err(|error| backend::backend(Phase::Span, "cannot read commit object", error))?;
    let object = ObjectId::from_gix(commit.id).map_err(invalid_span_object)?;
    let tree = ObjectId::from_gix(
        commit
            .tree_id()
            .map_err(|error| backend::backend(Phase::Span, "cannot decode commit tree", error))?
            .detach(),
    )
    .map_err(invalid_span_object)?;
    let parents = commit
        .parent_ids()
        .map(|parent| ObjectId::from_gix(parent.detach()).map_err(invalid_span_object))
        .collect::<Result<Vec<_>, _>>()?;
    if read_subject && parents.len() > limits.max_parents_per_commit() {
        return Err(GitError::new(
            ErrorKind::ResourceLimit,
            Phase::Span,
            "commit exceeds max_parents_per_commit",
        ));
    }
    if parents.iter().collect::<BTreeSet<_>>().len() != parents.len() {
        return Err(GitError::new(
            ErrorKind::Unsupported,
            Phase::Span,
            "commit contains duplicate parent IDs",
        ));
    }
    let subject = if read_subject {
        let message = commit.message_raw().map_err(|error| {
            backend::backend(Phase::Span, "cannot decode commit message", error)
        })?;
        let subject = message
            .split(|byte| *byte == b'\n')
            .next()
            .unwrap_or_default();
        if subject.len() > limits.max_commit_subject_bytes() {
            return Err(GitError::new(
                ErrorKind::ResourceLimit,
                Phase::Span,
                "commit subject exceeds max_commit_subject_bytes",
            ));
        }
        let subject = subject.to_str().map_err(|_| {
            GitError::new(
                ErrorKind::Unsupported,
                Phase::Span,
                "commit subject is not UTF-8",
            )
        })?;
        if subject.contains('\r') {
            return Err(GitError::new(
                ErrorKind::Unsupported,
                Phase::Span,
                "commit subject contains a carriage return",
            ));
        }
        subject.to_owned()
    } else {
        String::new()
    };
    Ok(RawCommit {
        object,
        tree,
        parents,
        subject,
    })
}

fn topological_order(commits: &BTreeMap<ObjectId, RawCommit>) -> Result<Vec<ObjectId>, GitError> {
    let mut indegree = BTreeMap::<ObjectId, usize>::new();
    let mut children = BTreeMap::<ObjectId, Vec<ObjectId>>::new();
    for (object, commit) in commits {
        let in_span_parents = commit
            .parents
            .iter()
            .filter(|parent| commits.contains_key(*parent))
            .count();
        indegree.insert(object.clone(), in_span_parents);
        for parent in commit
            .parents
            .iter()
            .filter(|parent| commits.contains_key(*parent))
        {
            children
                .entry(parent.clone())
                .or_default()
                .push(object.clone());
        }
    }
    let mut ready = indegree
        .iter()
        .filter_map(|(object, count)| (*count == 0).then_some(object.clone()))
        .collect::<BTreeSet<_>>();
    let mut order = Vec::with_capacity(commits.len());
    while let Some(object) = ready.pop_first() {
        order.push(object.clone());
        if let Some(next) = children.get(&object) {
            for child in next {
                let count = indegree.get_mut(child).ok_or_else(|| {
                    GitError::new(ErrorKind::Backend, Phase::Span, "span graph lost a child")
                })?;
                *count = count.checked_sub(1).ok_or_else(|| {
                    GitError::new(
                        ErrorKind::Backend,
                        Phase::Span,
                        "span graph contains contradictory parent edges",
                    )
                })?;
                if *count == 0 {
                    ready.insert(child.clone());
                }
            }
        }
    }
    if order.len() != commits.len() {
        return Err(GitError::new(
            ErrorKind::Backend,
            Phase::Span,
            "commit graph contains a cycle",
        ));
    }
    Ok(order)
}

fn validate_topological_order(commits: &[CommitEvidence]) -> Result<(), String> {
    let by_id = commits
        .iter()
        .map(|commit| (commit.object().clone(), commit))
        .collect::<BTreeMap<_, _>>();
    if by_id.len() != commits.len() {
        return Err("span commit IDs must be unique".to_owned());
    }
    let raw = by_id
        .iter()
        .map(|(id, commit)| {
            (
                id.clone(),
                RawCommit {
                    object: id.clone(),
                    tree: commit.tree().clone(),
                    parents: commit.parents().to_vec(),
                    subject: commit.subject().to_owned(),
                },
            )
        })
        .collect::<BTreeMap<_, _>>();
    let expected = topological_order(&raw).map_err(|error| error.to_string())?;
    if commits
        .iter()
        .map(CommitEvidence::object)
        .ne(expected.iter())
    {
        return Err(
            "span commits must use parent-before-child order with object-ID tie breaking"
                .to_owned(),
        );
    }
    Ok(())
}

fn validate_span_connectivity(
    base: &ObjectId,
    head: &ObjectId,
    commits: &[CommitEvidence],
) -> Result<(), String> {
    let by_id = commits
        .iter()
        .map(|commit| (commit.object(), commit))
        .collect::<BTreeMap<_, _>>();
    if !commits
        .iter()
        .flat_map(CommitEvidence::parents)
        .any(|parent| parent == base)
    {
        return Err("span commits do not connect directly to the basis ancestry".to_owned());
    }
    let mut reachable = BTreeSet::new();
    let mut pending = vec![head];
    while let Some(object) = pending.pop() {
        if !reachable.insert(object) {
            continue;
        }
        if let Some(commit) = by_id.get(object) {
            pending.extend(
                commit
                    .parents()
                    .iter()
                    .filter(|parent| by_id.contains_key(parent)),
            );
        }
    }
    if reachable.len() != commits.len() {
        return Err("span contains commits that are not reachable from its HEAD".to_owned());
    }
    Ok(())
}

fn diff_trees(
    repository: &gix::Repository,
    old_tree: &gix::Tree<'_>,
    new_tree: &gix::Tree<'_>,
    scope: &ChangeScope,
    limits: &GitLimits,
    total_changes: &mut usize,
) -> Result<Vec<PathChange>, GitError> {
    let traversal_budget = limits
        .max_changes_per_parent()
        .checked_mul(limits.max_path_bytes().saturating_add(1))
        .ok_or_else(|| {
            GitError::new(
                ErrorKind::ResourceLimit,
                Phase::Span,
                "derived tree-diff traversal budget overflowed",
            )
        })?;
    let mut visitor = BoundedDiffVisitor::new(repository, scope, limits, traversal_budget);
    let result = gix::diff::tree(
        gix::objs::TreeRefIter::from_bytes(&old_tree.data, old_tree.id.kind()),
        gix::objs::TreeRefIter::from_bytes(&new_tree.data, new_tree.id.kind()),
        &mut gix::diff::tree::State::default(),
        &repository.objects,
        &mut visitor,
    );
    if let Some(error) = visitor.error {
        return Err(error);
    }
    result
        .map_err(|error| backend::backend(Phase::Span, "cannot structurally diff trees", error))?;
    visitor
        .changes
        .sort_by(|left, right| left.path().cmp(right.path()));
    if visitor
        .changes
        .windows(2)
        .any(|pair| pair[0].path() == pair[1].path())
    {
        return Err(GitError::new(
            ErrorKind::Backend,
            Phase::Span,
            "structural tree diff emitted duplicate leaf paths",
        ));
    }
    *total_changes = total_changes
        .checked_add(visitor.changes.len())
        .ok_or_else(|| {
            GitError::new(
                ErrorKind::ResourceLimit,
                Phase::Span,
                "total span change count overflowed",
            )
        })?;
    if *total_changes > limits.max_total_span_changes() {
        return Err(GitError::new(
            ErrorKind::ResourceLimit,
            Phase::Span,
            "span exceeds max_total_span_changes",
        ));
    }
    Ok(visitor.changes)
}

struct BoundedDiffVisitor<'a> {
    repository: &'a gix::Repository,
    scope: &'a ChangeScope,
    limits: &'a GitLimits,
    path_queue: VecDeque<Vec<u8>>,
    path: Vec<u8>,
    changes: Vec<PathChange>,
    visited_entries: usize,
    traversal_budget: usize,
    error: Option<GitError>,
}

impl<'a> BoundedDiffVisitor<'a> {
    fn new(
        repository: &'a gix::Repository,
        scope: &'a ChangeScope,
        limits: &'a GitLimits,
        traversal_budget: usize,
    ) -> Self {
        Self {
            repository,
            scope,
            limits,
            path_queue: VecDeque::new(),
            path: Vec::new(),
            changes: Vec::new(),
            visited_entries: 0,
            traversal_budget,
            error: None,
        }
    }

    fn push_component(&mut self, component: &BStr) {
        if !self.path.is_empty() {
            self.path.push(b'/');
        }
        self.path.extend_from_slice(component);
    }

    fn pop_component(&mut self) {
        if let Some(index) = self.path.iter().rposition(|byte| *byte == b'/') {
            self.path.truncate(index);
        } else {
            self.path.clear();
        }
    }

    fn fail(&mut self, error: GitError) -> ControlFlow<()> {
        self.error = Some(error);
        ControlFlow::Break(())
    }

    fn record(
        &mut self,
        before: Option<(gix::objs::tree::EntryMode, gix::ObjectId)>,
        after: Option<(gix::objs::tree::EntryMode, gix::ObjectId)>,
    ) -> ControlFlow<()> {
        let before = match before {
            None => None,
            Some(entry) => match entry_state(self.repository, self.limits, entry) {
                Ok(before) => before,
                Err(error) => return self.fail(error),
            },
        };
        let after = match after {
            None => None,
            Some(entry) => match entry_state(self.repository, self.limits, entry) {
                Ok(after) => after,
                Err(error) => return self.fail(error),
            },
        };
        if before.is_none() && after.is_none() {
            return ControlFlow::Continue(());
        }
        if self.path.len() > self.limits.max_path_bytes() {
            return self.fail(GitError::new(
                ErrorKind::ResourceLimit,
                Phase::Span,
                "tree-diff path exceeds max_path_bytes",
            ));
        }
        let path = match self.path.as_bstr().to_str() {
            Ok(path) => path,
            Err(_) => {
                return self.fail(GitError::new(
                    ErrorKind::Unsupported,
                    Phase::Span,
                    "tree diff contains a non-UTF-8 path",
                ));
            }
        };
        let path = match RepoPath::parse(path.to_owned()) {
            Ok(path) => path,
            Err(message) => {
                return self.fail(GitError::new(ErrorKind::Unsupported, Phase::Span, message));
            }
        };
        if !self.scope.matches(&path) {
            return self.fail(GitError::new(
                ErrorKind::InvalidInput,
                Phase::Span,
                format!("derived commit changes out-of-scope path '{path}'"),
            ));
        }
        if self.changes.len() == self.limits.max_changes_per_parent() {
            return self.fail(GitError::new(
                ErrorKind::ResourceLimit,
                Phase::Span,
                "parent diff exceeds max_changes_per_parent",
            ));
        }
        match PathChange::new(path, before, after) {
            Ok(change) => self.changes.push(change),
            Err(message) => {
                return self.fail(GitError::new(ErrorKind::Backend, Phase::Span, message));
            }
        }
        ControlFlow::Continue(())
    }
}

impl gix::diff::tree::Visit for BoundedDiffVisitor<'_> {
    fn pop_front_tracked_path_and_set_current(&mut self) {
        self.path = self
            .path_queue
            .pop_front()
            .expect("gix schedules every traversed tree path exactly once");
    }

    fn push_back_tracked_path_component(&mut self, component: &BStr) {
        self.push_component(component);
        self.path_queue.push_back(self.path.clone());
    }

    fn push_path_component(&mut self, component: &BStr) {
        self.push_component(component);
    }

    fn pop_path_component(&mut self) {
        self.pop_component();
    }

    fn visit(&mut self, change: gix::diff::tree::visit::Change) -> ControlFlow<()> {
        use gix::diff::tree::visit::Change;
        if self.error.is_some() {
            return ControlFlow::Break(());
        }
        self.visited_entries = match self.visited_entries.checked_add(1) {
            Some(count) => count,
            None => {
                return self.fail(GitError::new(
                    ErrorKind::ResourceLimit,
                    Phase::Span,
                    "tree-diff traversal count overflowed",
                ));
            }
        };
        if self.visited_entries > self.traversal_budget {
            return self.fail(GitError::new(
                ErrorKind::ResourceLimit,
                Phase::Span,
                "structural tree traversal exceeds its derived bounded budget",
            ));
        }
        if self.path.len() > self.limits.max_path_bytes() {
            return self.fail(GitError::new(
                ErrorKind::ResourceLimit,
                Phase::Span,
                "tree-diff path exceeds max_path_bytes",
            ));
        }
        match change {
            Change::Addition {
                entry_mode, oid, ..
            } => self.record(None, Some((entry_mode, oid))),
            Change::Deletion {
                entry_mode, oid, ..
            } => self.record(Some((entry_mode, oid)), None),
            Change::Modification {
                previous_entry_mode,
                previous_oid,
                entry_mode,
                oid,
            } => self.record(
                Some((previous_entry_mode, previous_oid)),
                Some((entry_mode, oid)),
            ),
        }
    }
}

fn entry_state(
    repository: &gix::Repository,
    limits: &GitLimits,
    (mode, object): (gix::objs::tree::EntryMode, gix::ObjectId),
) -> Result<Option<TreeEntryState>, GitError> {
    let mode = match mode.kind() {
        gix::objs::tree::EntryKind::Tree => return Ok(None),
        gix::objs::tree::EntryKind::Blob => TreeEntryMode::Regular,
        gix::objs::tree::EntryKind::BlobExecutable => TreeEntryMode::Executable,
        gix::objs::tree::EntryKind::Link => {
            validate_symlink_target(repository, object, limits)?;
            TreeEntryMode::Symlink
        }
        gix::objs::tree::EntryKind::Commit => TreeEntryMode::Gitlink,
    };
    let object = ObjectId::from_gix(object).map_err(invalid_span_object)?;
    Ok(Some(TreeEntryState::new(mode, object)))
}

fn validate_symlink_target(
    repository: &gix::Repository,
    object: gix::ObjectId,
    limits: &GitLimits,
) -> Result<(), GitError> {
    let header = repository.find_header(object).map_err(|error| {
        backend::backend(Phase::Span, "cannot read symlink-target blob header", error)
    })?;
    if header.size() > u64::try_from(limits.max_path_bytes()).unwrap_or(u64::MAX) {
        return Err(GitError::new(
            ErrorKind::ResourceLimit,
            Phase::Span,
            "symlink target exceeds max_path_bytes",
        ));
    }
    let blob = repository
        .find_blob(object)
        .map_err(|error| backend::backend(Phase::Span, "cannot read symlink-target blob", error))?;
    if blob.data.len() > limits.max_path_bytes() {
        return Err(GitError::new(
            ErrorKind::ResourceLimit,
            Phase::Span,
            "symlink target exceeds max_path_bytes",
        ));
    }
    std::str::from_utf8(&blob.data).map_err(|_| {
        GitError::new(
            ErrorKind::Unsupported,
            Phase::Span,
            "committed symlink target is not UTF-8",
        )
    })?;
    Ok(())
}

fn invalid_span_object(message: String) -> GitError {
    GitError::new(ErrorKind::InvalidInput, Phase::Span, message)
}

fn evidence_model(message: String) -> GitError {
    GitError::new(ErrorKind::Backend, Phase::Span, message)
}

#[cfg(test)]
mod tests {
    use std::{fs, path::Path, process::Command};

    use super::*;

    fn fixture_git<const N: usize>(root: &Path, arguments: [&str; N]) {
        let output = Command::new("git")
            .args(arguments)
            .current_dir(root)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env(
                "GIT_CONFIG_GLOBAL",
                if cfg!(windows) { "NUL" } else { "/dev/null" },
            )
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("LC_ALL", "C")
            .output()
            .expect("run Git fixture command");
        assert!(
            output.status.success(),
            "Git fixture failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn selector_normalization_is_deterministic() {
        let scope = ChangeScope::paths([
            PathSelector::exact(RepoPath::parse("src/lib.rs").expect("path")),
            PathSelector::subtree(RepoPath::parse("src").expect("path")),
            PathSelector::exact(RepoPath::parse("src/lib.rs").expect("path")),
        ])
        .expect("scope");
        assert_eq!(scope.selectors().len(), 1);
        assert_eq!(scope.selectors()[0].path().as_str(), "src");
    }

    #[test]
    fn noncanonical_scope_deserialization_is_rejected() {
        let value = serde_json::json!({
            "kind": "paths",
            "selectors": [
                {"kind": "exact", "path": "src/lib.rs"},
                {"kind": "subtree", "path": "src"}
            ]
        });
        assert!(serde_json::from_value::<ChangeScope>(value).is_err());
    }

    #[test]
    fn standalone_path_changes_and_parent_diffs_reject_mixed_formats() {
        let sha1 = "11".repeat(20);
        let sha256 = "22".repeat(32);
        let path_change = serde_json::json!({
            "kind": "modified",
            "path": "mixed.txt",
            "before": {"mode": "regular", "object": sha1},
            "after": {"mode": "regular", "object": sha256}
        });
        assert!(serde_json::from_value::<PathChange>(path_change).is_err());

        let parent_diff = serde_json::json!({
            "parent": "33".repeat(20),
            "changes": [{
                "kind": "added",
                "path": "mixed.txt",
                "before": null,
                "after": {"mode": "regular", "object": "44".repeat(32)}
            }]
        });
        assert!(serde_json::from_value::<ParentDiff>(parent_diff).is_err());
    }

    #[test]
    fn commit_evidence_rejects_duplicate_parent_ids() {
        let parent = "11".repeat(20);
        let value = serde_json::json!({
            "object": "22".repeat(20),
            "tree": "33".repeat(20),
            "parents": [parent, parent],
            "subject": "duplicate",
            "parent_diffs": [
                {"parent": parent, "changes": []},
                {"parent": parent, "changes": []}
            ]
        });
        assert!(serde_json::from_value::<CommitEvidence>(value).is_err());
    }

    #[test]
    fn mutation_between_complete_observations_is_unstable() {
        let root =
            std::env::temp_dir().join(format!("pisct-git-span-probe-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir(&root).expect("create fixture root");
        fixture_git(&root, ["init", "--initial-branch=main"]);
        fixture_git(&root, ["config", "user.name", "PISCT Test"]);
        fixture_git(&root, ["config", "user.email", "pisct@example.invalid"]);
        fs::write(root.join("tracked"), "base\n").expect("write base");
        fixture_git(&root, ["add", "--all"]);
        fixture_git(&root, ["commit", "--message", "base"]);
        let root = fs::canonicalize(root).expect("canonical root");
        let limits = GitLimits::default();
        let observation = backend::inspect_worktree(&root, &limits).expect("basis observation");
        let basis = SpanBasis::capture(&observation, ChangeScope::entire_repository())
            .expect("basis capture");
        fs::write(root.join("tracked"), "committed\n").expect("write committed change");
        fixture_git(&root, ["add", "--all"]);
        fixture_git(&root, ["commit", "--message", "change"]);

        let error = derive_span_blocking_with_probe(&basis, &limits, || {
            fs::write(root.join("tracked"), "raced\n").expect("inject observation race");
        })
        .expect_err("raced derivation");
        assert_eq!(error.kind(), ErrorKind::Unstable);
        fs::remove_dir_all(root).expect("remove fixture");
    }
}
