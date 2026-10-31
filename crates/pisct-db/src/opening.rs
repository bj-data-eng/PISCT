//! A stable, OS-owned admission gate for Turso's shared-WAL startup window.
use std::{
    fs::{self, File, Metadata, OpenOptions, TryLockError},
    io,
    path::{Path, PathBuf},
    time::Duration,
};

use crate::{BackendError, Error, Result};

#[cfg(windows)]
mod windows;

/// Explicitly unlock before closing: a concurrent spawn can retain a duplicate
/// of the descriptor, delaying close-only release. Drop covers error/cancellation.
/// The empty pathname stays in place: unlinking it could create two lock owners.
pub(crate) struct OpeningGuard {
    _file: File,
    path: PathBuf,
    released: bool,
}

impl OpeningGuard {
    pub(crate) async fn acquire_with_wait(database: &Path) -> Result<Self> {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(1);
        loop {
            match Self::acquire(database) {
                Err(error @ Error::Contention(_)) => {
                    let now = tokio::time::Instant::now();
                    if now >= deadline {
                        return Err(error);
                    }
                    tokio::time::sleep_until((now + Duration::from_millis(20)).min(deadline)).await;
                    if tokio::time::Instant::now() >= deadline {
                        return Err(error);
                    }
                }
                result => return result,
            }
        }
    }

    pub(crate) fn acquire(database: &Path) -> Result<Self> {
        let parent = database
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let parent = fs::canonicalize(parent).map_err(|source| file_error(parent, source))?;
        let name = database
            .file_name()
            .ok_or_else(|| Error::InvalidPath(database.to_owned()))?;
        let database = parent.join(name);
        match fs::symlink_metadata(&database) {
            Ok(metadata) => validate_regular(&database, &metadata)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(file_error(&database, error)),
        }
        let mut name = name.to_os_string();
        name.push(".open.lock");
        let path = parent.join(name);
        #[cfg(windows)]
        if let Ok(metadata) = fs::symlink_metadata(&path) {
            // Windows create_new reports AccessDenied for an existing directory.
            // Classify known invalid lock targets before attempting creation.
            validate_lock(&path, &metadata)?;
        }
        let mut options = OpenOptions::new();
        options.read(true).write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // Generic read/write plus WRITE_DAC for the new private lock only.
            options.access_mode(0xc004_0000).custom_flags(0x0020_0000);
        }
        let file = match options.open(&path) {
            Ok(file) => {
                #[cfg(windows)]
                let mut file = file;
                #[cfg(windows)]
                windows::protect_new(&mut file).map_err(|source| file_error(&path, source))?;
                file
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                // Reject known redirection/nonregular targets before opening.
                // These checks cover cooperating callers, not hostile same-user
                // replacement races between filesystem operations.
                let metadata =
                    fs::symlink_metadata(&path).map_err(|source| file_error(&path, source))?;
                validate_lock(&path, &metadata)?;
                OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open(&path)
                    .map_err(|source| file_error(&path, source))?
            }
            Err(error) => return Err(file_error(&path, error)),
        };
        validate_descriptor(&path, &file)?;
        match file.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => {
                return Err(Error::Contention(BackendError::new(
                    "acquire database opening lock",
                    io::Error::new(
                        io::ErrorKind::WouldBlock,
                        "another opener holds admission; retry the original request unchanged",
                    ),
                )));
            }
            Err(TryLockError::Error(error)) => return Err(file_error(&path, error)),
        }
        let guard = Self {
            _file: file,
            path,
            released: false,
        };
        validate_descriptor(&guard.path, &guard._file)?;
        Ok(guard)
    }

    /// Normal completion reports unlock failure instead of returning a handle
    /// while admission may still be held. Drop still attempts cleanup on error.
    pub(crate) fn release(mut self) -> Result<()> {
        self._file
            .unlock()
            .map_err(|source| file_error(&self.path, source))?;
        self.released = true;
        Ok(())
    }
}

impl Drop for OpeningGuard {
    fn drop(&mut self) {
        if !self.released {
            // Error propagation or cancellation cannot report a second failure.
            // Keep the original result; descriptor close remains the fallback.
            let _ = self._file.unlock();
        }
    }
}

