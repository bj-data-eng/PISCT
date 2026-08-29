use std::{
    fmt,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use super::{
    domain::{
        CanonicalRepositoryRoot, GitObjectFormat, GitObjectId, GitReference, ModelError,
        RepositoryRelativePath,
    },
    git_status::{StatusError, StatusSnapshot},
};

#[derive(Debug)]
pub(super) enum GitAdapterError {
    Join(tokio::task::JoinError),
    Canonicalize {
        path: PathBuf,
        source: std::io::Error,
    },
    NonUtf8Path(PathBuf),
    Open(String),
    BareRepository,
    DetachedHead,
    MissingHead,
    MissingExecutable(RepositoryRelativePath),
    InvalidExecutable {
        path: RepositoryRelativePath,
        kind: String,
    },
    Model(ModelError),
    Status(StatusError),
}

#[derive(Debug)]
pub(super) enum IssueFileReferenceError {
    Join(tokio::task::JoinError),
    GitAdministrativePath,
    Missing,
    OutsideAuthorizedWorktree,
    NestedRepository,
    WrongKind,
    Inspection(std::io::Error),
}

impl IssueFileReferenceError {
    pub(super) const fn rejection_reason(&self) -> Option<&'static str> {
        match self {
            Self::GitAdministrativePath => Some("path identifies Git administrative metadata"),
            Self::Missing => Some("path is missing from the authorized worktree"),
            Self::OutsideAuthorizedWorktree => {
                Some("path resolves outside the authorized worktree")
            }
            Self::NestedRepository => Some("path belongs to a nested or different Git repository"),
            Self::WrongKind => Some("path is not a file in the authorized worktree"),
            Self::Join(_) | Self::Inspection(_) => None,
        }
    }
}

impl fmt::Display for IssueFileReferenceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Join(error) => write!(formatter, "file inspection task failed: {error}"),
            Self::GitAdministrativePath => {
                formatter.write_str("path identifies Git administrative metadata")
            }
            Self::Missing => formatter.write_str("path is missing from the authorized worktree"),
            Self::OutsideAuthorizedWorktree => {
                formatter.write_str("path resolves outside the authorized worktree")
            }
            Self::NestedRepository => {
                formatter.write_str("path belongs to a nested or different Git repository")
            }
            Self::WrongKind => formatter.write_str("path is not a file in the authorized worktree"),
            Self::Inspection(error) => {
                write!(formatter, "authorized file inspection failed: {error}")
            }
        }
    }
}

impl std::error::Error for IssueFileReferenceError {}

impl fmt::Display for GitAdapterError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Join(error) => write!(formatter, "blocking Git inspection failed: {error}"),
            Self::Canonicalize { path, source } => {
                write!(
                    formatter,
                    "cannot canonicalize '{}': {source}",
                    path.display()
                )
            }
            Self::NonUtf8Path(path) => {
                write!(formatter, "Git path '{}' is not UTF-8", path.display())
            }
            Self::Open(error) => write!(formatter, "strict Git repository open failed: {error}"),
            Self::BareRepository => formatter.write_str("a Git worktree is required"),
            Self::DetachedHead => formatter.write_str("a symbolic Git HEAD reference is required"),
            Self::MissingHead => formatter.write_str("Git HEAD must identify a commit"),
            Self::MissingExecutable(path) => {
                write!(
                    formatter,
                    "accepted Git tree is missing repository executable '{}'",
                    path.as_str()
                )
            }
            Self::InvalidExecutable { path, kind } => {
                write!(
                    formatter,
                    "accepted Git tree entry '{}' is {kind}, not an executable blob",
                    path.as_str()
                )
            }
            Self::Model(error) => error.fmt(formatter),
            Self::Status(error) => error.fmt(formatter),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct AcceptedRepositoryExecutable {
    path: RepositoryRelativePath,
    blob_id: GitObjectId,
    content: Vec<u8>,
}

impl AcceptedRepositoryExecutable {
    pub(super) const fn path(&self) -> &RepositoryRelativePath {
        &self.path
    }

    pub(super) const fn blob_id(&self) -> &GitObjectId {
        &self.blob_id
    }

    pub(super) fn content(&self) -> &[u8] {
        &self.content
    }
}

impl std::error::Error for GitAdapterError {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct RepositoryObservation {
    repository_directory: CanonicalRepositoryRoot,
    worktree_root: CanonicalRepositoryRoot,
    git_directory: CanonicalRepositoryRoot,
    object_format: GitObjectFormat,
    head_reference: GitReference,
    head_commit: GitObjectId,
    head_tree: GitObjectId,
    status: StatusSnapshot,
}

impl RepositoryObservation {
    pub(super) const fn repository_directory(&self) -> &CanonicalRepositoryRoot {
        &self.repository_directory
    }

