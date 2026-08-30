use std::{
    collections::BTreeMap,
    convert::Infallible,
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

use gix::bstr::{BString, ByteSlice};

use crate::{
    ErrorKind, EvidenceDigest, GitError, GitLimits, Phase, RepoPath, StatusEntry, StatusSnapshot,
    StatusState, model::compute_status_digest,
};

#[derive(Default)]
struct RawStatus {
    index: Option<StatusState>,
    worktree: Option<StatusState>,
}

pub(crate) fn snapshot(
    repository: &gix::Repository,
    worktree: &Path,
    limits: &GitLimits,
) -> Result<StatusSnapshot, GitError> {
    let mut by_path = BTreeMap::<RepoPath, RawStatus>::new();
    let index = repository
        .index_or_empty()
        .map_err(|error| backend("cannot open worktree index", error))?;

    append_tree_index(repository, &index, limits, &mut by_path)?;
    append_index_worktree(repository, &index, limits, &mut by_path)?;
    append_untracked(repository, &index, limits, &mut by_path)?;

    let mut total_hashed = 0_u64;
    let mut entries = Vec::with_capacity(by_path.len());
    for (path, raw) in by_path {
        let index_digest = raw
            .index
            .map(|state| fingerprint_index(&index, &path, state))
            .transpose()?;
        let worktree_digest = raw
            .worktree
            .map(|_| fingerprint(worktree, &path, limits, &mut total_hashed))
            .transpose()?;
        entries.push(
            StatusEntry::new(path, raw.index, index_digest, raw.worktree, worktree_digest)
                .map_err(|message| GitError::new(ErrorKind::Backend, Phase::Status, message))?,
        );
    }
    let digest = compute_status_digest(&entries);
    StatusSnapshot::new(entries, digest)
        .map_err(|message| GitError::new(ErrorKind::Backend, Phase::Status, message))
}

fn append_tree_index(
    repository: &gix::Repository,
    index: &gix::index::State,
    limits: &GitLimits,
    by_path: &mut BTreeMap<RepoPath, RawStatus>,
) -> Result<(), GitError> {
    let tree = repository
        .head_tree_id()
        .map_err(|error| backend("cannot read HEAD tree", error))?;
    let mut callback_error = None;
    let comparison = repository.tree_index_status(
        tree.as_ref(),
        index,
        None,
        gix::status::tree_index::TrackRenames::Disabled,
        |change, _, _| {
            let result = append_tree_index_change(change, limits, by_path);
            match result {
                Ok(()) => Ok::<_, Infallible>(std::ops::ControlFlow::Continue(())),
                Err(error) => {
                    callback_error = Some(error);
                    Ok(std::ops::ControlFlow::Break(()))
                }
            }
        },
    );
    if let Some(error) = callback_error {
        return Err(error);
    }
    comparison.map_err(|error| backend("cannot compare HEAD tree with index", error))?;
    Ok(())
}

fn append_tree_index_change(
    change: gix::diff::index::ChangeRef<'_, '_>,
    limits: &GitLimits,
    by_path: &mut BTreeMap<RepoPath, RawStatus>,
) -> Result<(), GitError> {
    use gix::diff::index::ChangeRef;
    let (location, state) = match change {
        ChangeRef::Addition { location, .. } => (location, StatusState::Added),
        ChangeRef::Deletion { location, .. } => (location, StatusState::Removed),
        ChangeRef::Modification {
            location,
            previous_entry_mode,
            entry_mode,
            ..
        } => (
            location,
            if previous_entry_mode
                .to_tree_entry_mode()
                .map(|mode| mode.kind())
                == entry_mode.to_tree_entry_mode().map(|mode| mode.kind())
            {
                StatusState::Modified
            } else {
                StatusState::TypeChanged
            },
        ),
        ChangeRef::Rewrite { .. } => {
            return Err(GitError::new(
                ErrorKind::Backend,
                Phase::Status,
                "tree/index rewrite emitted while rename tracking was disabled",
            ));
        }
    };
    let path = parse_status_path(&location, limits)?;
    let raw = entry_for_path(by_path, path, limits)?;
    merge_state(&mut raw.index, state)
}

#[derive(Clone)]
struct IgnoreSubmodules;

impl gix::status::plumbing::index_as_worktree::traits::SubmoduleStatus for IgnoreSubmodules {
    type Output = ();
    type Error = Infallible;

    fn status(
        &mut self,
        _entry: &gix::index::Entry,
        _rela_path: &gix::bstr::BStr,
    ) -> Result<Option<Self::Output>, Self::Error> {
        Ok(None)
    }
}

fn append_index_worktree(
    repository: &gix::Repository,
    index: &gix::index::State,
    limits: &GitLimits,
    by_path: &mut BTreeMap<RepoPath, RawStatus>,
) -> Result<(), GitError> {
    let interrupt = AtomicBool::new(false);
    let mut collector = IndexWorktreeCollector {
        by_path,
        limits,
        interrupt: &interrupt,
        error: None,
    };
    let comparison = repository.index_worktree_status(
        index,
        std::iter::empty::<&gix::bstr::BStr>(),
        &mut collector,
        gix::status::plumbing::index_as_worktree::traits::FastEq,
        IgnoreSubmodules,
        &mut gix::progress::Discard,
        &interrupt,
        gix::status::index_worktree::Options {
            sorting: None,
            dirwalk_options: None,
            rewrites: None,
            thread_limit: Some(1),
        },
    );
    if let Some(error) = collector.error.take() {
        return Err(error);
    }
    comparison.map_err(|error| backend("cannot compare index with worktree", error))?;
    Ok(())
}

struct IndexWorktreeCollector<'a> {
    by_path: &'a mut BTreeMap<RepoPath, RawStatus>,
    limits: &'a GitLimits,
    interrupt: &'a AtomicBool,
    error: Option<GitError>,
}

