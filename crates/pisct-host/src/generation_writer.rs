//! Synchronous, constrained replacement of one generator-owned Markdown file.
//!
//! Directory and repository identity checks are optimistic observations of a
//! trusted local filesystem, not a hostile concurrent-filesystem sandbox. Unix
//! temporary creation, replacement, and cleanup remain anchored to one held
//! directory descriptor. No process, Git mutation, or asynchronous task is used.

use std::{
    error::Error,
    fmt,
    fs::{self, File, Metadata},
    io::{self, Read, Seek, Write},
    path::{Component, Path, PathBuf},
};

mod temporary;

use temporary::OwnedTemporary;

/// Whether deterministic output changed the selected generated file.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum WriteOutcome {
    Written,
    Unchanged,
}

/// Failure classification at the repository-writing boundary.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum WriteErrorKind {
    UnsafePath,
    Io,
    OutcomeUnknown,
    CleanupUnknown,
}

/// Retains the original operating-system failure without exposing a native root.
#[derive(Debug)]
pub(crate) struct WriteError {
    kind: WriteErrorKind,
    message: &'static str,
    source: Option<io::Error>,
    cleanup: Option<CleanupFailure>,
    replacement_uncertain: bool,
}

#[derive(Debug)]
struct CleanupFailure {
    relative: PathBuf,
    source: io::Error,
}

impl WriteError {
    pub(crate) const fn kind(&self) -> WriteErrorKind {
        self.kind
    }

    fn unsafe_path(message: &'static str) -> Self {
        Self {
            kind: WriteErrorKind::UnsafePath,
            message,
            source: None,
            cleanup: None,
            replacement_uncertain: false,
        }
    }

    fn io(message: &'static str, source: io::Error) -> Self {
        Self {
            kind: WriteErrorKind::Io,
            message,
            source: Some(source),
            cleanup: None,
            replacement_uncertain: false,
        }
    }

    fn after_replacement(mut self) -> Self {
        self.replacement_uncertain = true;
        if self.cleanup.is_none() {
            self.kind = WriteErrorKind::OutcomeUnknown;
        }
        self
    }

    fn cleanup_failed(mut self, relative: PathBuf, source: io::Error) -> Self {
        self.kind = WriteErrorKind::CleanupUnknown;
        self.cleanup = Some(CleanupFailure { relative, source });
        self
    }
}

impl fmt::Display for WriteError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.message)?;
        if let Some(cleanup) = &self.cleanup {
            write!(
                formatter,
                "; owned temporary cleanup could not be confirmed for {}",
                cleanup.relative.display()
            )?;
            if self.replacement_uncertain {
                formatter.write_str("; generated-document replacement is also uncertain")?;
            }
        }
        Ok(())
    }
}

impl Error for WriteError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.source
            .as_ref()
            .or_else(|| self.cleanup.as_ref().map(|failure| &failure.source))
            .map(|error| error as &dyn Error)
    }
}

pub(crate) fn write_generated(
    root: &Path,
    relative: &Path,
    bytes: &[u8],
) -> Result<WriteOutcome, WriteError> {
    write_with_hook(root, relative, bytes, |_| Ok(()))
}

/// Checkpoints stay private to the synchronous algorithm; tests may inject
/// failures without a production-visible filesystem trait or global state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum WritePoint {
    BeforeReplacement,
    AfterReplacement,
}

