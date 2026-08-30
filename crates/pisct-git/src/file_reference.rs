use std::{
    collections::{BTreeSet, VecDeque},
    ffi::OsString,
    fs,
    path::{Component, Path, PathBuf},
};

use crate::{
    ErrorKind, FileReferenceObservation, GitError, GitRuntime, Phase, RepoPath, RepositoryIdentity,
    SymlinkPolicy, backend,
};

impl GitRuntime {
    /// Inspect a live regular-file reference under an explicit symlink policy.
    pub async fn inspect_file_reference(
        &self,
        identity: &RepositoryIdentity,
        path: &RepoPath,
        symlink_policy: SymlinkPolicy,
    ) -> Result<FileReferenceObservation, GitError> {
        let identity = identity.clone();
        let path = path.clone();
        self.run_blocking(Phase::FileReference, move |limits| {
            if path.as_str().len() > limits.max_path_bytes() {
                return Err(GitError::new(
                    ErrorKind::ResourceLimit,
                    Phase::FileReference,
                    "file-reference path exceeds max_path_bytes",
                ));
            }
            let opened = backend::open_identity(&identity, limits)?;
            inspect(
                &opened.identity,
                path,
                symlink_policy,
                limits.max_path_bytes(),
            )
        })
        .await
    }
}

fn inspect(
    identity: &RepositoryIdentity,
    requested: RepoPath,
    policy: SymlinkPolicy,
    max_path_bytes: usize,
) -> Result<FileReferenceObservation, GitError> {
    let worktree_root = identity.worktree_root();
    let candidate = worktree_root.join(requested.as_str());
    let (resolved, followed_symlink) =
        resolve_reference(identity, &requested, policy, max_path_bytes)?;
    reject_nested_repository(worktree_root, &resolved)?;
    let metadata = fs::symlink_metadata(&resolved).map_err(|error| {
        backend::io(
            Phase::FileReference,
            &resolved,
            "cannot inspect resolved file",
            error,
        )
    })?;
    if !metadata.is_file() {
        return Err(GitError::at_path(
            ErrorKind::Unsupported,
            Phase::FileReference,
            resolved,
            "file reference does not resolve to a regular file",
        ));
    }
    let (stable, stable_followed_symlink) =
        resolve_reference(identity, &requested, policy, max_path_bytes)?;
    if stable != resolved || stable_followed_symlink != followed_symlink {
        return Err(GitError::at_path(
            ErrorKind::Unstable,
            Phase::FileReference,
            candidate,
            "file reference changed while it was inspected",
        ));
    }
    let relative = resolved.strip_prefix(worktree_root).map_err(|_| {
        GitError::new(
            ErrorKind::Backend,
            Phase::FileReference,
            "resolved path lost its worktree prefix",
        )
    })?;
    let relative = relative
        .to_str()
        .ok_or_else(|| {
            GitError::at_path(
                ErrorKind::Unsupported,
                Phase::FileReference,
                &resolved,
                "resolved file path is not UTF-8",
            )
        })?
        .replace(std::path::MAIN_SEPARATOR, "/");
    if relative.len() > max_path_bytes {
        return Err(GitError::at_path(
            ErrorKind::ResourceLimit,
            Phase::FileReference,
            &resolved,
            "resolved file-reference path exceeds max_path_bytes",
        ));
    }
    let resolved_path = RepoPath::parse(relative)
        .map_err(|message| GitError::new(ErrorKind::Unsupported, Phase::FileReference, message))?;
    FileReferenceObservation::new(requested, resolved_path, followed_symlink, metadata.len())
        .map_err(|message| GitError::new(ErrorKind::Unstable, Phase::FileReference, message))
}

#[derive(Debug)]
enum PendingComponent {
    Parent,
    Normal(OsString),
}