impl<'index> gix::status::plumbing::index_as_worktree_with_renames::VisitEntry<'index>
    for IndexWorktreeCollector<'_>
{
    type ContentChange = ();
    type SubmoduleStatus = ();

    fn visit_entry(
        &mut self,
        change: gix::status::plumbing::index_as_worktree_with_renames::Entry<
            'index,
            Self::ContentChange,
            Self::SubmoduleStatus,
        >,
    ) {
        if self.error.is_some() {
            return;
        }
        if let Err(error) = append_index_worktree_change(change, self.limits, self.by_path) {
            self.error = Some(error);
            self.interrupt.store(true, Ordering::Relaxed);
        }
    }
}

fn append_index_worktree_change(
    change: gix::status::plumbing::index_as_worktree_with_renames::Entry<'_, (), ()>,
    limits: &GitLimits,
    by_path: &mut BTreeMap<RepoPath, RawStatus>,
) -> Result<(), GitError> {
    let Some(summary) = change.summary() else {
        // Gitoxide reports metadata refresh opportunities as non-changes. The
        // passive kernel intentionally neither records nor writes them back.
        return Ok(());
    };
    let path = parse_status_path(change.destination_rela_path(), limits)?;
    let raw = entry_for_path(by_path, path, limits)?;
    use gix::status::plumbing::index_as_worktree_with_renames::Summary;
    match summary {
        Summary::IntentToAdd => {
            merge_state(&mut raw.index, StatusState::IntentToAdd)?;
            merge_state(&mut raw.worktree, StatusState::Added)
        }
        Summary::Removed => merge_state(&mut raw.worktree, StatusState::Removed),
        Summary::Modified => merge_state(&mut raw.worktree, StatusState::Modified),
        Summary::TypeChange => merge_state(&mut raw.worktree, StatusState::TypeChanged),
        Summary::Conflict => {
            merge_state(&mut raw.index, StatusState::Conflict)?;
            merge_state(&mut raw.worktree, StatusState::Conflict)
        }
        Summary::Added | Summary::Renamed | Summary::Copied => Err(GitError::new(
            ErrorKind::Backend,
            Phase::Status,
            "unexpected index/worktree status without a directory walk",
        )),
    }
}

struct UntrackedCollector {
    paths: Vec<BString>,
    error: Option<GitError>,
    limit: usize,
}

