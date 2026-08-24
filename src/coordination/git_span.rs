use std::{
    collections::BTreeSet,
    fmt,
    path::{Path, PathBuf},
};

use gix::bstr::ByteSlice;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{
    domain::{
        CanonicalRepositoryRoot, ContentDigest, GitObjectFormat, GitObjectId, GitReference,
        ModelError, RepositoryRelativePath,
    },
    git_adapter::{GitAdapterError, RepositoryObservation, inspect_worktree_blocking},
    git_status::StatusSnapshot,
};

#[cfg(test)]
use super::git_adapter::inspect_worktree;

#[derive(Debug)]
pub(super) enum SpanError {
    Adapter(GitAdapterError),
    Join(tokio::task::JoinError),
    Open(String),
    IdentityChanged(&'static str),
    NonDescendant,
    DirtyAuthorizedPath(RepositoryRelativePath),
    PreexistingStatusChanged(RepositoryRelativePath),
    OutOfScope(RepositoryRelativePath),
    EmptySpan,
    Model(ModelError),
}

impl fmt::Display for SpanError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Adapter(error) => error.fmt(formatter),
            Self::Join(error) => write!(formatter, "blocking Git span derivation failed: {error}"),
            Self::Open(error) => write!(formatter, "cannot derive Git span: {error}"),
            Self::IdentityChanged(field) => write!(formatter, "assignment Git {field} changed"),
            Self::NonDescendant => {
                formatter.write_str("submission HEAD is not descended from assignment base")
            }
            Self::DirtyAuthorizedPath(path) => {
                write!(
                    formatter,
                    "assignment-owned path '{}' is uncommitted",
                    path.as_str()
                )
            }
            Self::PreexistingStatusChanged(path) => write!(
                formatter,
                "pre-existing unrelated path '{}' changed during the assignment",
                path.as_str()
            ),
            Self::OutOfScope(path) => {
                write!(
                    formatter,
                    "derived commit changes unauthorized path '{}'",
                    path.as_str()
                )
            }
            Self::EmptySpan => formatter.write_str("submission contains no derived commits"),
            Self::Model(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for SpanError {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct AuthorizedWriteSet {
    paths: BTreeSet<RepositoryRelativePath>,
}

impl AuthorizedWriteSet {
    pub(super) fn new(
        paths: impl IntoIterator<Item = RepositoryRelativePath>,
    ) -> Result<Self, ModelError> {
        let paths = paths.into_iter().collect::<BTreeSet<_>>();
        if paths.is_empty() {
            return Err(ModelError::EmptyCollection {
                field: "authorized Git write paths",
            });
        }
        Ok(Self { paths })
    }

    pub(super) fn owns(&self, path: &RepositoryRelativePath) -> bool {
        self.paths.iter().any(|owned| {
            path == owned
                || path
                    .as_str()
                    .strip_prefix(owned.as_str())
                    .is_some_and(|suffix| suffix.starts_with('/'))
        })
    }

    pub(super) fn paths(&self) -> impl Iterator<Item = &RepositoryRelativePath> {
        self.paths.iter()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct AssignmentGitBasis {
    repository_directory: CanonicalRepositoryRoot,
    worktree_root: CanonicalRepositoryRoot,
    git_directory: CanonicalRepositoryRoot,
    object_format: GitObjectFormat,
    head_reference: GitReference,
    base_commit: GitObjectId,
    base_tree: GitObjectId,
    preexisting_status: StatusSnapshot,
    check_policy_digest: ContentDigest,
    authorized_write_set: AuthorizedWriteSet,
}

impl AssignmentGitBasis {
    pub(super) fn capture(
        observation: &RepositoryObservation,
        check_policy_digest: ContentDigest,
        authorized_write_set: AuthorizedWriteSet,
    ) -> Result<Self, SpanError> {
        for entry in observation.status().entries() {
            if authorized_write_set.owns(entry.path()) {
                return Err(SpanError::DirtyAuthorizedPath(entry.path().clone()));
            }
        }
        Ok(Self {
            repository_directory: observation.repository_directory().clone(),
            worktree_root: observation.worktree_root().clone(),
            git_directory: observation.git_directory().clone(),
            object_format: observation.object_format_value(),
            head_reference: GitReference::normalize(observation.head_reference().to_owned())
                .map_err(SpanError::Model)?,
            base_commit: observation.head_commit().clone(),
            base_tree: observation.head_tree().clone(),
            preexisting_status: observation.status().clone(),
            check_policy_digest,
            authorized_write_set,
        })
    }

    pub(super) const fn worktree_root(&self) -> &CanonicalRepositoryRoot {
        &self.worktree_root
    }

    pub(super) const fn repository_directory(&self) -> &CanonicalRepositoryRoot {
        &self.repository_directory
    }

    pub(super) const fn git_directory(&self) -> &CanonicalRepositoryRoot {
        &self.git_directory
    }

    pub(super) const fn object_format(&self) -> GitObjectFormat {
        self.object_format
    }

    pub(super) const fn head_reference(&self) -> &GitReference {
        &self.head_reference
    }

    pub(super) const fn base_commit(&self) -> &GitObjectId {
        &self.base_commit
    }

    pub(super) const fn base_tree(&self) -> &GitObjectId {
        &self.base_tree
    }

    pub(super) const fn preexisting_status(&self) -> &StatusSnapshot {
        &self.preexisting_status
    }

    pub(super) const fn check_policy_digest(&self) -> &ContentDigest {
        &self.check_policy_digest
    }

    pub(super) const fn authorized_write_set(&self) -> &AuthorizedWriteSet {
        &self.authorized_write_set
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DerivedCommit {
    object_id: GitObjectId,
    tree_id: GitObjectId,
    parents: Vec<GitObjectId>,
    subject: String,
    changes: Vec<DerivedPathChange>,
}

impl DerivedCommit {
    pub(super) fn from_parts(
        object_id: GitObjectId,
        tree_id: GitObjectId,
        parents: Vec<GitObjectId>,
        subject: String,
        changes: Vec<DerivedPathChange>,
    ) -> Self {
        Self {
            object_id,
            tree_id,
            parents,
            subject,
            changes,
        }
    }

    pub(super) const fn object_id(&self) -> &GitObjectId {
        &self.object_id
    }

    pub(super) fn subject(&self) -> &str {
        &self.subject
    }

    pub(super) fn changes(&self) -> &[DerivedPathChange] {
        &self.changes
    }

    pub(super) fn parents(&self) -> &[GitObjectId] {
        &self.parents
    }

    pub(super) const fn tree_id(&self) -> &GitObjectId {
        &self.tree_id
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub(super) enum GitPathChangeKind {
    #[serde(rename = "A")]
    #[schemars(rename = "A")]
    Added,
    #[serde(rename = "M")]
    #[schemars(rename = "M")]
    Modified,
    #[serde(rename = "D")]
    #[schemars(rename = "D")]
    Deleted,
    #[serde(rename = "T")]
    #[schemars(rename = "T")]
    TypeChanged,
}

impl GitPathChangeKind {
    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::Added => "A",
            Self::Modified => "M",
            Self::Deleted => "D",
            Self::TypeChanged => "T",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DerivedPathChange {
    kind: GitPathChangeKind,
    path: RepositoryRelativePath,
}

impl DerivedPathChange {
    pub(super) const fn new(kind: GitPathChangeKind, path: RepositoryRelativePath) -> Self {
        Self { kind, path }
    }

    pub(super) const fn kind(&self) -> GitPathChangeKind {
        self.kind
    }

    pub(super) const fn path(&self) -> &RepositoryRelativePath {
        &self.path
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct DerivedGitSpan {
    head: GitObjectId,
    commits: Vec<DerivedCommit>,
}

impl DerivedGitSpan {
    pub(super) const fn from_parts(head: GitObjectId, commits: Vec<DerivedCommit>) -> Self {
        Self { head, commits }
    }

    pub(super) const fn head(&self) -> &GitObjectId {
        &self.head
    }

    pub(super) fn commits(&self) -> &[DerivedCommit] {
        &self.commits
    }
}

#[cfg(test)]
pub(super) async fn capture_basis(
    path: impl AsRef<Path>,
    check_policy_digest: ContentDigest,
    authorized_write_set: AuthorizedWriteSet,
) -> Result<AssignmentGitBasis, SpanError> {
    let observation = inspect_worktree(path).await.map_err(SpanError::Adapter)?;
    AssignmentGitBasis::capture(&observation, check_policy_digest, authorized_write_set)
}

#[cfg(test)]
pub(super) async fn derive_submission_span(
    basis: AssignmentGitBasis,
) -> Result<DerivedGitSpan, SpanError> {
    Ok(derive_stable_submission_span(basis).await?.span)
}

pub(super) struct StableDerivedSpan {
    pub(super) span: DerivedGitSpan,
    pub(super) final_observation: RepositoryObservation,
}

pub(super) async fn derive_stable_submission_span(
    basis: AssignmentGitBasis,
) -> Result<StableDerivedSpan, SpanError> {
    derive_stable_submission_span_with_status_policy(basis, false, None).await
}

pub(super) async fn derive_generated_submission_span(
    basis: AssignmentGitBasis,
) -> Result<StableDerivedSpan, SpanError> {
    derive_stable_submission_span_with_status_policy(basis, true, None).await
}

pub(super) async fn derive_generated_recovery_span(
    basis: AssignmentGitBasis,
    preserved_backup: RepositoryRelativePath,
) -> Result<StableDerivedSpan, SpanError> {
    derive_stable_submission_span_with_status_policy(basis, true, Some(preserved_backup)).await
}

pub(super) async fn validate_immutable_span(
    worktree_root: PathBuf,
    prior_commit: GitObjectId,
    prior_tree: GitObjectId,
    head: GitObjectId,
    recorded_commits: Vec<DerivedCommit>,
) -> Result<Vec<DerivedCommit>, SpanError> {
    tokio::task::spawn_blocking(move || {
        validate_immutable_span_blocking(
            &worktree_root,
            &prior_commit,
            &prior_tree,
            &head,
            &recorded_commits,
        )
    })
    .await
    .map_err(SpanError::Join)?
}

async fn derive_stable_submission_span_with_status_policy(
    basis: AssignmentGitBasis,
    allow_owned_index_entries: bool,
    preserved_backup: Option<RepositoryRelativePath>,
) -> Result<StableDerivedSpan, SpanError> {
    let path = PathBuf::from(basis.worktree_root().as_str());
    tokio::task::spawn_blocking(move || {
        derive_stable_submission_span_blocking(
            &path,
            &basis,
            allow_owned_index_entries,
            preserved_backup.as_ref(),
            || {},
        )
    })
    .await
    .map_err(SpanError::Join)?
}

fn derive_stable_submission_span_blocking(
    path: &Path,
    basis: &AssignmentGitBasis,
    allow_owned_index_entries: bool,
    preserved_backup: Option<&RepositoryRelativePath>,
    between_observations: impl FnOnce(),
) -> Result<StableDerivedSpan, SpanError> {
    let initial = inspect_worktree_blocking(path).map_err(SpanError::Adapter)?;
    validate_observation(basis, &initial)?;
    if allow_owned_index_entries {
        validate_unrelated_status(basis, initial.status(), preserved_backup)?;
    } else {
        validate_status(basis, initial.status())?;
    }
    let span = derive_span_blocking(path, basis, &initial)?;
    between_observations();
    let final_observation = inspect_worktree_blocking(path).map_err(SpanError::Adapter)?;
    if final_observation != initial {
        return Err(SpanError::IdentityChanged(
            "ref, HEAD, tree, status, or worktree observation during submission",
        ));
    }
    Ok(StableDerivedSpan {
        span,
        final_observation,
    })
}

#[cfg(test)]
pub(super) fn derive_stable_submission_span_with_probe(
    basis: &AssignmentGitBasis,
    between_observations: impl FnOnce(),
) -> Result<StableDerivedSpan, SpanError> {
    derive_stable_submission_span_blocking(
        Path::new(basis.worktree_root().as_str()),
        basis,
        false,
        None,
        between_observations,
    )
}

pub(super) fn validate_observation(
    basis: &AssignmentGitBasis,
    current: &RepositoryObservation,
) -> Result<(), SpanError> {
    if current.repository_directory() != basis.repository_directory() {
        return Err(SpanError::IdentityChanged("repository"));
    }
    if current.worktree_root() != basis.worktree_root() {
        return Err(SpanError::IdentityChanged("worktree"));
    }
    if current.git_directory() != basis.git_directory() {
        return Err(SpanError::IdentityChanged("directory"));
    }
    if current.object_format_value() != basis.object_format() {
        return Err(SpanError::IdentityChanged("object format"));
    }
    if current.head_reference() != basis.head_reference().as_str() {
        return Err(SpanError::IdentityChanged("HEAD reference"));
    }
    Ok(())
}

pub(super) fn validate_status(
    basis: &AssignmentGitBasis,
    current: &StatusSnapshot,
) -> Result<(), SpanError> {
    for entry in current.entries() {
        if basis.authorized_write_set().owns(entry.path()) {
            return Err(SpanError::DirtyAuthorizedPath(entry.path().clone()));
        }
    }
    let expected = basis.preexisting_status().entry_map();
    let observed = current.entry_map();
    for path in expected.keys().chain(observed.keys()) {
        if expected.get(path) != observed.get(path) {
            return Err(SpanError::PreexistingStatusChanged((*path).clone()));
        }
    }
    Ok(())
}

fn validate_unrelated_status(
    basis: &AssignmentGitBasis,
    current: &StatusSnapshot,
    preserved_backup: Option<&RepositoryRelativePath>,
) -> Result<(), SpanError> {
    let expected = basis.preexisting_status().entry_map();
    let observed = current.entry_map();
    for path in expected.keys().chain(observed.keys()) {
        let is_preserved_backup = preserved_backup.is_some_and(|backup| {
            *path == backup
                || path
                    .as_str()
                    .strip_prefix(backup.as_str())
                    .is_some_and(|suffix| suffix.starts_with('/'))
        });
        if !basis.authorized_write_set().owns(path)
            && !is_preserved_backup
            && expected.get(path) != observed.get(path)
        {
            return Err(SpanError::PreexistingStatusChanged((*path).clone()));
        }
    }
    Ok(())
}

fn derive_span_blocking(
    path: &Path,
    basis: &AssignmentGitBasis,
    observed: &RepositoryObservation,
) -> Result<DerivedGitSpan, SpanError> {
    let repository = gix::open_opts(
        path,
        gix::open::Options::isolated()
            .strict_config(true)
            .bail_if_untrusted(true),
    )
    .map_err(|error| SpanError::Open(error.to_string()))?;
    let base = gix::ObjectId::from_hex(basis.base_commit().as_str().as_bytes())
        .map_err(|error| SpanError::Open(error.to_string()))?;
    let head = gix::ObjectId::from_hex(observed.head_commit().as_str().as_bytes())
        .map_err(|error| SpanError::Open(error.to_string()))?;
    repository
        .find_commit(base)
        .map_err(|error| SpanError::Open(error.to_string()))?;
    let head_commit = repository
        .find_commit(head)
        .map_err(|error| SpanError::Open(error.to_string()))?;
    let merge_base = repository
        .merge_base(base, head)
        .map_err(|_| SpanError::NonDescendant)?;
    if merge_base.to_string() != basis.base_commit().as_str() {
        return Err(SpanError::NonDescendant);
    }

    let mut infos = repository
        .rev_walk([head])
        .with_hidden([base])
        .all()
        .map_err(|error| SpanError::Open(error.to_string()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| SpanError::Open(error.to_string()))?;
    if infos.is_empty() {
        return Err(SpanError::EmptySpan);
    }
    infos.reverse();
    let mut commits = Vec::with_capacity(infos.len());
    for info in infos {
        let commit = info
            .object()
            .map_err(|error| SpanError::Open(error.to_string()))?;
        let derived = derive_commit_evidence(&repository, commit)?;
        let changes = derived
            .changes()
            .iter()
            .map(|change| (change.path().clone(), change.kind()))
            .collect::<std::collections::BTreeMap<_, _>>();
        for changed_path in changes.keys() {
            if !basis.authorized_write_set().owns(changed_path) {
                return Err(SpanError::OutOfScope(changed_path.clone()));
            }
        }
        commits.push(derived);
    }
    if head_commit.id().to_string() != observed.head_commit().as_str() {
        return Err(SpanError::IdentityChanged("HEAD"));
    }
    Ok(DerivedGitSpan {
        head: observed.head_commit().clone(),
        commits,
    })
}

fn validate_immutable_span_blocking(
    worktree_root: &Path,
    prior_commit: &GitObjectId,
    prior_tree: &GitObjectId,
    head: &GitObjectId,
    recorded_commits: &[DerivedCommit],
) -> Result<Vec<DerivedCommit>, SpanError> {
    let repository = gix::open_opts(
        worktree_root,
        gix::open::Options::isolated()
            .strict_config(true)
            .bail_if_untrusted(true),
    )
    .map_err(|error| SpanError::Open(error.to_string()))?;
    let prior_id = gix::ObjectId::from_hex(prior_commit.as_str().as_bytes())
        .map_err(|error| SpanError::Open(error.to_string()))?;
    let prior = repository
        .find_commit(prior_id)
        .map_err(|error| SpanError::Open(error.to_string()))?;
    let actual_prior_tree = prior
        .tree_id()
        .map_err(|error| SpanError::Open(error.to_string()))?;
    if actual_prior_tree.to_string() != prior_tree.as_str() {
        return Err(SpanError::IdentityChanged("recorded predecessor tree"));
    }
    if recorded_commits.is_empty() {
        return Err(SpanError::EmptySpan);
    }

    let mut expected_parent = prior_commit.clone();
    let mut actual_commits = Vec::with_capacity(recorded_commits.len());
    for recorded in recorded_commits {
        let object_id = gix::ObjectId::from_hex(recorded.object_id().as_str().as_bytes())
            .map_err(|error| SpanError::Open(error.to_string()))?;
        let commit = repository
            .find_commit(object_id)
            .map_err(|error| SpanError::Open(error.to_string()))?;
        let actual = derive_commit_evidence(&repository, commit)?;
        if &actual != recorded {
            return Err(SpanError::IdentityChanged(
                "recorded commit object, tree, parents, subject, or changed paths",
            ));
        }
        if actual.parents().first() != Some(&expected_parent) {
            return Err(SpanError::NonDescendant);
        }
        expected_parent = actual.object_id().clone();
        actual_commits.push(actual);
    }
    if &expected_parent != head {
        return Err(SpanError::IdentityChanged("recorded span head"));
    }
    Ok(actual_commits)
}

fn derive_commit_evidence(
    repository: &gix::Repository,
    commit: gix::Commit<'_>,
) -> Result<DerivedCommit, SpanError> {
    let tree = commit
        .tree()
        .map_err(|error| SpanError::Open(error.to_string()))?;
    let parents = commit
        .parent_ids()
        .map(|id| GitObjectId::parse(id.to_string()).map_err(SpanError::Model))
        .collect::<Result<Vec<_>, _>>()?;
    let subject = commit
        .message()
        .map_err(|error| SpanError::Open(error.to_string()))?
        .summary()
        .to_str()
        .map_err(|error| SpanError::Open(error.to_string()))?
        .to_owned();
    let mut changes = std::collections::BTreeMap::new();
    if parents.is_empty() {
        collect_changes(&repository.empty_tree(), &tree, &mut changes)?;
    } else {
        for parent in commit.parent_ids() {
            let parent_object = parent
                .object()
                .map_err(|error| SpanError::Open(error.to_string()))?;
            let parent_commit = parent_object
                .try_into_commit()
                .map_err(|error| SpanError::Open(error.to_string()))?;
            let parent_tree = parent_commit
                .tree()
                .map_err(|error| SpanError::Open(error.to_string()))?;
            collect_changes(&parent_tree, &tree, &mut changes)?;
        }
    }
    Ok(DerivedCommit {
        object_id: GitObjectId::parse(commit.id().to_string()).map_err(SpanError::Model)?,
        tree_id: GitObjectId::parse(tree.id().to_string()).map_err(SpanError::Model)?,
        parents,
        subject,
        changes: changes
            .into_iter()
            .map(|(path, kind)| DerivedPathChange::new(kind, path))
            .collect(),
    })
}

fn collect_changes(
    old_tree: &gix::Tree<'_>,
    new_tree: &gix::Tree<'_>,
    output: &mut std::collections::BTreeMap<RepositoryRelativePath, GitPathChangeKind>,
) -> Result<(), SpanError> {
    let mut changes = old_tree
        .changes()
        .map_err(|error| SpanError::Open(error.to_string()))?;
    changes.options(|options| {
        options.track_path().track_rewrites(None);
    });
    changes
        .for_each_to_obtain_tree(new_tree, |change| {
            match change {
                gix::object::tree::diff::Change::Addition {
                    location,
                    entry_mode,
                    ..
                } => {
                    if !entry_mode.is_tree() {
                        insert_change(location, GitPathChangeKind::Added, output)?;
                    }
                }
                gix::object::tree::diff::Change::Deletion {
                    location,
                    entry_mode,
                    ..
                } => {
                    if !entry_mode.is_tree() {
                        insert_change(location, GitPathChangeKind::Deleted, output)?;
                    }
                }
                gix::object::tree::diff::Change::Modification {
                    location,
                    previous_entry_mode,
                    entry_mode,
                    ..
                } => {
                    if !previous_entry_mode.is_tree() || !entry_mode.is_tree() {
                        let kind = if previous_entry_mode.kind() == entry_mode.kind() {
                            GitPathChangeKind::Modified
                        } else {
                            GitPathChangeKind::TypeChanged
                        };
                        insert_change(location, kind, output)?;
                    }
                }
                gix::object::tree::diff::Change::Rewrite {
                    source_location,
                    location,
                    ..
                } => {
                    insert_change(source_location, GitPathChangeKind::Deleted, output)?;
                    insert_change(location, GitPathChangeKind::Added, output)?;
                }
            }
            Ok::<_, SpanError>(std::ops::ControlFlow::Continue(()))
        })
        .map_err(|error| SpanError::Open(error.to_string()))?;
    Ok(())
}

fn insert_change(
    path: &gix::bstr::BStr,
    kind: GitPathChangeKind,
    output: &mut std::collections::BTreeMap<RepositoryRelativePath, GitPathChangeKind>,
) -> Result<(), SpanError> {
    let path = path
        .to_str()
        .map_err(|error| SpanError::Open(error.to_string()))?;
    let path = RepositoryRelativePath::normalize(path.to_owned()).map_err(SpanError::Model)?;
    output
        .entry(path)
        .and_modify(|existing| {
            if *existing != kind {
                *existing = GitPathChangeKind::TypeChanged;
            }
        })
        .or_insert(kind);
    Ok(())
}