fn write_with_hook(
    root: &Path,
    relative: &Path,
    bytes: &[u8],
    mut hook: impl FnMut(WritePoint) -> io::Result<()>,
) -> Result<WriteOutcome, WriteError> {
    let (workspace, file_name) = validate_destination(relative)?;
    let mut guard = DirectoryGuard::capture_root(root)?;
    let parent = guard.prepare_destination(root, workspace)?;
    let destination = parent.join(file_name);
    let (previous, identical) = inspect_existing(&destination, bytes)?;
    guard.recheck()?;
    check_destination(&destination, previous.as_ref())?;
    if identical {
        return Ok(WriteOutcome::Unchanged);
    }

    let mut temporary = OwnedTemporary::create(&parent)?;
    let mut prepare = || -> Result<FileStamp, WriteError> {
        guard.recheck()?;
        temporary.check_identity()?;
        temporary.file_mut().write_all(bytes).map_err(|error| {
            WriteError::io("cannot write generated-document temporary file", error)
        })?;
        temporary.file().sync_all().map_err(|error| {
            WriteError::io("cannot sync generated-document temporary file", error)
        })?;
        let completed = FileStamp::capture(&temporary.file().metadata().map_err(|error| {
            WriteError::io("cannot inspect completed generated document", error)
        })?)?;
        hook(WritePoint::BeforeReplacement)
            .map_err(|error| WriteError::io("generated-document preparation failed", error))?;
        guard.recheck()?;
        check_destination(&destination, previous.as_ref())?;
        temporary.check_identity()?;
        verify_generated_contents(temporary.file_mut(), bytes, &completed)?;
        temporary.replace(&destination)?;
        Ok(completed)
    };
    let completed_temporary = match prepare() {
        Ok(completed) => completed,
        Err(error) => {
            let location = Path::new("plans").join(workspace).join(temporary.name());
            return Err(match temporary.cleanup() {
                Ok(()) => error,
                Err(cleanup) => error.cleanup_failed(location, cleanup),
            });
        }
    };
    let mut after_replacement = || -> Result<(), WriteError> {
        hook(WritePoint::AfterReplacement)
            .map_err(|error| WriteError::io("generated-document post-write check failed", error))?;
        guard.recheck()?;
        let published_metadata = temporary.file().metadata().map_err(|error| {
            WriteError::io(
                "cannot inspect replaced generated-document descriptor",
                error,
            )
        })?;
        let published_stamp = FileStamp::capture(&published_metadata)?;
        if published_stamp.identity != completed_temporary.identity
            || published_metadata.len() != bytes.len() as u64
        {
            return Err(WriteError::unsafe_path(
                "generated-document descriptor changed during replacement",
            ));
        }
        verify_generated_contents(temporary.file_mut(), bytes, &published_stamp)?;
        guard.recheck()?;
        check_destination(&destination, Some(&published_stamp))?;
        temporary.sync_parent()?;
        Ok(())
    };
    after_replacement().map_err(WriteError::after_replacement)?;
    Ok(WriteOutcome::Written)
}

