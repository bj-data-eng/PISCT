use std::path::{Path, PathBuf};

use crate::{
    BlobEvidence, BlobMode, BlobRequirement, ErrorKind, GitError, GitRuntime, ObjectId, Phase,
    RepoPath, RepositoryIdentity, RepositoryObservation, backend,
};

impl GitRuntime {
    /// Observe one exact canonical worktree root.
    pub async fn inspect_worktree(
        &self,
        path: impl AsRef<Path>,
    ) -> Result<RepositoryObservation, GitError> {
        let path = path.as_ref().to_path_buf();
        self.run_blocking(Phase::Open, move |limits| {
            backend::inspect_worktree(&path, limits)
        })
        .await
    }

    /// Return whether an exact full object ID names a commit in this repository.
    pub async fn contains_commit(
        &self,
        identity: &RepositoryIdentity,
        object_id: &ObjectId,
    ) -> Result<bool, GitError> {
        require_format(identity, object_id)?;
        let identity = identity.clone();
        let object_id = object_id.clone();
        self.run_blocking(Phase::Object, move |limits| {
            let opened = backend::open_identity(&identity, limits)?;
            let id = object_id.to_gix().map_err(invalid_object)?;
            let header = opened.repository.try_find_header(id).map_err(|error| {
                backend::backend(Phase::Object, "cannot look up object header", error)
            })?;
            Ok(header.is_some_and(|header| header.kind() == gix::objs::Kind::Commit))
        })
        .await
    }

    /// Read a bounded blob at an exact commit and canonical repository path.
    pub async fn read_blob_at(
        &self,
        identity: &RepositoryIdentity,
        commit: &ObjectId,
        path: &RepoPath,
        requirement: BlobRequirement,
    ) -> Result<BlobEvidence, GitError> {
        require_format(identity, commit)?;
        let identity = identity.clone();
        let commit = commit.clone();
        let path = path.clone();
        self.run_blocking(Phase::Object, move |limits| {
            if path.as_str().len() > limits.max_path_bytes() {
                return Err(GitError::new(
                    ErrorKind::ResourceLimit,
                    Phase::Object,
                    "blob path exceeds max_path_bytes",
                ));
            }
            read_blob(&identity, &commit, path, requirement, limits)
        })
        .await
    }
}

fn read_blob(
    identity: &RepositoryIdentity,
    commit: &ObjectId,
    path: RepoPath,
    requirement: BlobRequirement,
    limits: &crate::GitLimits,
) -> Result<BlobEvidence, GitError> {
    let opened = backend::open_identity(identity, limits)?;
    let commit_id = commit.to_gix().map_err(invalid_object)?;
    let commit = opened
        .repository
        .try_find_object(commit_id)
        .map_err(|error| backend::backend(Phase::Object, "cannot look up commit", error))?
        .ok_or_else(|| {
            GitError::new(
                ErrorKind::NotFound,
                Phase::Object,
                "commit object does not exist",
            )
        })?
        .try_into_commit()
        .map_err(|error| backend::backend(Phase::Object, "object is not a commit", error))?;
    let tree = commit
        .tree()
        .map_err(|error| backend::backend(Phase::Object, "cannot read commit tree", error))?;
    let entry = tree
        .lookup_entry_by_path(PathBuf::from(path.as_str()))
        .map_err(|error| backend::backend(Phase::Object, "cannot look up tree path", error))?
        .ok_or_else(|| {
            GitError::new(
                ErrorKind::NotFound,
                Phase::Object,
                "commit tree does not contain the requested path",
            )
        })?;
    let mode = match entry.mode().kind() {
        gix::objs::tree::EntryKind::Blob => BlobMode::Regular,
        gix::objs::tree::EntryKind::BlobExecutable => BlobMode::Executable,
        gix::objs::tree::EntryKind::Link => BlobMode::Symlink,
        gix::objs::tree::EntryKind::Commit => {
            return Err(GitError::new(
                ErrorKind::Unsupported,
                Phase::Object,
                "requested path is a gitlink, not a blob",
            ));
        }
        gix::objs::tree::EntryKind::Tree => {
            return Err(GitError::new(
                ErrorKind::Unsupported,
                Phase::Object,
                "requested path is a tree, not a blob",
            ));
        }
    };
    if !requirement.accepts(mode) {
        return Err(GitError::new(
            ErrorKind::Unsupported,
            Phase::Object,
            "blob mode does not satisfy the requested requirement",
        ));
    }
    let id = entry.object_id();
    let header = opened
        .repository
        .find_header(id)
        .map_err(|error| backend::backend(Phase::Object, "cannot read blob header", error))?;
    if header.size() > u64::try_from(limits.max_blob_bytes()).unwrap_or(u64::MAX) {
        return Err(GitError::new(
            ErrorKind::ResourceLimit,
            Phase::Object,
            "blob exceeds max_blob_bytes",
        ));
    }
    let blob_id = ObjectId::from_gix(id).map_err(invalid_object)?;
    let mut blob = entry
        .object()
        .map_err(|error| backend::backend(Phase::Object, "cannot read blob", error))?
        .try_into_blob()
        .map_err(|error| {
            backend::backend(Phase::Object, "tree entry does not identify a blob", error)
        })?;
    let content = blob.take_data();
    if content.len() > limits.max_blob_bytes() {
        return Err(GitError::new(
            ErrorKind::ResourceLimit,
            Phase::Object,
            "blob exceeds max_blob_bytes",
        ));
    }
    if mode == BlobMode::Symlink {
        if content.len() > limits.max_path_bytes() {
            return Err(GitError::new(
                ErrorKind::ResourceLimit,
                Phase::Object,
                "committed symlink target exceeds max_path_bytes",
            ));
        }
        std::str::from_utf8(&content).map_err(|_| {
            GitError::new(
                ErrorKind::Unsupported,
                Phase::Object,
                "committed symlink target is not UTF-8",
            )
        })?;
    }
    BlobEvidence::new(path, blob_id, mode, content)
        .map_err(|message| GitError::new(ErrorKind::Unstable, Phase::Object, message))
}

fn require_format(identity: &RepositoryIdentity, object_id: &ObjectId) -> Result<(), GitError> {
    if identity.object_format() != object_id.format() {
        return Err(GitError::new(
            ErrorKind::InvalidInput,
            Phase::Object,
            "object ID format does not match repository identity",
        ));
    }
    Ok(())
}

fn invalid_object(message: String) -> GitError {
    GitError::new(ErrorKind::InvalidInput, Phase::Object, message)
}