impl gix::dir::walk::Delegate for UntrackedCollector {
    fn emit(
        &mut self,
        entry: gix::dir::EntryRef<'_>,
        _collapsed_directory_status: Option<gix::dir::entry::Status>,
    ) -> gix::dir::walk::Action {
        if entry.status != gix::dir::entry::Status::Untracked {
            return std::ops::ControlFlow::Continue(());
        }
        if !matches!(
            entry.disk_kind,
            Some(gix::dir::entry::Kind::File | gix::dir::entry::Kind::Symlink)
        ) {
            self.error = Some(GitError::new(
                ErrorKind::Unsupported,
                Phase::Status,
                "untracked entry is not a regular file or symbolic link; nested repositories are not traversed",
            ));
            return std::ops::ControlFlow::Break(());
        }
        if self.paths.len() == self.limit {
            self.error = Some(GitError::new(
                ErrorKind::ResourceLimit,
                Phase::Status,
                "untracked entry count exceeds available max_status_entries",
            ));
            return std::ops::ControlFlow::Break(());
        }
        self.paths.push(entry.rela_path.into_owned());
        std::ops::ControlFlow::Continue(())
    }
}

fn append_untracked(
    repository: &gix::Repository,
    index: &gix::index::State,
    limits: &GitLimits,
    by_path: &mut BTreeMap<RepoPath, RawStatus>,
) -> Result<(), GitError> {
    let mut collector = UntrackedCollector {
        paths: Vec::new(),
        error: None,
        limit: limits.max_status_entries().saturating_sub(by_path.len()),
    };
    let options = repository
        .dirwalk_options()
        .map_err(|error| backend("cannot configure untracked-file walk", error))?
        .emit_untracked(gix::dir::walk::EmissionMode::Matching)
        .emit_ignored(None)
        .emit_tracked(false)
        .emit_empty_directories(false)
        .recurse_repositories(false);
    repository
        .dirwalk(
            index,
            std::iter::empty::<&gix::bstr::BStr>(),
            &AtomicBool::new(false),
            options,
            &mut collector,
        )
        .map_err(|error| backend("cannot walk untracked files", error))?;
    if let Some(error) = collector.error {
        return Err(error);
    }
    for path in collector.paths {
        let path = parse_status_path(path.as_bstr(), limits)?;
        let raw = entry_for_path(by_path, path, limits)?;
        merge_state(&mut raw.worktree, StatusState::Added)?;
    }
    Ok(())
}

fn parse_status_path(path: &gix::bstr::BStr, limits: &GitLimits) -> Result<RepoPath, GitError> {
    let path = path.to_str().map_err(|_| {
        GitError::new(
            ErrorKind::Unsupported,
            Phase::Status,
            "Git status contains a non-UTF-8 path",
        )
    })?;
    if path.len() > limits.max_path_bytes() {
        return Err(GitError::new(
            ErrorKind::ResourceLimit,
            Phase::Status,
            "status path exceeds max_path_bytes",
        ));
    }
    RepoPath::parse(path.to_owned())
        .map_err(|message| GitError::new(ErrorKind::Unsupported, Phase::Status, message))
}

fn entry_for_path<'a>(
    by_path: &'a mut BTreeMap<RepoPath, RawStatus>,
    path: RepoPath,
    limits: &GitLimits,
) -> Result<&'a mut RawStatus, GitError> {
    if !by_path.contains_key(&path) && by_path.len() == limits.max_status_entries() {
        return Err(GitError::new(
            ErrorKind::ResourceLimit,
            Phase::Status,
            "status entry count exceeds max_status_entries",
        ));
    }
    Ok(by_path.entry(path).or_default())
}

fn merge_state(slot: &mut Option<StatusState>, state: StatusState) -> Result<(), GitError> {
    match slot {
        None => {
            *slot = Some(state);
            Ok(())
        }
        Some(current) if *current == state => Ok(()),
        Some(current)
            if matches!(
                (*current, state),
                (StatusState::Added, StatusState::IntentToAdd)
                    | (StatusState::IntentToAdd, StatusState::Added)
            ) =>
        {
            *current = StatusState::IntentToAdd;
            Ok(())
        }
        Some(_) => Err(GitError::new(
            ErrorKind::Backend,
            Phase::Status,
            "Git status emitted contradictory states for one path and plane",
        )),
    }
}

