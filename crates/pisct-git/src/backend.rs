use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

use gix::bstr::{BStr, BString, ByteSlice};

use crate::{
    ErrorKind, GitError, GitLimits, GitlinkObservation, HeadObservation, ObjectFormat, ObjectId,
    Phase, ReferenceName, RepoPath, RepositoryIdentity, RepositoryObservation, SubmoduleWorktrees,
    limits::OBJECT_ALLOCATION_LIMIT, status,
};

const OBJECT_STORE_SLOTS: u16 = 32;

pub(crate) struct OpenRepository {
    pub(crate) repository: gix::Repository,
    pub(crate) identity: RepositoryIdentity,
}

pub(crate) fn inspect_worktree(
    path: &Path,
    limits: &GitLimits,
) -> Result<RepositoryObservation, GitError> {
    let opened = open_worktree(path, limits)?;
    let repository = &opened.repository;
    let head = repository
        .head()
        .map_err(|error| backend(Phase::Identity, "cannot read HEAD", error))?;
    let reference = head.referent_name().ok_or_else(|| {
        GitError::new(
            ErrorKind::Unsupported,
            Phase::Identity,
            "a symbolic Git HEAD reference is required",
        )
    })?;
    let reference = reference.as_bstr().to_str().map_err(|_| {
        GitError::new(
            ErrorKind::Unsupported,
            Phase::Identity,
            "HEAD reference is not UTF-8",
        )
    })?;
    let reference = ReferenceName::parse(reference.to_owned())
        .map_err(|message| GitError::new(ErrorKind::Unsupported, Phase::Identity, message))?;
    let commit = head
        .id()
        .ok_or_else(|| {
            GitError::new(
                ErrorKind::Unsupported,
                Phase::Identity,
                "Git HEAD must identify a commit",
            )
        })?
        .object()
        .map_err(|error| backend(Phase::Identity, "cannot read HEAD object", error))?
        .try_into_commit()
        .map_err(|error| backend(Phase::Identity, "HEAD does not identify a commit", error))?;
    let commit_id = ObjectId::from_gix(commit.id).map_err(model_identity)?;
    let tree_id = commit
        .tree_id()
        .map_err(|error| backend(Phase::Identity, "cannot read HEAD tree", error))?;
    let tree_id = ObjectId::from_gix(tree_id.detach()).map_err(model_identity)?;
    let head = HeadObservation::new(reference, commit_id, tree_id).map_err(model_identity)?;

    let status = status::snapshot(repository, opened.identity.worktree_root(), limits)?;
    let gitlinks = collect_gitlinks(&commit, limits)?;
    RepositoryObservation::new(
        opened.identity,
        head,
        status,
        gitlinks,
        SubmoduleWorktrees::Uninspected,
    )
    .map_err(model_identity)
}

pub(crate) fn open_identity(
    identity: &RepositoryIdentity,
    limits: &GitLimits,
) -> Result<OpenRepository, GitError> {
    let opened = open_worktree(identity.worktree_root(), limits)?;
    if &opened.identity != identity {
        return Err(GitError::new(
            ErrorKind::IdentityChanged,
            Phase::Identity,
            "repository identity changed since it was observed",
        ));
    }
    Ok(opened)
}