fn validate_destination(relative: &Path) -> Result<(&str, &str), WriteError> {
    let invalid =
        || WriteError::unsafe_path("generated output must use plans/<workspace>/<project>.md");
    let mut components = relative.components();
    let Some(Component::Normal(plans)) = components.next() else {
        return Err(invalid());
    };
    let Some(Component::Normal(workspace)) = components.next() else {
        return Err(invalid());
    };
    let Some(Component::Normal(file_name)) = components.next() else {
        return Err(invalid());
    };
    if plans != "plans" || components.next().is_some() {
        return Err(invalid());
    }
    let workspace = workspace.to_str().ok_or_else(invalid)?;
    let file_name = file_name.to_str().ok_or_else(invalid)?;
    pisct_core::WorkspaceName::new(workspace).map_err(|_| invalid())?;
    file_name
        .strip_suffix(".md")
        .ok_or_else(invalid)?
        .parse::<pisct_core::ProjectPath>()
        .map_err(|_| invalid())?;
    let canonical = format!("plans/{workspace}/{file_name}");
    if relative.as_os_str() != Path::new(&canonical).as_os_str() {
        return Err(invalid());
    }
    Ok((workspace, file_name))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct FileIdentity(u64, u64);

impl FileIdentity {
    #[cfg(unix)]
    fn capture(metadata: &Metadata) -> Result<Self, WriteError> {
        use std::os::unix::fs::MetadataExt;

        Ok(Self(metadata.dev(), metadata.ino()))
    }

    #[cfg(windows)]
    fn capture(metadata: &Metadata) -> Result<Self, WriteError> {
        use std::os::windows::fs::MetadataExt;

        Ok(Self(
            metadata
                .volume_serial_number()
                .map(u64::from)
                .ok_or_else(|| {
                    WriteError::unsafe_path("generated output filesystem identity is unavailable")
                })?,
            metadata.file_index().ok_or_else(|| {
                WriteError::unsafe_path("generated output file identity is unavailable")
            })?,
        ))
    }

    #[cfg(not(any(unix, windows)))]
    fn capture(_metadata: &Metadata) -> Result<Self, WriteError> {
        Err(WriteError::unsafe_path(
            "generated output filesystem validation is unsupported on this platform",
        ))
    }
}

struct FileStamp {
    identity: FileIdentity,
    length: u64,
    modified: std::time::SystemTime,
    #[cfg(unix)]
    changed: (i64, i64),
}

impl FileStamp {
    fn capture(metadata: &Metadata) -> Result<Self, WriteError> {
        require_regular_file(metadata)?;
        Ok(Self {
            identity: FileIdentity::capture(metadata)?,
            length: metadata.len(),
            modified: metadata.modified().map_err(|error| {
                WriteError::io("cannot inspect generated-document modification time", error)
            })?,
            #[cfg(unix)]
            changed: {
                use std::os::unix::fs::MetadataExt;

                (metadata.ctime(), metadata.ctime_nsec())
            },
        })
    }

    fn matches(&self, metadata: &Metadata) -> Result<bool, WriteError> {
        let current = Self::capture(metadata)?;
        #[cfg(unix)]
        if self.changed != current.changed {
            return Ok(false);
        }
        Ok(self.identity == current.identity
            && self.length == current.length
            && self.modified == current.modified)
    }
}

struct DirectoryGuard {
    ancestors: Vec<(PathBuf, FileIdentity)>,
    destination_directories: Vec<PathBuf>,
    repository_marker: (PathBuf, FileIdentity),
}

impl DirectoryGuard {
    fn capture_root(root: &Path) -> Result<Self, WriteError> {
        if !root.is_absolute() {
            return Err(WriteError::unsafe_path(
                "registered generated-document repository root must be absolute",
            ));
        }
        let mut current = PathBuf::new();
        let mut ancestors = Vec::new();
        for component in root.components() {
            match component {
                Component::ParentDir | Component::CurDir => {
                    return Err(WriteError::unsafe_path(
                        "registered generated-document repository root must be canonical",
                    ));
                }
                Component::Normal(name)
                    if name
                        .to_str()
                        .is_some_and(|name| name.eq_ignore_ascii_case(".git")) =>
                {
                    return Err(WriteError::unsafe_path(
                        "generated output cannot enter Git administration",
                    ));
                }
                _ => {}
            }
            current.push(component.as_os_str());
            if matches!(component, Component::Prefix(_)) {
                continue;
            }
            let metadata = inspect(&current)?;
            require_directory(&metadata)?;
            ancestors.push((current.clone(), FileIdentity::capture(&metadata)?));
        }
        if root.canonicalize().map_err(|error| {
            WriteError::io(
                "cannot resolve registered generated-document repository root",
                error,
            )
        })? != root
        {
            return Err(WriteError::unsafe_path(
                "registered generated-document repository root changed or is noncanonical",
            ));
        }
        let marker = root.join(".git");
        let marker_metadata = inspect(&marker)?;
        require_repository_marker(&marker_metadata)?;
        Ok(Self {
            ancestors,
            destination_directories: Vec::new(),
            repository_marker: (marker, FileIdentity::capture(&marker_metadata)?),
        })
    }

    fn prepare_destination(&mut self, root: &Path, workspace: &str) -> Result<PathBuf, WriteError> {
        let mut directory = root.to_path_buf();
        for name in ["plans", workspace] {
            self.recheck()?;
            directory.push(name);
            if optional_metadata(&directory)?.is_none() {
                match fs::create_dir(&directory) {
                    Ok(()) => {}
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                    Err(error) => {
                        return Err(WriteError::io(
                            "cannot create generated-document directory",
                            error,
                        ));
                    }
                }
            }
            let metadata = inspect(&directory)?;
            require_directory(&metadata)?;
            reject_nested_repository(&directory)?;
            self.ancestors
                .push((directory.clone(), FileIdentity::capture(&metadata)?));
            self.destination_directories.push(directory.clone());
        }
        self.recheck()?;
        Ok(directory)
    }

    fn recheck(&self) -> Result<(), WriteError> {
        for (path, previous) in &self.ancestors {
            let metadata = inspect(path)?;
            require_directory(&metadata)?;
            if FileIdentity::capture(&metadata)? != *previous {
                return Err(WriteError::unsafe_path(
                    "generated-document directory identity changed",
                ));
            }
        }
        let marker = inspect(&self.repository_marker.0)?;
        require_repository_marker(&marker)?;
        if FileIdentity::capture(&marker)? != self.repository_marker.1 {
            return Err(WriteError::unsafe_path(
                "registered generated-document repository marker changed",
            ));
        }
        for path in &self.destination_directories {
            reject_nested_repository(path)?;
        }
        Ok(())
    }
}

fn inspect(path: &Path) -> Result<Metadata, WriteError> {
    fs::symlink_metadata(path)
        .map_err(|error| WriteError::io("cannot inspect generated-document filesystem path", error))
}

fn optional_metadata(path: &Path) -> Result<Option<Metadata>, WriteError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(WriteError::io(
            "cannot inspect generated-document filesystem path",
            error,
        )),
    }
}

fn reject_redirection(metadata: &Metadata) -> Result<(), WriteError> {
    if metadata.file_type().is_symlink() {
        return Err(WriteError::unsafe_path(
            "generated output cannot follow symbolic links",
        ));
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;

        if metadata.file_attributes() & 0x400 != 0 {
            return Err(WriteError::unsafe_path(
                "generated output cannot follow reparse points",
            ));
        }
    }
    Ok(())
}

fn require_directory(metadata: &Metadata) -> Result<(), WriteError> {
    reject_redirection(metadata)?;
    if !metadata.is_dir() {
        return Err(WriteError::unsafe_path(
            "generated output parent must be a regular directory",
        ));
    }
    Ok(())
}