fn validate_regular(path: &Path, metadata: &Metadata) -> Result<()> {
    if !metadata.is_file() {
        return Err(Error::InvalidPath(path.to_owned()));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // A second hard-linked database pathname would have a different gate.
        if metadata.nlink() != 1 {
            return Err(Error::InvalidPath(path.to_owned()));
        }
    }
    #[cfg(windows)]
    windows::validate_regular(path, metadata).map_err(|source| windows_error(path, source))?;
    Ok(())
}

fn validate_lock(path: &Path, metadata: &Metadata) -> Result<()> {
    validate_regular(path, metadata)?;
    if metadata.len() != 0 {
        return Err(Error::InvalidPath(path.to_owned()));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.mode() & 0o077 != 0 {
            return Err(Error::InvalidPath(path.to_owned()));
        }
    }
    Ok(())
}

fn validate_descriptor(path: &Path, file: &File) -> Result<()> {
    let descriptor = file.metadata().map_err(|source| file_error(path, source))?;
    let current = fs::symlink_metadata(path).map_err(|source| file_error(path, source))?;
    validate_lock(path, &descriptor)?;
    validate_lock(path, &current)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if (descriptor.dev(), descriptor.ino()) != (current.dev(), current.ino()) {
            return Err(Error::InvalidPath(path.to_owned()));
        }
    }
    #[cfg(windows)]
    windows::validate_descriptor(path, file).map_err(|source| windows_error(path, source))?;
    Ok(())
}

fn file_error(path: &Path, source: io::Error) -> Error {
    Error::OpenFile {
        path: PathBuf::from(path),
        source,
    }
}

#[cfg(windows)]
fn windows_error(path: &Path, source: io::Error) -> Error {
    if source.kind() == io::ErrorKind::InvalidInput {
        Error::InvalidPath(path.to_owned())
    } else {
        file_error(path, source)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(1);

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            let directory = std::env::temp_dir().join(format!(
                "pisct-db-opening-guard-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&directory).unwrap();
            Self(directory)
        }

        fn database(&self) -> PathBuf {
            self.0.join("state.db")
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[test]
    fn dropping_admission_releases_lock_with_a_retained_duplicate() {
        let fixture = Fixture::new();
        let guard = OpeningGuard::acquire(&fixture.database()).unwrap();
        // A concurrent process spawn can retain the same OS lock description.
        // Keep that reference alive deterministically instead of racing spawn.
        let duplicate = guard._file.try_clone().unwrap();
        assert!(matches!(
            OpeningGuard::acquire(&fixture.database()),
            Err(Error::Contention(_))
        ));
        drop(guard);
        let next = OpeningGuard::acquire(&fixture.database())
            .expect("startup completion releases admission before every duplicate closes");
        drop(next);
        drop(duplicate);
    }

    #[test]
    fn completing_admission_releases_lock_with_a_retained_duplicate() {
        let fixture = Fixture::new();
        let guard = OpeningGuard::acquire(&fixture.database()).unwrap();
        let duplicate = guard._file.try_clone().unwrap();
        guard.release().unwrap();
        let next = OpeningGuard::acquire(&fixture.database())
            .expect("explicit completion releases admission despite a duplicate");
        drop(next);
        drop(duplicate);
    }

    #[test]
    fn cancelling_startup_releases_admission_with_a_retained_duplicate() {
        use std::{
            future::{Future, pending},
            task::{Context, Waker},
        };

        let fixture = Fixture::new();
        let guard = OpeningGuard::acquire(&fixture.database()).unwrap();
        let duplicate = guard._file.try_clone().unwrap();
        let mut startup = Box::pin(async move {
            let guard = guard;
            pending::<()>().await;
            guard.release()
        });
        assert!(
            startup
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop()))
                .is_pending()
        );
        drop(startup);
        let next = OpeningGuard::acquire(&fixture.database())
            .expect("cancelling the pending owner releases admission despite a duplicate");
        drop(next);
        drop(duplicate);
    }
}