fn open_worktree(path: &Path, limits: &GitLimits) -> Result<OpenRepository, GitError> {
    if !path.is_absolute() {
        return Err(GitError::at_path(
            ErrorKind::InvalidInput,
            Phase::Open,
            path,
            "worktree path must be absolute",
        ));
    }
    let canonical_input = fs::canonicalize(path)
        .map_err(|error| io(Phase::Open, path, "cannot canonicalize worktree", error))?;
    if canonical_input != path {
        return Err(GitError::at_path(
            ErrorKind::InvalidInput,
            Phase::Open,
            path,
            "worktree path must already be canonical",
        ));
    }
    let dot_git = path.join(".git");
    let dot_git_is_directory = validate_dot_git(&dot_git)?;
    let expected = expected_layout(&dot_git, &canonical_input, dot_git_is_directory, limits)?;
    validate_administration_paths(&expected.git_directory, &expected.repository_directory)?;
    reject_indirect_administration(&expected.repository_directory)?;
    validate_worktree_pattern_sources(&canonical_input)?;
    // Discovery is a cross-check only after every path it can consult (gitfile,
    // HEAD, commondir, refs, config, and object administration) is preflighted.
    let discovered_kind = gix::discover::is_git(&dot_git).map_err(|error| {
        backend(
            Phase::Open,
            "worktree does not have a supported Git layout",
            error,
        )
    })?;
    validate_layout(
        &discovered_kind,
        &dot_git,
        &canonical_input,
        &expected.git_directory,
        &expected.repository_directory,
    )?;

    let options = gix::open::Options::isolated()
        .strict_config(true)
        .bail_if_untrusted(true)
        .object_store_slots(gix::odb::store::init::Slots::Given(OBJECT_STORE_SLOTS))
        // gix 0.87.1 interprets this value as disabling replacement loading.
        // Isolated options also set include-following to false and prevent all
        // user/system/environment configuration during the open itself.
        .config_overrides([
            "core.useReplaceRefs=true".to_owned(),
            format!("gitoxide.objects.allocLimit={OBJECT_ALLOCATION_LIMIT}"),
        ]);
    let repository = gix::open_opts(path, options).map_err(|error| {
        backend(
            Phase::Open,
            "strict isolated Git repository open failed",
            error,
        )
    })?;
    let worktree = repository.workdir().ok_or_else(|| {
        GitError::new(
            ErrorKind::Unsupported,
            Phase::Open,
            "a Git worktree is required",
        )
    })?;
    let worktree = canonical_exact_directory(worktree, Phase::Identity, "worktree root")?;
    if worktree != canonical_input {
        return Err(GitError::new(
            ErrorKind::IdentityChanged,
            Phase::Identity,
            "opened Git worktree does not match the requested root",
        ));
    }
    let git_directory =
        canonical_exact_directory(repository.git_dir(), Phase::Identity, "Git directory")?;
    // Linked-worktree `commondir` values are normally relative (for example
    // `../..`), so Gitoxide can expose a lexically non-normal path here. Resolve
    // it before validating the structural authority relationship below.
    let repository_directory = canonical_directory(
        repository.common_dir(),
        Phase::Identity,
        "common Git directory",
    )?;
    if git_directory != expected.git_directory
        || repository_directory != expected.repository_directory
    {
        return Err(GitError::new(
            ErrorKind::IdentityChanged,
            Phase::Identity,
            "Git administration authority changed while the repository was opened",
        ));
    }
    validate_layout(
        &discovered_kind,
        &dot_git,
        &worktree,
        &git_directory,
        &repository_directory,
    )?;
    validate_administration_paths(&git_directory, &repository_directory)?;
    validate_backend_administration(&repository, &git_directory, &repository_directory)?;
    preflight_config(&repository, &worktree, &repository_directory)?;
    reject_incomplete_or_indirect_objects(&repository, &repository_directory)?;
    validate_worktree_pattern_sources(&worktree)?;

    let object_format = ObjectFormat::from_gix(repository.object_hash()).map_err(model_identity)?;
    let identity =
        RepositoryIdentity::new(repository_directory, worktree, git_directory, object_format)
            .map_err(model_identity)?;
    Ok(OpenRepository {
        repository,
        identity,
    })
}

struct ExpectedLayout {
    git_directory: PathBuf,
    repository_directory: PathBuf,
}

fn validate_dot_git(path: &Path) -> Result<bool, GitError> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| io(Phase::Identity, path, "cannot inspect .git", error))?;
    if metadata.file_type().is_symlink() || (!metadata.is_file() && !metadata.is_dir()) {
        return Err(GitError::at_path(
            ErrorKind::Unsupported,
            Phase::Identity,
            path,
            ".git must be a real directory or regular gitfile",
        ));
    }
    require_canonical(path)?;
    Ok(metadata.is_dir())
}

fn expected_layout(
    dot_git: &Path,
    worktree: &Path,
    dot_git_is_directory: bool,
    limits: &GitLimits,
) -> Result<ExpectedLayout, GitError> {
    if dot_git_is_directory {
        return Ok(ExpectedLayout {
            git_directory: dot_git.to_path_buf(),
            repository_directory: dot_git.to_path_buf(),
        });
    }
    let git_directory = read_gitfile(dot_git, limits)?;
    let commondir = git_directory.join("commondir");
    let repository_directory = match fs::symlink_metadata(&commondir) {
        Ok(_) => {
            let repository_directory =
                read_administration_pointer(&commondir, None, &git_directory, limits)?;
            if git_directory.parent() != Some(repository_directory.join("worktrees").as_path()) {
                return Err(unsupported_layout(
                    "linked-worktree Git directory is not a direct child of the common worktrees directory",
                ));
            }
            let backlink = read_administration_file_pointer(
                &git_directory.join("gitdir"),
                None,
                &git_directory,
                limits,
            )?;
            if backlink != dot_git {
                return Err(unsupported_layout(
                    "linked-worktree Git directory does not point back to the requested gitfile",
                ));
            }
            repository_directory
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            if !submodule_git_dir_belongs_to_worktree(&git_directory, worktree) {
                return Err(unsupported_layout(
                    "gitfile does not identify a linked worktree or absorbed submodule",
                ));
            }
            git_directory.clone()
        }
        Err(error) => {
            return Err(io(
                Phase::Identity,
                &commondir,
                "cannot inspect common-directory pointer",
                error,
            ));
        }
    };
    Ok(ExpectedLayout {
        git_directory,
        repository_directory,
    })
}

