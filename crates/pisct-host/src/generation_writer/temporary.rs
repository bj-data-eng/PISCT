//! Exact temporary-file ownership and native atomic replacement.

use std::{fs::File, io, path::Path};

#[cfg(not(unix))]
use std::fs;

#[cfg(not(unix))]
use super::FileStamp;
use super::{FileIdentity, WriteError, inspect, require_directory};

/// Keeps the selected parent descriptor and exact temporary identity through
/// success, error returns, and unwinding. This is not a general filesystem API.
pub(super) struct OwnedTemporary {
    file: File,
    parent: File,
    name: std::ffi::OsString,
    path: tempfile::TempPath,
    cleanup_required: bool,
}

impl OwnedTemporary {
    pub(super) fn create(parent_path: &Path) -> Result<Self, WriteError> {
        let parent = open_directory(parent_path)?;
        let descriptor = parent.metadata().map_err(|error| {
            WriteError::io("cannot inspect generated-document parent descriptor", error)
        })?;
        let path_metadata = inspect(parent_path)?;
        require_directory(&descriptor)?;
        require_directory(&path_metadata)?;
        if FileIdentity::capture(&descriptor)? != FileIdentity::capture(&path_metadata)? {
            return Err(WriteError::unsafe_path(
                "generated-document parent descriptor changed",
            ));
        }
        let temporary = create_temporary(&parent, parent_path).map_err(|error| {
            WriteError::io("cannot create generated-document temporary file", error)
        })?;
        let (file, mut path) = temporary.into_parts();
        // The descriptor-relative owner handles cleanup. TempPath must never
        // remove an unrelated replacement reached through a renamed parent.
        path.disable_cleanup(true);
        let name = path
            .file_name()
            .expect("tempfile supplied a file name")
            .to_owned();
        Ok(Self {
            file,
            parent,
            name,
            path,
            cleanup_required: true,
        })
    }

    pub(super) fn name(&self) -> &std::ffi::OsStr {
        &self.name
    }

    pub(super) fn file(&self) -> &File {
        &self.file
    }

    pub(super) fn file_mut(&mut self) -> &mut File {
        &mut self.file
    }

    pub(super) fn check_identity(&self) -> Result<(), WriteError> {
        validate_temporary_identity(&self.parent, &self.name, &self.file, &self.path)
            .map_err(|error| WriteError::io("generated-document temporary identity changed", error))
    }

    pub(super) fn replace(&mut self, destination: &Path) -> Result<(), WriteError> {
        replace_temporary(&self.parent, &self.name, &self.path, destination).map_err(|error| {
            WriteError::io("cannot replace generated document atomically", error)
        })?;
        self.cleanup_required = false;
        Ok(())
    }

    pub(super) fn cleanup(&mut self) -> io::Result<()> {
        if !self.cleanup_required {
            return Ok(());
        }
        validate_temporary_identity(&self.parent, &self.name, &self.file, &self.path)?;
        remove_temporary(&self.parent, &self.name, &self.path)?;
        self.cleanup_required = false;
        Ok(())
    }

    pub(super) fn sync_parent(&self) -> Result<(), WriteError> {
        #[cfg(unix)]
        self.parent.sync_all().map_err(|error| {
            WriteError::io("cannot sync generated-document parent directory", error)
        })?;
        Ok(())
    }
}

impl Drop for OwnedTemporary {
    fn drop(&mut self) {
        // Normal error returns report cleanup failure explicitly. Unwinding
        // gets only this identity-checked fallback, never a path-based sweep.
        let _ = self.cleanup();
    }
}

#[cfg(unix)]
fn open_directory(path: &Path) -> Result<File, WriteError> {
    rustix::fs::open(
        path,
        rustix::fs::OFlags::RDONLY
            | rustix::fs::OFlags::DIRECTORY
            | rustix::fs::OFlags::NOFOLLOW
            | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )
    .map(File::from)
    .map_err(|error| {
        WriteError::io(
            "cannot open generated-document parent directory",
            error.into(),
        )
    })
}

#[cfg(windows)]
fn open_directory(path: &Path) -> Result<File, WriteError> {
    use std::os::windows::fs::OpenOptionsExt;

    // BACKUP_SEMANTICS opens a directory; OPEN_REPARSE_POINT prevents following
    // redirection; omit FILE_SHARE_DELETE to pin its name while owned.
    fs::OpenOptions::new()
        .read(true)
        .custom_flags(0x0200_0000 | 0x0020_0000)
        .share_mode(0x1 | 0x2)
        .open(path)
        .map_err(|error| WriteError::io("cannot open generated-document parent directory", error))
}