fn fingerprint_index(
    index: &gix::index::State,
    path: &RepoPath,
    state: StatusState,
) -> Result<EvidenceDigest, GitError> {
    use gix::index::entry::Stage;

    let path_bytes = path.as_str().as_bytes().as_bstr();
    let unconflicted = index.entry_by_path_and_stage(path_bytes, Stage::Unconflicted);
    let conflict_entries = [Stage::Base, Stage::Ours, Stage::Theirs]
        .into_iter()
        .filter_map(|stage| {
            index
                .entry_by_path_and_stage(path_bytes, stage)
                .map(|entry| (stage, entry))
        })
        .collect::<Vec<_>>();
    let mut frame = Vec::with_capacity(256);
    digest_part(&mut frame, b"pisct-git:index-entry:v1");
    digest_part(&mut frame, path.as_str().as_bytes());
    digest_part(&mut frame, &[index_state_code(state)]);
    match state {
        StatusState::Removed => {
            if unconflicted.is_some() || !conflict_entries.is_empty() {
                return Err(index_evidence_error(
                    "staged deletion still has matching index records",
                ));
            }
            digest_part(&mut frame, b"deleted");
        }
        StatusState::Conflict => {
            if unconflicted.is_some() || conflict_entries.len() < 2 {
                return Err(index_evidence_error(
                    "conflict status lacks canonical staged index records",
                ));
            }
            for (stage, entry) in conflict_entries {
                append_index_record(&mut frame, stage as u32, entry, false)?;
            }
        }
        StatusState::IntentToAdd => {
            if !conflict_entries.is_empty() {
                return Err(index_evidence_error(
                    "intent-to-add has conflicting staged index records",
                ));
            }
            let entry = unconflicted
                .ok_or_else(|| index_evidence_error("intent-to-add lacks its index record"))?;
            if !entry
                .flags
                .contains(gix::index::entry::Flags::INTENT_TO_ADD)
            {
                return Err(index_evidence_error(
                    "intent-to-add status lacks the matching index flag",
                ));
            }
            append_index_record(&mut frame, Stage::Unconflicted as u32, entry, true)?;
        }
        StatusState::Added | StatusState::Modified | StatusState::TypeChanged => {
            if !conflict_entries.is_empty() {
                return Err(index_evidence_error(
                    "unconflicted status has conflicting staged index records",
                ));
            }
            let entry = unconflicted
                .ok_or_else(|| index_evidence_error("status lacks its index record"))?;
            append_index_record(&mut frame, Stage::Unconflicted as u32, entry, false)?;
        }
    }
    Ok(EvidenceDigest::from_bytes(&frame))
}

fn append_index_record(
    frame: &mut Vec<u8>,
    stage: u32,
    entry: &gix::index::Entry,
    intent_to_add: bool,
) -> Result<(), GitError> {
    digest_part(frame, &stage.to_be_bytes());
    digest_part(frame, &entry.mode.bits().to_be_bytes());
    let semantic_flags = entry.flags
        & (gix::index::entry::Flags::EXTENDED
            | gix::index::entry::Flags::ASSUME_VALID
            | gix::index::entry::Flags::INTENT_TO_ADD
            | gix::index::entry::Flags::SKIP_WORKTREE);
    digest_part(frame, &semantic_flags.bits().to_be_bytes());
    if intent_to_add {
        digest_part(frame, b"intent-to-add");
        if !entry.id.is_null() {
            digest_part(frame, entry.id.as_slice());
        }
    } else {
        if entry.id.is_null() {
            return Err(index_evidence_error(
                "index record has a null object ID outside intent-to-add",
            ));
        }
        digest_part(frame, entry.id.as_slice());
    }
    Ok(())
}

fn digest_part(frame: &mut Vec<u8>, bytes: &[u8]) {
    frame.extend_from_slice(&u64::try_from(bytes.len()).unwrap_or(u64::MAX).to_be_bytes());
    frame.extend_from_slice(bytes);
}

const fn index_state_code(state: StatusState) -> u8 {
    match state {
        StatusState::Added => 1,
        StatusState::Modified => 2,
        StatusState::Removed => 3,
        StatusState::TypeChanged => 4,
        StatusState::Conflict => 5,
        StatusState::IntentToAdd => 6,
    }
}

fn index_evidence_error(message: &str) -> GitError {
    GitError::new(ErrorKind::Backend, Phase::Status, message)
}