fn read_gitfile(path: &Path, limits: &GitLimits) -> Result<PathBuf, GitError> {
    let base = path.parent().ok_or_else(|| {
        GitError::at_path(
            ErrorKind::Unsupported,
            Phase::Identity,
            path,
            "gitfile has no worktree parent",
        )
    })?;
    read_administration_pointer(path, Some("gitdir: "), base, limits)
}

fn read_administration_pointer(
    path: &Path,
    prefix: Option<&str>,
    base: &Path,
    limits: &GitLimits,
) -> Result<PathBuf, GitError> {
    let candidate = read_administration_pointer_value(path, prefix, base, limits)?;
    canonical_exact_directory(&candidate, Phase::Identity, "Git administration target")
}

fn read_administration_file_pointer(
    path: &Path,
    prefix: Option<&str>,
    base: &Path,
    limits: &GitLimits,
) -> Result<PathBuf, GitError> {
    let candidate = read_administration_pointer_value(path, prefix, base, limits)?;
    canonical_exact_file(&candidate, Phase::Identity, "Git administration target")
}

fn read_administration_pointer_value(
    path: &Path,
    prefix: Option<&str>,
    base: &Path,
    limits: &GitLimits,
) -> Result<PathBuf, GitError> {
    validate_admin_file(path, true)?;
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| io(Phase::Identity, path, "cannot inspect Git pointer", error))?;
    let maximum = u64::try_from(limits.max_path_bytes())
        .unwrap_or(u64::MAX)
        .saturating_add(16);
    if metadata.len() > maximum {
        return Err(GitError::at_path(
            ErrorKind::ResourceLimit,
            Phase::Identity,
            path,
            "Git administration pointer exceeds max_path_bytes",
        ));
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .map_err(|error| io(Phase::Identity, path, "cannot open Git pointer", error))?
        .take(maximum.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| io(Phase::Identity, path, "cannot read Git pointer", error))?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > maximum {
        return Err(GitError::at_path(
            ErrorKind::ResourceLimit,
            Phase::Identity,
            path,
            "Git administration pointer grew beyond max_path_bytes",
        ));
    }
    let text = std::str::from_utf8(&bytes).map_err(|_| {
        GitError::at_path(
            ErrorKind::Unsupported,
            Phase::Identity,
            path,
            "Git administration pointer is not UTF-8",
        )
    })?;
    let text = text.strip_suffix('\n').unwrap_or(text);
    let text = text.strip_suffix('\r').unwrap_or(text);
    if text.contains(['\n', '\r']) {
        return Err(GitError::at_path(
            ErrorKind::Unsupported,
            Phase::Identity,
            path,
            "Git administration pointer has multiple lines",
        ));
    }
    let value = match prefix {
        Some(prefix) => text.strip_prefix(prefix).ok_or_else(|| {
            GitError::at_path(
                ErrorKind::Unsupported,
                Phase::Identity,
                path,
                "gitfile does not use the canonical 'gitdir: ' form",
            )
        })?,
        None => text,
    };
    if value.is_empty() || value.len() > limits.max_path_bytes() {
        return Err(GitError::at_path(
            ErrorKind::ResourceLimit,
            Phase::Identity,
            path,
            "Git administration target is empty or exceeds max_path_bytes",
        ));
    }
    let value = Path::new(value);
    let candidate = if value.is_absolute() {
        value.to_path_buf()
    } else {
        base.join(value)
    };
    let candidate = lexical_absolute(&candidate)?;
    reject_symlink_components(&candidate)?;
    Ok(candidate)
}

fn lexical_absolute(path: &Path) -> Result<PathBuf, GitError> {
    use std::path::Component;
    if !path.is_absolute() {
        return Err(GitError::at_path(
            ErrorKind::Unsupported,
            Phase::Identity,
            path,
            "Git administration target is not absolute after resolution",
        ));
    }
    let mut output = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => output.push(prefix.as_os_str()),
            Component::RootDir => output.push(component.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if !output.pop() {
                    return Err(GitError::at_path(
                        ErrorKind::Unsupported,
                        Phase::Identity,
                        path,
                        "Git administration target escapes the filesystem root",
                    ));
                }
            }
            Component::Normal(value) => output.push(value),
        }
    }
    Ok(output)
}