#[cfg(not(any(unix, windows)))]
fn open_directory(_path: &Path) -> Result<File, WriteError> {
    Err(WriteError::unsafe_path(
        "generated-document writing is unsupported on this platform",
    ))
}

#[cfg(unix)]
fn create_temporary(parent: &File, parent_path: &Path) -> io::Result<tempfile::NamedTempFile> {
    tempfile::Builder::new()
        .prefix(".pisct-generation-")
        .make_in(parent_path, |path| {
            rustix::fs::openat(
                parent,
                path.file_name().expect("tempfile supplied a file name"),
                rustix::fs::OFlags::CREATE
                    | rustix::fs::OFlags::EXCL
                    | rustix::fs::OFlags::RDWR
                    | rustix::fs::OFlags::NOFOLLOW
                    | rustix::fs::OFlags::CLOEXEC,
                rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR,
            )
            .map(File::from)
            .map_err(io::Error::from)
        })
}

#[cfg(not(unix))]
fn create_temporary(_parent: &File, parent_path: &Path) -> io::Result<tempfile::NamedTempFile> {
    tempfile::Builder::new()
        .prefix(".pisct-generation-")
        .tempfile_in(parent_path)
}

#[cfg(unix)]
fn validate_temporary_identity(
    parent: &File,
    name: &std::ffi::OsStr,
    file: &File,
    _path: &Path,
) -> io::Result<()> {
    use std::os::unix::fs::MetadataExt;

    let descriptor = file.metadata()?;
    let entry = rustix::fs::statat(parent, name, rustix::fs::AtFlags::SYMLINK_NOFOLLOW)?;
    // Match std MetadataExt::dev's native dev_t-to-u64 representation. dev_t is
    // signed on Darwin and already u64 on some other Unix targets.
    #[allow(clippy::unnecessary_cast)]
    let entry_device = entry.st_dev as u64;
    if descriptor.dev() != entry_device
        || descriptor.ino() != entry.st_ino
        || descriptor.nlink() != 1
        || entry.st_nlink != 1
        || !descriptor.is_file()
    {
        return Err(io::Error::other(
            "owned temporary path no longer identifies its exact file",
        ));
    }
    Ok(())
}

#[cfg(not(unix))]
fn validate_temporary_identity(
    _parent: &File,
    _name: &std::ffi::OsStr,
    file: &File,
    path: &Path,
) -> io::Result<()> {
    let descriptor = file.metadata()?;
    let metadata = fs::symlink_metadata(path)?;
    let stamp = FileStamp::capture(&descriptor).map_err(io::Error::other)?;
    if !stamp.matches(&metadata).map_err(io::Error::other)? {
        return Err(io::Error::other(
            "owned temporary path no longer identifies its exact file",
        ));
    }
    Ok(())
}

#[cfg(unix)]
fn replace_temporary(
    parent: &File,
    name: &std::ffi::OsStr,
    _temporary_path: &Path,
    destination: &Path,
) -> io::Result<()> {
    rustix::fs::renameat(
        parent,
        name,
        parent,
        destination
            .file_name()
            .expect("validated destination has a file name"),
    )
    .map_err(io::Error::from)
}

#[cfg(not(unix))]
fn replace_temporary(
    _parent: &File,
    _name: &std::ffi::OsStr,
    temporary_path: &Path,
    destination: &Path,
) -> io::Result<()> {
    // tempfile owns the safe Windows atomic-replacement implementation.
    let mut path = tempfile::TempPath::try_from_path(temporary_path.to_path_buf())?;
    path.disable_cleanup(true);
    path.persist(destination).map_err(|error| error.error)
}

#[cfg(unix)]
fn remove_temporary(parent: &File, name: &std::ffi::OsStr, _path: &Path) -> io::Result<()> {
    rustix::fs::unlinkat(parent, name, rustix::fs::AtFlags::empty()).map_err(io::Error::from)
}

#[cfg(not(unix))]
fn remove_temporary(_parent: &File, _name: &std::ffi::OsStr, path: &Path) -> io::Result<()> {
    fs::remove_file(path)
}