fn fingerprint(
    worktree: &Path,
    path: &RepoPath,
    limits: &GitLimits,
    total_hashed: &mut u64,
) -> Result<EvidenceDigest, GitError> {
    let (absolute, metadata) = match checked_status_path(worktree, path)? {
        Some(value) => value,
        None => return Ok(EvidenceDigest::from_bytes(b"pisct-git:worktree:missing:v1")),
    };
    if metadata.file_type().is_symlink() {
        let target = fs::read_link(&absolute).map_err(|error| {
            crate::backend::io(
                Phase::Status,
                &absolute,
                "cannot read status symlink",
                error,
            )
        })?;
        let target = target.to_str().ok_or_else(|| {
            GitError::at_path(
                ErrorKind::Unsupported,
                Phase::Status,
                &absolute,
                "status symlink target is not UTF-8",
            )
        })?;
        if target.len() > limits.max_path_bytes() {
            return Err(GitError::at_path(
                ErrorKind::ResourceLimit,
                Phase::Status,
                &absolute,
                "status symlink target exceeds max_path_bytes",
            ));
        }
        account_bytes(
            u64::try_from(target.len()).unwrap_or(u64::MAX),
            limits,
            total_hashed,
        )?;
        let mut frame = Vec::with_capacity(target.len() + 32);
        frame.extend_from_slice(b"pisct-git:worktree:symlink:v1\0");
        frame.extend_from_slice(target.as_bytes());
        return Ok(EvidenceDigest::from_bytes(&frame));
    }
    if metadata.is_file() {
        let mut verified = open_verified_status_file(&absolute, &metadata)?;
        let file_length = verified.metadata.len();
        let mode_marker = regular_file_mode_marker(&verified.metadata);
        if file_length > limits.max_status_file_bytes() {
            return Err(GitError::at_path(
                ErrorKind::ResourceLimit,
                Phase::Status,
                &absolute,
                "status file exceeds max_status_file_bytes",
            ));
        }
        account_bytes(file_length, limits, total_hashed)?;
        let mut hasher = gix::hash::hasher(gix::hash::Kind::Sha256);
        hasher.update(b"pisct-git:worktree:file:v2\0");
        hasher.update(mode_marker);
        let mut remaining = file_length;
        let mut buffer = [0_u8; 64 * 1024];
        while remaining > 0 {
            let request =
                usize::try_from(remaining.min(buffer.len() as u64)).unwrap_or(buffer.len());
            let read = verified
                .file
                .read(&mut buffer[..request])
                .map_err(|error| {
                    crate::backend::io(Phase::Status, &absolute, "cannot read status file", error)
                })?;
            if read == 0 {
                return Err(GitError::at_path(
                    ErrorKind::Unstable,
                    Phase::Status,
                    &absolute,
                    "status file changed while it was fingerprinted",
                ));
            }
            hasher.update(&buffer[..read]);
            remaining -= u64::try_from(read).unwrap_or(u64::MAX);
        }
        let mut extra = [0_u8; 1];
        if verified.file.read(&mut extra).map_err(|error| {
            crate::backend::io(Phase::Status, &absolute, "cannot finish status file", error)
        })? != 0
        {
            return Err(GitError::at_path(
                ErrorKind::Unstable,
                Phase::Status,
                &absolute,
                "status file grew while it was fingerprinted",
            ));
        }
        verified.verify_path(&absolute)?;
        let digest = hasher
            .try_finalize()
            .expect("SHA-256 hashing is infallible");
        return EvidenceDigest::parse(digest.to_string())
            .map_err(|message| GitError::new(ErrorKind::Backend, Phase::Status, message));
    }
    Err(GitError::at_path(
        ErrorKind::Unsupported,
        Phase::Status,
        absolute,
        "status path is not a regular file or symbolic link",
    ))
}

#[derive(Debug)]
struct VerifiedStatusFile {
    file: fs::File,
    metadata: fs::Metadata,
    canonical_path: PathBuf,
}