fn reject_symlink_components(path: &Path) -> Result<(), GitError> {
    use std::path::Component;

    let mut current = PathBuf::new();
    for component in path.components() {
        current.push(component.as_os_str());
        if matches!(component, Component::Prefix(_)) {
            continue;
        }
        let metadata = fs::symlink_metadata(&current).map_err(|error| {
            io(
                Phase::Identity,
                &current,
                "cannot inspect Git administration component",
                error,
            )
        })?;
        if metadata.file_type().is_symlink() {
            return Err(GitError::at_path(
                ErrorKind::Unsupported,
                Phase::Identity,
                &current,
                "Git administration target contains a symbolic link or reparse point",
            ));
        }
    }
    Ok(())
}

fn validate_administration_paths(
    git_directory: &Path,
    repository_directory: &Path,
) -> Result<(), GitError> {
    validate_admin_file(&git_directory.join("HEAD"), true)?;
    validate_admin_file(&git_directory.join("index"), false)?;
    validate_shared_indexes(git_directory)?;
    validate_admin_file(&git_directory.join("config.worktree"), false)?;
    validate_admin_file(&git_directory.join("commondir"), false)?;
    validate_admin_file(&git_directory.join("gitdir"), false)?;
    validate_admin_pattern_sources(git_directory)?;
    validate_admin_file(&repository_directory.join("config"), true)?;
    validate_admin_file(&repository_directory.join("packed-refs"), false)?;
    if repository_directory != git_directory {
        validate_admin_pattern_sources(repository_directory)?;
    }
    let refs = repository_directory.join("refs");
    validate_admin_directory(&refs, true)?;
    validate_administration_tree(&refs, Phase::Identity, "reference store")?;
    let objects = repository_directory.join("objects");
    validate_admin_directory(&objects, true)?;
    validate_administration_tree(&objects, Phase::Configuration, "object store")?;
    Ok(())
}

fn validate_admin_pattern_sources(directory: &Path) -> Result<(), GitError> {
    let info = directory.join("info");
    validate_admin_directory(&info, false)?;
    validate_admin_file(&info.join("exclude"), false)?;
    validate_admin_file(&info.join("attributes"), false)?;
    Ok(())
}

fn validate_worktree_pattern_sources(worktree: &Path) -> Result<(), GitError> {
    let initial = fs::read_dir(worktree).map_err(|error| {
        io(
            Phase::Configuration,
            worktree,
            "cannot inspect worktree pattern sources",
            error,
        )
    })?;
    let mut directories = vec![(worktree.to_path_buf(), initial)];
    while let Some((directory, entries)) = directories.last_mut() {
        let Some(entry) = entries.next() else {
            directories.pop();
            continue;
        };
        let entry = entry.map_err(|error| {
            io(
                Phase::Configuration,
                directory,
                "cannot inspect worktree pattern-source entry",
                error,
            )
        })?;
        let name = entry.file_name();
        if name == ".git" {
            continue;
        }
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path).map_err(|error| {
            io(
                Phase::Configuration,
                &path,
                "cannot inspect worktree pattern-source path",
                error,
            )
        })?;
        if name == ".gitignore" || name == ".gitattributes" {
            if metadata.file_type().is_symlink() || !metadata.is_file() {
                return Err(GitError::at_path(
                    ErrorKind::Unsupported,
                    Phase::Configuration,
                    path,
                    "worktree Git pattern source must be a real regular file",
                ));
            }
            require_canonical(&path)?;
            continue;
        }
        if metadata.is_dir()
            && !metadata.file_type().is_symlink()
            && !has_nested_repository_marker(&path)?
        {
            let child_entries = fs::read_dir(&path).map_err(|error| {
                io(
                    Phase::Configuration,
                    &path,
                    "cannot inspect worktree pattern-source directory",
                    error,
                )
            })?;
            directories.push((path, child_entries));
        }
    }
    Ok(())
}

fn has_nested_repository_marker(directory: &Path) -> Result<bool, GitError> {
    match fs::symlink_metadata(directory.join(".git")) {
        Ok(_) => return Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(io(
                Phase::Configuration,
                directory,
                "cannot inspect nested repository marker",
                error,
            ));
        }
    }
    Ok(path_is_regular(&directory.join("HEAD"))?
        && path_is_directory(&directory.join("objects"))?
        && path_is_directory(&directory.join("refs"))?)
}

fn path_is_regular(path: &Path) -> Result<bool, GitError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(metadata.is_file() && !metadata.file_type().is_symlink()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(io(
            Phase::Configuration,
            path,
            "cannot inspect possible nested repository file marker",
            error,
        )),
    }
}

fn path_is_directory(path: &Path) -> Result<bool, GitError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(metadata.is_dir() && !metadata.file_type().is_symlink()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(io(
            Phase::Configuration,
            path,
            "cannot inspect possible nested repository directory marker",
            error,
        )),
    }
}