fn require_repository_marker(metadata: &Metadata) -> Result<(), WriteError> {
    reject_redirection(metadata)?;
    if !metadata.is_dir() && !metadata.is_file() {
        return Err(WriteError::unsafe_path(
            "registered repository marker must be a regular file or directory",
        ));
    }
    Ok(())
}

fn require_regular_file(metadata: &Metadata) -> Result<(), WriteError> {
    reject_redirection(metadata)?;
    if !metadata.is_file() {
        return Err(WriteError::unsafe_path(
            "generated document must be a regular file",
        ));
    }
    #[cfg(unix)]
    let single_link = {
        use std::os::unix::fs::MetadataExt;

        metadata.nlink() == 1
    };
    #[cfg(windows)]
    let single_link = {
        use std::os::windows::fs::MetadataExt;

        metadata.number_of_links() == Some(1)
    };
    #[cfg(not(any(unix, windows)))]
    let single_link = false;
    if !single_link {
        return Err(WriteError::unsafe_path(
            "generated document must have exactly one hard link",
        ));
    }
    Ok(())
}

fn reject_nested_repository(directory: &Path) -> Result<(), WriteError> {
    if optional_metadata(&directory.join(".git"))?.is_some() {
        return Err(WriteError::unsafe_path(
            "generated output cannot cross a nested repository",
        ));
    }
    Ok(())
}

fn check_destination(path: &Path, expected: Option<&FileStamp>) -> Result<(), WriteError> {
    match (optional_metadata(path)?, expected) {
        (None, None) => Ok(()),
        (Some(metadata), Some(expected)) if expected.matches(&metadata)? => Ok(()),
        _ => Err(WriteError::unsafe_path(
            "generated-document filesystem identity or contents changed",
        )),
    }
}

fn inspect_existing(path: &Path, bytes: &[u8]) -> Result<(Option<FileStamp>, bool), WriteError> {
    let Some(metadata) = optional_metadata(path)? else {
        return Ok((None, false));
    };
    let previous = FileStamp::capture(&metadata)?;
    if metadata.len() != bytes.len() as u64 {
        return Ok((Some(previous), false));
    }
    let mut file = File::open(path)
        .map_err(|error| WriteError::io("cannot read current generated document", error))?;
    if !previous.matches(&file.metadata().map_err(|error| {
        WriteError::io(
            "cannot inspect current generated-document descriptor",
            error,
        )
    })?)? {
        return Err(WriteError::unsafe_path(
            "current generated-document descriptor changed",
        ));
    }
    check_destination(path, Some(&previous))?;
    let identical = streamed_equal(&mut file, bytes)?;
    if !previous.matches(&file.metadata().map_err(|error| {
        WriteError::io(
            "cannot recheck current generated-document descriptor",
            error,
        )
    })?)? {
        return Err(WriteError::unsafe_path(
            "current generated-document contents changed while reading",
        ));
    }
    check_destination(path, Some(&previous))?;
    Ok((Some(previous), identical))
}

fn streamed_equal(file: &mut File, expected: &[u8]) -> Result<bool, WriteError> {
    let mut buffer = [0_u8; 8192];
    let mut offset = 0;
    let mut limited = file.take(expected.len() as u64 + 1);
    loop {
        let count = limited
            .read(&mut buffer)
            .map_err(|error| WriteError::io("cannot compare current generated document", error))?;
        if count == 0 {
            return Ok(offset == expected.len());
        }
        if expected.get(offset..offset + count) != Some(&buffer[..count]) {
            return Ok(false);
        }
        offset += count;
    }
}

fn verify_generated_contents(
    file: &mut File,
    expected: &[u8],
    stamp: &FileStamp,
) -> Result<(), WriteError> {
    let metadata = file.metadata().map_err(|error| {
        WriteError::io(
            "cannot inspect generated-document verification descriptor",
            error,
        )
    })?;
    if !stamp.matches(&metadata)? {
        return Err(WriteError::unsafe_path(
            "generated-document contents changed before verification",
        ));
    }
    file.rewind().map_err(|error| {
        WriteError::io(
            "cannot rewind generated-document verification descriptor",
            error,
        )
    })?;
    if !streamed_equal(file, expected)?
        || !stamp.matches(&file.metadata().map_err(|error| {
            WriteError::io(
                "cannot recheck generated-document verification descriptor",
                error,
            )
        })?)?
    {
        return Err(WriteError::unsafe_path(
            "generated-document contents differ from the rendered output",
        ));
    }
    Ok(())
}

#[cfg(test)]
#[path = "generation_writer/tests.rs"]
mod tests;