impl VerifiedStatusFile {
    fn verify_path(&self, path: &Path) -> Result<(), GitError> {
        let handle_metadata = self.file.metadata().map_err(|error| {
            crate::backend::io(
                Phase::Status,
                path,
                "cannot re-inspect opened status file",
                error,
            )
        })?;
        let path_metadata = fs::symlink_metadata(path).map_err(|error| {
            unstable_status_path(
                path,
                format!("status file path changed while it was fingerprinted: {error}"),
            )
        })?;
        let canonical_path = fs::canonicalize(path).map_err(|error| {
            unstable_status_path(
                path,
                format!("status file path changed while it was fingerprinted: {error}"),
            )
        })?;
        if canonical_path != self.canonical_path
            || canonical_path != path
            || !same_regular_file_observation(&self.metadata, &handle_metadata)
            || !same_regular_file_observation(&self.metadata, &path_metadata)
        {
            return Err(unstable_status_path(
                path,
                "status file identity or containment changed while it was fingerprinted",
            ));
        }
        Ok(())
    }
}

fn open_verified_status_file(
    path: &Path,
    expected: &fs::Metadata,
) -> Result<VerifiedStatusFile, GitError> {
    open_verified_status_file_with(path, expected, || {})
}

fn open_verified_status_file_with(
    path: &Path,
    expected: &fs::Metadata,
    before_open: impl FnOnce(),
) -> Result<VerifiedStatusFile, GitError> {
    let canonical_path = fs::canonicalize(path).map_err(|error| {
        unstable_status_path(
            path,
            format!("cannot establish status file containment before opening: {error}"),
        )
    })?;
    if canonical_path != path {
        return Err(unstable_status_path(
            path,
            "status file path contains or became a symbolic link before opening",
        ));
    }
    before_open();
    let file = gix::features::fs::open_options_no_follow()
        .read(true)
        .open(path)
        .map_err(|error| {
            let current = fs::symlink_metadata(path).ok();
            if current
                .as_ref()
                .is_some_and(|metadata| same_regular_file_observation(expected, metadata))
            {
                crate::backend::io(Phase::Status, path, "cannot open status file", error)
            } else {
                unstable_status_path(
                    path,
                    format!("status file path changed before it could be opened: {error}"),
                )
            }
        })?;
    let metadata = file.metadata().map_err(|error| {
        crate::backend::io(
            Phase::Status,
            path,
            "cannot inspect opened status file",
            error,
        )
    })?;
    if !same_regular_file_observation(expected, &metadata) {
        return Err(unstable_status_path(
            path,
            "status file identity changed before it could be read",
        ));
    }
    let verified = VerifiedStatusFile {
        file,
        metadata,
        canonical_path,
    };
    verified.verify_path(path)?;
    Ok(verified)
}

fn same_regular_file_observation(first: &fs::Metadata, second: &fs::Metadata) -> bool {
    first.is_file()
        && second.is_file()
        && first.len() == second.len()
        && regular_file_mode_marker(first) == regular_file_mode_marker(second)
        && same_file_identity(first, second)
}

#[cfg(unix)]
fn same_file_identity(first: &fs::Metadata, second: &fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    first.dev() == second.dev() && first.ino() == second.ino()
}

#[cfg(windows)]
fn same_file_identity(first: &fs::Metadata, second: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    first.volume_serial_number().is_some()
        && first.volume_serial_number() == second.volume_serial_number()
        && first.file_index().is_some()
        && first.file_index() == second.file_index()
}

#[cfg(not(any(unix, windows)))]
fn same_file_identity(_first: &fs::Metadata, _second: &fs::Metadata) -> bool {
    false
}

fn unstable_status_path(path: &Path, message: impl Into<String>) -> GitError {
    GitError::at_path(ErrorKind::Unstable, Phase::Status, path, message)
}

#[cfg(unix)]
fn regular_file_mode_marker(metadata: &fs::Metadata) -> &'static [u8] {
    use std::os::unix::fs::PermissionsExt;
    if metadata.permissions().mode() & 0o111 == 0 {
        b"regular"
    } else {
        b"executable"
    }
}

#[cfg(not(unix))]
fn regular_file_mode_marker(_metadata: &fs::Metadata) -> &'static [u8] {
    b"regular"
}