fn validate_shared_indexes(git_directory: &Path) -> Result<(), GitError> {
    let entries = fs::read_dir(git_directory).map_err(|error| {
        io(
            Phase::Identity,
            git_directory,
            "cannot inspect Git directory for split-index storage",
            error,
        )
    })?;
    for entry in entries {
        let entry = entry.map_err(|error| {
            io(
                Phase::Identity,
                git_directory,
                "cannot inspect split-index storage entry",
                error,
            )
        })?;
        if entry
            .file_name()
            .to_string_lossy()
            .starts_with("sharedindex.")
        {
            validate_admin_file(&entry.path(), true)?;
        }
    }
    Ok(())
}

fn validate_backend_administration(
    repository: &gix::Repository,
    git_directory: &Path,
    repository_directory: &Path,
) -> Result<(), GitError> {
    let backend_git_directory = fs::canonicalize(repository.git_dir()).map_err(|error| {
        io(
            Phase::Identity,
            repository.git_dir(),
            "cannot resolve backend Git directory",
            error,
        )
    })?;
    let backend_common_directory = fs::canonicalize(repository.common_dir()).map_err(|error| {
        io(
            Phase::Identity,
            repository.common_dir(),
            "cannot resolve backend common Git directory",
            error,
        )
    })?;
    if backend_git_directory != git_directory || backend_common_directory != repository_directory {
        return Err(GitError::new(
            ErrorKind::Unsupported,
            Phase::Identity,
            "Git administration paths contain a symbolic link or noncanonical component",
        ));
    }
    Ok(())
}

fn validate_admin_file(path: &Path, required: bool) -> Result<(), GitError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            Err(GitError::at_path(
                ErrorKind::Unsupported,
                Phase::Identity,
                path,
                "Git administration file is not a real regular file",
            ))
        }
        Ok(_) => {
            require_canonical(path)?;
            Ok(())
        }
        Err(error) if !required && error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(io(
            Phase::Identity,
            path,
            "cannot inspect Git administration file",
            error,
        )),
    }
}

fn validate_admin_directory(path: &Path, required: bool) -> Result<(), GitError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
            Err(GitError::at_path(
                ErrorKind::Unsupported,
                Phase::Identity,
                path,
                "Git administration directory is not a real directory",
            ))
        }
        Ok(_) => {
            require_canonical(path)?;
            Ok(())
        }
        Err(error) if !required && error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(io(
            Phase::Identity,
            path,
            "cannot inspect Git administration directory",
            error,
        )),
    }
}

fn validate_administration_tree(root: &Path, phase: Phase, label: &str) -> Result<(), GitError> {
    let initial = fs::read_dir(root)
        .map_err(|error| io(phase, root, &format!("cannot inspect {label}"), error))?;
    // Keep only one iterator per directory depth. Work is proportional to the
    // object store, but memory is independent of its total entry count.
    let mut directories = vec![(root.to_path_buf(), initial)];
    while let Some((directory, entries)) = directories.last_mut() {
        let Some(entry) = entries.next() else {
            directories.pop();
            continue;
        };
        let entry = entry.map_err(|error| {
            io(
                phase,
                directory,
                &format!("cannot inspect {label} entry"),
                error,
            )
        })?;
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path)
            .map_err(|error| io(phase, &path, &format!("cannot inspect {label} path"), error))?;
        if metadata.file_type().is_symlink() || (!metadata.is_file() && !metadata.is_dir()) {
            return Err(GitError::at_path(
                ErrorKind::Unsupported,
                phase,
                path,
                format!("{label} path is a symbolic link, reparse point, or special file"),
            ));
        }
        require_canonical(&path)?;
        if metadata.is_dir() {
            let child_entries = fs::read_dir(&path).map_err(|error| {
                io(
                    phase,
                    &path,
                    &format!("cannot inspect {label} directory"),
                    error,
                )
            })?;
            directories.push((path, child_entries));
        }
    }
    Ok(())
}

fn reject_indirect_administration(common: &Path) -> Result<(), GitError> {
    for (relative, message) in [
        (
            "objects/info/alternates",
            "object alternates are not supported",
        ),
        ("shallow", "shallow history is not supported"),
        ("info/grafts", "grafted history is not supported"),
        ("refs/replace", "replacement references are not supported"),
    ] {
        let path = common.join(relative);
        match fs::symlink_metadata(&path) {
            Ok(_) => {
                return Err(GitError::at_path(
                    ErrorKind::Unsupported,
                    Phase::Configuration,
                    path,
                    message,
                ));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(io(
                    Phase::Configuration,
                    &path,
                    "cannot inspect indirect Git administration",
                    error,
                ));
            }
        }
    }
    reject_promisor_pack_markers(common)?;
    Ok(())
}