fn resolve_reference(
    identity: &RepositoryIdentity,
    requested: &RepoPath,
    policy: SymlinkPolicy,
    max_path_bytes: usize,
) -> Result<(PathBuf, bool), GitError> {
    let root = identity.worktree_root();
    let mut resolved = root.to_path_buf();
    let mut pending = requested
        .as_str()
        .split('/')
        .map(|segment| PendingComponent::Normal(OsString::from(segment)))
        .collect::<VecDeque<_>>();
    let mut followed = false;
    let mut visited_links = BTreeSet::new();
    while let Some(component) = pending.pop_front() {
        match component {
            PendingComponent::Parent => {
                if resolved == root || !resolved.pop() || !resolved.starts_with(root) {
                    return Err(reference_escape(&resolved));
                }
                ensure_component_authority(identity, &resolved)?;
            }
            PendingComponent::Normal(component) => {
                resolved.push(component);
                ensure_component_authority(identity, &resolved)?;
                ensure_relative_limit(root, &resolved, max_path_bytes)?;
                let metadata = fs::symlink_metadata(&resolved).map_err(|error| {
                    if error.kind() == std::io::ErrorKind::NotFound {
                        GitError::at_path(
                            ErrorKind::NotFound,
                            Phase::FileReference,
                            &resolved,
                            "file-reference component does not exist",
                        )
                    } else {
                        backend::io(
                            Phase::FileReference,
                            &resolved,
                            "cannot inspect file-reference component",
                            error,
                        )
                    }
                })?;
                if metadata.file_type().is_symlink() {
                    if policy == SymlinkPolicy::Reject {
                        return Err(GitError::at_path(
                            ErrorKind::Unsupported,
                            Phase::FileReference,
                            &resolved,
                            "file reference encounters a symbolic link",
                        ));
                    }
                    if !visited_links.insert(resolved.clone()) {
                        return Err(GitError::at_path(
                            ErrorKind::Unsupported,
                            Phase::FileReference,
                            &resolved,
                            "file reference contains a symbolic-link cycle",
                        ));
                    }
                    let target = fs::read_link(&resolved).map_err(|error| {
                        backend::io(
                            Phase::FileReference,
                            &resolved,
                            "cannot read file-reference symbolic link",
                            error,
                        )
                    })?;
                    let target_text = target.to_str().ok_or_else(|| {
                        GitError::at_path(
                            ErrorKind::Unsupported,
                            Phase::FileReference,
                            &resolved,
                            "file-reference symbolic-link target is not UTF-8",
                        )
                    })?;
                    if target_text.len() > max_path_bytes {
                        return Err(GitError::at_path(
                            ErrorKind::ResourceLimit,
                            Phase::FileReference,
                            &resolved,
                            "file-reference symbolic-link target exceeds max_path_bytes",
                        ));
                    }
                    resolved.pop();
                    prepend_target(root, &mut resolved, &mut pending, &target)?;
                    followed = true;
                } else if !metadata.is_dir() && !metadata.is_file() {
                    return Err(GitError::at_path(
                        ErrorKind::Unsupported,
                        Phase::FileReference,
                        &resolved,
                        "file-reference component is not a regular file or directory",
                    ));
                } else if metadata.is_file() && !pending.is_empty() {
                    return Err(GitError::at_path(
                        ErrorKind::NotFound,
                        Phase::FileReference,
                        &resolved,
                        "file-reference path continues through a regular file",
                    ));
                } else {
                    reject_nested_repository_component(root, &resolved, metadata.is_dir())?;
                }
            }
        }
    }
    if resolved == root {
        return Err(GitError::at_path(
            ErrorKind::Unsupported,
            Phase::FileReference,
            resolved,
            "file reference resolves to the worktree root",
        ));
    }
    Ok((resolved, followed))
}

fn prepend_target(
    root: &Path,
    resolved: &mut PathBuf,
    pending: &mut VecDeque<PendingComponent>,
    target: &Path,
) -> Result<(), GitError> {
    let mut components = Vec::new();
    if target.is_absolute() {
        let target = lexical_absolute(target)?;
        let relative = target
            .strip_prefix(root)
            .map_err(|_| reference_escape(&target))?;
        *resolved = root.to_path_buf();
        for component in relative.components() {
            match component {
                Component::CurDir => {}
                Component::ParentDir => components.push(PendingComponent::Parent),
                Component::Normal(value) => {
                    components.push(PendingComponent::Normal(value.to_os_string()));
                }
                Component::Prefix(_) | Component::RootDir => {
                    return Err(reference_escape(&target));
                }
            }
        }
    } else {
        for component in target.components() {
            match component {
                Component::CurDir => {}
                Component::ParentDir => components.push(PendingComponent::Parent),
                Component::Normal(value) => {
                    components.push(PendingComponent::Normal(value.to_os_string()));
                }
                Component::Prefix(_) | Component::RootDir => {
                    return Err(reference_escape(target));
                }
            }
        }
    }
    for component in components.into_iter().rev() {
        pending.push_front(component);
    }
    Ok(())
}