    pub(super) const fn worktree_root(&self) -> &CanonicalRepositoryRoot {
        &self.worktree_root
    }

    pub(super) const fn git_directory(&self) -> &CanonicalRepositoryRoot {
        &self.git_directory
    }

    pub(super) const fn object_format(&self) -> &'static str {
        match self.object_format {
            GitObjectFormat::Sha1 => "sha1",
            GitObjectFormat::Sha256 => "sha256",
        }
    }

    pub(super) const fn object_format_value(&self) -> GitObjectFormat {
        self.object_format
    }

    pub(super) fn head_reference(&self) -> &str {
        self.head_reference.as_str()
    }

    pub(super) const fn head_commit(&self) -> &GitObjectId {
        &self.head_commit
    }

    pub(super) const fn head_tree(&self) -> &GitObjectId {
        &self.head_tree
    }

    pub(super) const fn status(&self) -> &StatusSnapshot {
        &self.status
    }
}

pub(super) async fn inspect_worktree(
    path: impl AsRef<Path>,
) -> Result<RepositoryObservation, GitAdapterError> {
    let path = path.as_ref().to_path_buf();
    tokio::task::spawn_blocking(move || inspect_worktree_blocking(&path))
        .await
        .map_err(GitAdapterError::Join)?
}

pub(super) async fn validate_issue_file_reference(
    worktree_root: &CanonicalRepositoryRoot,
    path: &RepositoryRelativePath,
) -> Result<(), IssueFileReferenceError> {
    let root = PathBuf::from(worktree_root.as_str());
    if path
        .as_str()
        .split('/')
        .any(|segment| segment.eq_ignore_ascii_case(".git"))
    {
        return Err(IssueFileReferenceError::GitAdministrativePath);
    }
    let relative = PathBuf::from(path.as_str());
    tokio::task::spawn_blocking(move || {
        let candidate = root.join(relative);
        let candidate = match candidate.canonicalize() {
            Ok(candidate) => candidate,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(IssueFileReferenceError::Missing);
            }
            Err(error) => return Err(IssueFileReferenceError::Inspection(error)),
        };
        if !candidate.starts_with(&root) {
            return Err(IssueFileReferenceError::OutsideAuthorizedWorktree);
        }
        let mut ancestor = candidate.parent();
        while let Some(directory) = ancestor {
            if directory == root {
                break;
            }
            match directory.join(".git").symlink_metadata() {
                Ok(_) => return Err(IssueFileReferenceError::NestedRepository),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(IssueFileReferenceError::Inspection(error)),
            }
            ancestor = directory.parent();
        }
        let metadata = candidate
            .metadata()
            .map_err(IssueFileReferenceError::Inspection)?;
        if !metadata.is_file() {
            return Err(IssueFileReferenceError::WrongKind);
        }
        Ok(())
    })
    .await
    .map_err(IssueFileReferenceError::Join)?
}

pub(super) async fn issue_commit_exists(
    worktree_root: &CanonicalRepositoryRoot,
    object_id: &GitObjectId,
) -> Result<bool, GitAdapterError> {
    let root = PathBuf::from(worktree_root.as_str());
    let object_id = object_id.clone();
    tokio::task::spawn_blocking(move || {
        let repository = gix::open_opts(
            root,
            gix::open::Options::isolated()
                .strict_config(true)
                .bail_if_untrusted(true),
        )
        .map_err(|error| GitAdapterError::Open(error.to_string()))?;
        let Ok(object) = repository.rev_parse_single(object_id.as_str()) else {
            return Ok(false);
        };
        let Ok(object) = object.object() else {
            return Ok(false);
        };
        Ok(object.try_into_commit().is_ok())
    })
    .await
    .map_err(GitAdapterError::Join)?
}