fn reject_promisor_pack_markers(common: &Path) -> Result<(), GitError> {
    let pack_directory = common.join("objects/pack");
    let entries = match fs::read_dir(&pack_directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(io(
                Phase::Configuration,
                &pack_directory,
                "cannot inspect object pack directory",
                error,
            ));
        }
    };
    for entry in entries {
        let entry = entry.map_err(|error| {
            io(
                Phase::Configuration,
                &pack_directory,
                "cannot inspect object pack entry",
                error,
            )
        })?;
        if entry.file_name().to_string_lossy().ends_with(".promisor") {
            return Err(GitError::at_path(
                ErrorKind::Unsupported,
                Phase::Configuration,
                entry.path(),
                "promisor object packs are not supported",
            ));
        }
    }
    Ok(())
}

fn require_canonical(path: &Path) -> Result<(), GitError> {
    let canonical = fs::canonicalize(path).map_err(|error| {
        io(
            Phase::Identity,
            path,
            "cannot canonicalize Git administration path",
            error,
        )
    })?;
    if canonical != path {
        return Err(GitError::at_path(
            ErrorKind::Unsupported,
            Phase::Identity,
            path,
            "Git administration path contains a symbolic link or reparse point",
        ));
    }
    Ok(())
}

fn preflight_config(
    repository: &gix::Repository,
    worktree: &Path,
    common: &Path,
) -> Result<(), GitError> {
    let snapshot = repository.config_snapshot();
    for section in snapshot.plumbing().sections() {
        let name = section
            .header()
            .name()
            .to_str()
            .map_err(|_| {
                GitError::new(
                    ErrorKind::Unsupported,
                    Phase::Configuration,
                    "Git configuration section name is not UTF-8",
                )
            })?
            .to_ascii_lowercase();
        if matches!(name.as_str(), "include" | "includeif") {
            return rejected_config(&name, "*");
        }
        for value_name in section.value_names() {
            let key = value_name.to_ascii_lowercase();
            if name == "core" && matches!(key.as_str(), "attributesfile" | "excludesfile") {
                let full_key = if key == "attributesfile" {
                    "core.attributesFile"
                } else {
                    "core.excludesFile"
                };
                let configured = snapshot.trusted_path(full_key).map_err(|error| {
                    backend(
                        Phase::Configuration,
                        "cannot resolve configured repository path",
                        error,
                    )
                })?;
                if configured
                    .as_deref()
                    .is_none_or(|path| !config_path_is_internal(path, worktree, common))
                {
                    return rejected_config(&name, &key);
                }
                continue;
            }
            let rejected = match name.as_str() {
                "filter" => matches!(key.as_str(), "clean" | "smudge" | "process" | "required"),
                "diff" => matches!(key.as_str(), "external" | "textconv" | "command"),
                "merge" => key == "driver",
                "credential" => key == "helper",
                "core" => matches!(
                    key.as_str(),
                    "hookspath" | "fsmonitor" | "alternaterefscommand"
                ),
                "extensions" => key == "partialclone",
                "remote" => key == "promisor",
                "submodule" => key == "update",
                _ => false,
            };
            if rejected {
                return rejected_config(&name, &key);
            }
        }
    }
    Ok(())
}

fn config_path_is_internal(path: &Path, worktree: &Path, common: &Path) -> bool {
    let candidate = if path.is_absolute() {
        path.to_path_buf()
    } else {
        worktree.join(path)
    };
    let Ok(canonical) = fs::canonicalize(&candidate) else {
        return false;
    };
    if canonical != candidate {
        return false;
    }
    canonical.starts_with(worktree) || canonical.starts_with(common)
}

fn validate_layout(
    discovered: &gix::discover::repository::Kind,
    dot_git: &Path,
    worktree: &Path,
    git_directory: &Path,
    common_directory: &Path,
) -> Result<(), GitError> {
    use gix::discover::{path::RepositoryKind, repository::Kind};
    match discovered {
        Kind::WorkTree {
            linked_git_dir: None,
        } => {
            if git_directory != dot_git || common_directory != git_directory {
                return Err(unsupported_layout(
                    "ordinary worktree administration escaped its .git directory",
                ));
            }
        }
        Kind::WorkTree {
            linked_git_dir: Some(discovered_git_dir),
        } => {
            let discovered_git_dir = canonical_directory(
                discovered_git_dir,
                Phase::Identity,
                "discovered linked-worktree Git directory",
            )?;
            if discovered_git_dir != git_directory
                || !matches!(
                    gix::discover::path::repository_kind(git_directory),
                    Some(RepositoryKind::LinkedWorktree)
                )
                || git_directory.parent() != Some(common_directory.join("worktrees").as_path())
            {
                return Err(unsupported_layout(
                    "linked worktree does not use its common repository's worktrees directory",
                ));
            }
        }
        Kind::Submodule {
            git_dir: discovered_git_dir,
        } => {
            let discovered_git_dir = canonical_directory(
                discovered_git_dir,
                Phase::Identity,
                "discovered submodule Git directory",
            )?;
            if discovered_git_dir != git_directory
                || common_directory != git_directory
                || !matches!(
                    gix::discover::path::repository_kind(git_directory),
                    Some(RepositoryKind::Submodule)
                )
                || !submodule_git_dir_belongs_to_worktree(git_directory, worktree)
            {
                return Err(unsupported_layout(
                    "submodule gitfile does not identify an absorbed repository beneath its containing superproject",
                ));
            }
        }
        Kind::PossiblyBare | Kind::WorkTreeGitDir { .. } | Kind::SubmoduleGitDir => {
            return Err(unsupported_layout(
                "requested path is not an exact supported worktree root",
            ));
        }
    }
    Ok(())
}