fn checked_status_path(
    worktree: &Path,
    path: &RepoPath,
) -> Result<Option<(PathBuf, fs::Metadata)>, GitError> {
    let mut current = worktree.to_path_buf();
    let mut components = path.as_str().split('/').peekable();
    while let Some(component) = components.next() {
        current.push(component);
        let metadata = match fs::symlink_metadata(&current) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => {
                return Err(crate::backend::io(
                    Phase::Status,
                    &current,
                    "cannot inspect status path component",
                    error,
                ));
            }
        };
        let is_final = components.peek().is_none();
        if is_final {
            return Ok(Some((current, metadata)));
        }
        if metadata.file_type().is_symlink() {
            return Err(GitError::at_path(
                ErrorKind::Unsupported,
                Phase::Status,
                &current,
                "status path has an intermediate symbolic link or reparse point",
            ));
        }
        if !metadata.is_dir() {
            return Ok(None);
        }
    }
    Err(GitError::new(
        ErrorKind::Backend,
        Phase::Status,
        "validated repository path had no components",
    ))
}

fn account_bytes(bytes: u64, limits: &GitLimits, total: &mut u64) -> Result<(), GitError> {
    *total = total.checked_add(bytes).ok_or_else(|| {
        GitError::new(
            ErrorKind::ResourceLimit,
            Phase::Status,
            "status byte accounting overflowed",
        )
    })?;
    if *total > limits.max_total_status_bytes() {
        return Err(GitError::new(
            ErrorKind::ResourceLimit,
            Phase::Status,
            "status bytes exceed max_total_status_bytes",
        ));
    }
    Ok(())
}

fn backend(context: &str, error: impl std::fmt::Display) -> GitError {
    crate::backend::backend(Phase::Status, context, error)
}

#[cfg(all(test, unix))]
mod tests {
    use std::{
        fs,
        os::unix::fs::symlink,
        path::{Path, PathBuf},
        sync::atomic::{AtomicU64, Ordering},
    };

    use super::*;

    static NEXT_SANDBOX: AtomicU64 = AtomicU64::new(1);

    struct Sandbox(PathBuf);

    impl Sandbox {
        fn new(label: &str) -> Self {
            let serial = NEXT_SANDBOX.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "pisct-git-status-{label}-{}-{serial}",
                std::process::id()
            ));
            fs::create_dir(&path).expect("create status sandbox");
            Self(fs::canonicalize(path).expect("canonical status sandbox"))
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Sandbox {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn final_symlink_swap_is_rejected_before_contents_are_read() {
        let sandbox = Sandbox::new("final-swap");
        let worktree = sandbox.path().join("worktree");
        let outside = sandbox.path().join("outside");
        fs::create_dir(&worktree).expect("worktree");
        fs::create_dir(&outside).expect("outside");
        let path = worktree.join("value");
        let held = worktree.join("held");
        let outside_file = outside.join("value");
        fs::write(&path, b"safe").expect("safe file");
        fs::write(&outside_file, b"evil").expect("outside file");
        let expected = fs::symlink_metadata(&path).expect("expected metadata");

        let error = open_verified_status_file_with(&path, &expected, || {
            fs::rename(&path, &held).expect("hold safe file");
            symlink(&outside_file, &path).expect("swap final path");
        })
        .expect_err("final symlink swap must fail");
        assert_eq!(error.kind(), ErrorKind::Unstable);
    }

    #[test]
    fn ancestor_symlink_swap_is_rejected_before_contents_are_read() {
        let sandbox = Sandbox::new("ancestor-swap");
        let worktree = sandbox.path().join("worktree");
        let directory = worktree.join("directory");
        let held = worktree.join("held-directory");
        let outside = sandbox.path().join("outside");
        fs::create_dir_all(&directory).expect("worktree directory");
        fs::create_dir(&outside).expect("outside directory");
        let path = directory.join("value");
        fs::write(&path, b"safe").expect("safe file");
        fs::write(outside.join("value"), b"evil").expect("outside file");
        let expected = fs::symlink_metadata(&path).expect("expected metadata");

        let error = open_verified_status_file_with(&path, &expected, || {
            fs::rename(&directory, &held).expect("hold safe directory");
            symlink(&outside, &directory).expect("swap ancestor directory");
        })
        .expect_err("ancestor symlink swap must fail");
        assert_eq!(error.kind(), ErrorKind::Unstable);
    }
}