pub(super) fn inspect_worktree_blocking(
    path: &Path,
) -> Result<RepositoryObservation, GitAdapterError> {
    let canonical_input = canonicalize(path)?;
    if canonical_input != path {
        return Err(GitAdapterError::Open(
            "registered worktree path is not canonical".to_owned(),
        ));
    }
    let repository = gix::open_opts(
        path,
        gix::open::Options::isolated()
            .strict_config(true)
            .bail_if_untrusted(true),
    )
    .map_err(|error| GitAdapterError::Open(error.to_string()))?;
    if repository.kind().is_bare() {
        return Err(GitAdapterError::BareRepository);
    }
    let worktree = canonicalize(
        repository
            .workdir()
            .ok_or(GitAdapterError::BareRepository)?,
    )?;
    if worktree != canonical_input {
        return Err(GitAdapterError::Open(
            "opened Git worktree does not match the registered path".to_owned(),
        ));
    }
    let git_directory = canonicalize(repository.git_dir())?;
    let repository_directory = canonicalize(repository.common_dir())?;
    let head = repository
        .head()
        .map_err(|error| GitAdapterError::Open(error.to_string()))?;
    let head_reference = head
        .referent_name()
        .ok_or(GitAdapterError::DetachedHead)?
        .to_string();
    let commit = head
        .id()
        .ok_or(GitAdapterError::MissingHead)?
        .object()
        .map_err(|error| GitAdapterError::Open(error.to_string()))?
        .try_into_commit()
        .map_err(|error| GitAdapterError::Open(error.to_string()))?;
    let tree_id = commit
        .tree_id()
        .map_err(|error| GitAdapterError::Open(error.to_string()))?;
    let status =
        StatusSnapshot::from_gix(&repository, &worktree).map_err(GitAdapterError::Status)?;
    Ok(RepositoryObservation {
        repository_directory: canonical_path(&repository_directory)?,
        worktree_root: canonical_path(&worktree)?,
        git_directory: canonical_path(&git_directory)?,
        object_format: match repository.object_hash().to_string().as_str() {
            "sha1" => GitObjectFormat::Sha1,
            "sha256" => GitObjectFormat::Sha256,
            unsupported => {
                return Err(GitAdapterError::Open(format!(
                    "unsupported Git object format '{unsupported}'"
                )));
            }
        },
        head_reference: GitReference::normalize(head_reference).map_err(GitAdapterError::Model)?,
        head_commit: GitObjectId::parse(commit.id().to_string()).map_err(GitAdapterError::Model)?,
        head_tree: GitObjectId::parse(tree_id.to_string()).map_err(GitAdapterError::Model)?,
        status,
    })
}

pub(super) fn accepted_repository_executable(
    worktree_root: &Path,
    commit: &GitObjectId,
    path: &RepositoryRelativePath,
) -> Result<AcceptedRepositoryExecutable, GitAdapterError> {
    let repository = gix::open_opts(
        worktree_root,
        gix::open::Options::isolated()
            .strict_config(true)
            .bail_if_untrusted(true),
    )
    .map_err(|error| GitAdapterError::Open(error.to_string()))?;
    let commit = repository
        .rev_parse_single(commit.as_str())
        .map_err(|error| GitAdapterError::Open(error.to_string()))?
        .object()
        .map_err(|error| GitAdapterError::Open(error.to_string()))?
        .try_into_commit()
        .map_err(|error| GitAdapterError::Open(error.to_string()))?;
    let tree = commit
        .tree()
        .map_err(|error| GitAdapterError::Open(error.to_string()))?;
    let entry = tree
        .lookup_entry_by_path(path.as_str())
        .map_err(|error| GitAdapterError::Open(error.to_string()))?
        .ok_or_else(|| GitAdapterError::MissingExecutable(path.clone()))?;
    if !entry.mode().is_executable() {
        return Err(GitAdapterError::InvalidExecutable {
            path: path.clone(),
            kind: entry.mode().as_str().to_owned(),
        });
    }
    let blob_id =
        GitObjectId::parse(entry.object_id().to_string()).map_err(GitAdapterError::Model)?;
    let mut blob = entry
        .object()
        .map_err(|error| GitAdapterError::Open(error.to_string()))?
        .try_into_blob()
        .map_err(|error| GitAdapterError::InvalidExecutable {
            path: path.clone(),
            kind: error.actual.to_string(),
        })?;
    Ok(AcceptedRepositoryExecutable {
        path: path.clone(),
        blob_id,
        content: blob.take_data(),
    })
}

fn canonicalize(path: &Path) -> Result<PathBuf, GitAdapterError> {
    path.canonicalize()
        .map_err(|source| GitAdapterError::Canonicalize {
            path: path.to_path_buf(),
            source,
        })
}

fn canonical_path(path: &Path) -> Result<CanonicalRepositoryRoot, GitAdapterError> {
    let text = path
        .to_str()
        .ok_or_else(|| GitAdapterError::NonUtf8Path(path.to_path_buf()))?;
    CanonicalRepositoryRoot::normalize(text.to_owned()).map_err(GitAdapterError::Model)
}