fn submodule_git_dir_belongs_to_worktree(git_directory: &Path, worktree: &Path) -> bool {
    let mut cursor = git_directory;
    while let Some(parent) = cursor.parent() {
        if cursor.file_name().is_some_and(|name| name == "modules")
            && parent.file_name().is_some_and(|name| name == ".git")
        {
            return parent
                .parent()
                .is_some_and(|superproject| worktree.starts_with(superproject));
        }
        cursor = parent;
    }
    false
}

fn unsupported_layout(message: &str) -> GitError {
    GitError::new(ErrorKind::Unsupported, Phase::Identity, message)
}

fn reject_incomplete_or_indirect_objects(
    repository: &gix::Repository,
    common: &Path,
) -> Result<(), GitError> {
    let alternates = common.join("objects/info/alternates");
    if fs::symlink_metadata(&alternates).is_ok() {
        return Err(GitError::at_path(
            ErrorKind::Unsupported,
            Phase::Configuration,
            alternates,
            "object alternates are not supported",
        ));
    }
    if repository.is_shallow() {
        return Err(GitError::new(
            ErrorKind::Unsupported,
            Phase::Configuration,
            "shallow history is not supported",
        ));
    }
    let references = repository.references().map_err(|error| {
        backend(
            Phase::Configuration,
            "cannot inspect replacement references",
            error,
        )
    })?;
    let mut replacements = references.prefixed("refs/replace/").map_err(|error| {
        backend(
            Phase::Configuration,
            "cannot inspect replacement references",
            error,
        )
    })?;
    if let Some(reference) = replacements.next() {
        reference.map_err(|error| {
            backend(
                Phase::Configuration,
                "cannot inspect replacement reference",
                error,
            )
        })?;
        return Err(GitError::new(
            ErrorKind::Unsupported,
            Phase::Configuration,
            "replacement references are not supported",
        ));
    }
    Ok(())
}

fn collect_gitlinks(
    commit: &gix::Commit<'_>,
    limits: &GitLimits,
) -> Result<Vec<GitlinkObservation>, GitError> {
    let tree = commit
        .tree()
        .map_err(|error| backend(Phase::Object, "cannot read HEAD tree", error))?;
    let mut collector = GitlinkCollector::new(limits);
    let traversal = tree.traverse().breadthfirst(&mut collector);
    if let Some(error) = collector.error.take() {
        return Err(error);
    }
    traversal.map_err(|error| backend(Phase::Object, "cannot traverse HEAD tree", error))?;
    let mut gitlinks = collector.gitlinks;
    gitlinks.sort_by(|left, right| left.path().cmp(right.path()));
    Ok(gitlinks)
}

struct GitlinkCollector<'a> {
    limits: &'a GitLimits,
    paths: std::collections::VecDeque<BString>,
    path: BString,
    gitlinks: Vec<GitlinkObservation>,
    error: Option<GitError>,
}

impl<'a> GitlinkCollector<'a> {
    fn new(limits: &'a GitLimits) -> Self {
        Self {
            limits,
            paths: std::collections::VecDeque::new(),
            path: BString::default(),
            gitlinks: Vec::new(),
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
        match self.path.rfind_byte(b'/') {
            Some(position) => self.path.truncate(position),
            None => self.path.clear(),
        }
    }

    fn record_gitlink(&mut self, entry: &gix::objs::tree::EntryRef<'_>) -> Result<(), GitError> {
        if self.gitlinks.len() == self.limits.max_status_entries() {
            return Err(GitError::new(
                ErrorKind::ResourceLimit,
                Phase::Object,
                "gitlink count exceeds max_status_entries",
            ));
        }
        let path = self.path.to_str().map_err(|_| {
            GitError::new(
                ErrorKind::Unsupported,
                Phase::Object,
                "HEAD tree contains a non-UTF-8 gitlink path",
            )
        })?;
        if path.len() > self.limits.max_path_bytes() {
            return Err(GitError::new(
                ErrorKind::ResourceLimit,
                Phase::Object,
                "gitlink path exceeds max_path_bytes",
            ));
        }
        let path = RepoPath::parse(path.to_owned())
            .map_err(|message| GitError::new(ErrorKind::Unsupported, Phase::Object, message))?;
        let commit = ObjectId::from_gix(entry.oid.to_owned()).map_err(model_identity)?;
        self.gitlinks.push(GitlinkObservation::new(path, commit));
        Ok(())
    }
}

impl gix::traverse::tree::Visit for GitlinkCollector<'_> {
    fn pop_back_tracked_path_and_set_current(&mut self) {
        self.path = self.paths.pop_back().unwrap_or_default();
    }