fn lexical_absolute(path: &Path) -> Result<PathBuf, GitError> {
    let mut output = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => output.push(prefix.as_os_str()),
            Component::RootDir => output.push(component.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if !output.pop() {
                    return Err(reference_escape(path));
                }
            }
            Component::Normal(value) => output.push(value),
        }
    }
    Ok(output)
}

fn ensure_component_authority(
    identity: &RepositoryIdentity,
    component: &Path,
) -> Result<(), GitError> {
    if !component.starts_with(identity.worktree_root())
        || component.starts_with(identity.git_directory())
        || component.starts_with(identity.repository_directory())
    {
        return Err(reference_escape(component));
    }
    Ok(())
}

fn ensure_relative_limit(root: &Path, path: &Path, max_path_bytes: usize) -> Result<(), GitError> {
    let relative = path
        .strip_prefix(root)
        .map_err(|_| reference_escape(path))?;
    let relative = relative.to_str().ok_or_else(|| {
        GitError::at_path(
            ErrorKind::Unsupported,
            Phase::FileReference,
            path,
            "resolved file-reference component is not UTF-8",
        )
    })?;
    if relative.len() > max_path_bytes {
        return Err(GitError::at_path(
            ErrorKind::ResourceLimit,
            Phase::FileReference,
            path,
            "resolved file-reference path exceeds max_path_bytes",
        ));
    }
    Ok(())
}

fn reference_escape(path: &Path) -> GitError {
    GitError::at_path(
        ErrorKind::Unsupported,
        Phase::FileReference,
        path,
        "file reference leaves its worktree or enters Git administration",
    )
}

fn reject_nested_repository(root: &Path, resolved: &Path) -> Result<(), GitError> {
    reject_nested_repository_component(root, resolved, false)
}

fn reject_nested_repository_component(
    root: &Path,
    resolved: &Path,
    resolved_is_directory: bool,
) -> Result<(), GitError> {
    let mut ancestor = if resolved_is_directory {
        Some(resolved)
    } else {
        resolved.parent()
    };
    while let Some(directory) = ancestor {
        if directory == root {
            break;
        }
        let marker = directory.join(".git");
        match fs::symlink_metadata(&marker) {
            Ok(_) => {
                return Err(GitError::at_path(
                    ErrorKind::Unsupported,
                    Phase::FileReference,
                    marker,
                    "file reference enters a nested Git repository or submodule",
                ));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(backend::io(
                    Phase::FileReference,
                    &marker,
                    "cannot inspect nested repository marker",
                    error,
                ));
            }
        }
        if has_bare_repository_layout(directory)? {
            return Err(GitError::at_path(
                ErrorKind::Unsupported,
                Phase::FileReference,
                directory,
                "file reference enters a nested bare Git repository",
            ));
        }
        ancestor = directory.parent();
    }
    Ok(())
}

fn has_bare_repository_layout(directory: &Path) -> Result<bool, GitError> {
    Ok(is_regular_marker(&directory.join("HEAD"))?
        && is_directory_marker(&directory.join("objects"))?
        && is_directory_marker(&directory.join("refs"))?)
}

fn is_regular_marker(path: &Path) -> Result<bool, GitError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(metadata.is_file() && !metadata.file_type().is_symlink()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(backend::io(
            Phase::FileReference,
            path,
            "cannot inspect nested bare-repository file marker",
            error,
        )),
    }
}

fn is_directory_marker(path: &Path) -> Result<bool, GitError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(metadata.is_dir() && !metadata.file_type().is_symlink()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(backend::io(
            Phase::FileReference,
            path,
            "cannot inspect nested bare-repository directory marker",
            error,
        )),
    }
}