    fn pop_front_tracked_path_and_set_current(&mut self) {
        self.path = self.paths.pop_front().unwrap_or_default();
    }

    fn push_back_tracked_path_component(&mut self, component: &BStr) {
        self.push_component(component);
        self.paths.push_back(self.path.clone());
    }

    fn push_path_component(&mut self, component: &BStr) {
        self.push_component(component);
    }

    fn pop_path_component(&mut self) {
        self.pop_component();
    }

    fn visit_tree(
        &mut self,
        _entry: &gix::objs::tree::EntryRef<'_>,
    ) -> gix::traverse::tree::visit::Action {
        if self.error.is_some() {
            std::ops::ControlFlow::Break(())
        } else {
            std::ops::ControlFlow::Continue(true)
        }
    }

    fn visit_nontree(
        &mut self,
        entry: &gix::objs::tree::EntryRef<'_>,
    ) -> gix::traverse::tree::visit::Action {
        if entry.mode.is_commit()
            && let Err(error) = self.record_gitlink(entry)
        {
            self.error = Some(error);
            return std::ops::ControlFlow::Break(());
        }
        std::ops::ControlFlow::Continue(true)
    }
}

fn canonical_exact_directory(path: &Path, phase: Phase, label: &str) -> Result<PathBuf, GitError> {
    let canonical = canonical_directory(path, phase, label)?;
    if canonical != path {
        return Err(GitError::at_path(
            ErrorKind::Unsupported,
            phase,
            path,
            format!("{label} is not canonical"),
        ));
    }
    Ok(canonical)
}

fn canonical_exact_file(path: &Path, phase: Phase, label: &str) -> Result<PathBuf, GitError> {
    let canonical = fs::canonicalize(path)
        .map_err(|error| io(phase, path, &format!("cannot canonicalize {label}"), error))?;
    if canonical != path {
        return Err(GitError::at_path(
            ErrorKind::Unsupported,
            phase,
            path,
            format!("{label} is not canonical"),
        ));
    }
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| io(phase, path, &format!("cannot inspect {label}"), error))?;
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err(GitError::at_path(
            ErrorKind::Unsupported,
            phase,
            path,
            format!("{label} must be a real regular file"),
        ));
    }
    path.to_str().ok_or_else(|| {
        GitError::at_path(
            ErrorKind::Unsupported,
            phase,
            path,
            format!("{label} is not UTF-8"),
        )
    })?;
    Ok(canonical)
}

fn canonical_directory(path: &Path, phase: Phase, label: &str) -> Result<PathBuf, GitError> {
    let canonical = fs::canonicalize(path)
        .map_err(|error| io(phase, path, &format!("cannot canonicalize {label}"), error))?;
    let metadata = fs::symlink_metadata(&canonical)
        .map_err(|error| io(phase, &canonical, &format!("cannot inspect {label}"), error))?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err(GitError::at_path(
            ErrorKind::Unsupported,
            phase,
            &canonical,
            format!("{label} must be a real directory"),
        ));
    }
    canonical.to_str().ok_or_else(|| {
        GitError::at_path(
            ErrorKind::Unsupported,
            phase,
            &canonical,
            format!("{label} is not UTF-8"),
        )
    })?;
    Ok(canonical)
}

fn rejected_config(section: &str, key: &str) -> Result<(), GitError> {
    Err(GitError::new(
        ErrorKind::Unsupported,
        Phase::Configuration,
        format!(
            "repository configuration '{section}.{key}' can delegate work outside the passive kernel"
        ),
    ))
}

fn model_identity(message: String) -> GitError {
    GitError::new(ErrorKind::Unsupported, Phase::Identity, message)
}

pub(crate) fn backend(phase: Phase, context: &str, error: impl std::fmt::Display) -> GitError {
    GitError::new(ErrorKind::Backend, phase, format!("{context}: {error}"))
}

pub(crate) fn io(phase: Phase, path: &Path, context: &str, error: std::io::Error) -> GitError {
    GitError::at_path(
        ErrorKind::Backend,
        phase,
        path,
        format!("{context}: {error}"),
    )
}
