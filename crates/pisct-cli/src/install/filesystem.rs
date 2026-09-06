//! Descriptor-relative filesystem operations, with checked parent identities.
//!
//! These checks reject accidental redirection and foreign files. They are not a
//! sandbox against a hostile process with the same effective user credentials.

use super::{Error, Result};
use rustix::fs::{AtFlags, Mode, OFlags};
use std::ffi::{OsStr, OsString};
use std::fs::{File, Metadata};
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

struct Entry {
    name: OsString,
    file: File,
    identity: (u64, u64),
}

pub(super) struct Directory {
    entries: Vec<Entry>,
    pub(super) path: PathBuf,
    #[cfg(test)]
    fail_next_sync: std::cell::Cell<bool>,
}

fn io<T>(action: &'static str, value: std::io::Result<T>) -> Result<T> {
    value.map_err(|source| Error::Io { action, source })
}

fn open_directory(parent: &File, name: &OsStr) -> std::io::Result<File> {
    rustix::fs::openat(
        parent,
        name,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map(File::from)
    .map_err(Into::into)
}

fn check_directory(file: &File, path: &Path) -> Result<Metadata> {
    let metadata = io("inspect directory", file.metadata())?;
    let uid = rustix::process::geteuid().as_raw();
    if !metadata.is_dir() || !safe_traversal_permissions(metadata.uid(), metadata.mode(), uid) {
        return Err(Error::UnsafePath(path.to_owned()));
    }
    Ok(metadata)
}

fn safe_traversal_permissions(owner: u32, mode: u32, user: u32) -> bool {
    (owner == user || owner == 0) && (mode & 0o022 == 0 || (owner == 0 && mode & 0o1000 != 0))
}

impl Directory {
    pub(super) fn open(path: &Path, create: bool) -> Result<Self> {
        if !path.is_absolute() {
            return Err(Error::InvalidEnvironment(
                "installation paths must be absolute",
            ));
        }
        let root = io("open filesystem root", File::open("/"))?;
        let root_meta = io("inspect filesystem root", root.metadata())?;
        let mut directory = Self {
            entries: vec![Entry {
                name: OsString::from("/"),
                file: root,
                identity: (root_meta.dev(), root_meta.ino()),
            }],
            path: PathBuf::from("/"),
            #[cfg(test)]
            fail_next_sync: std::cell::Cell::new(false),
        };
        for component in path.components() {
            let Component::Normal(name) = component else {
                if component == Component::RootDir {
                    continue;
                }
                return Err(Error::UnsafePath(path.to_owned()));
            };
            directory.verify()?;
            let file = match open_directory(directory.fd(), name) {
                Ok(file) => file,
                Err(error) if create && error.kind() == std::io::ErrorKind::NotFound => {
                    match rustix::fs::mkdirat(directory.fd(), name, Mode::from_raw_mode(0o700)) {
                        Ok(()) => directory.sync()?,
                        Err(rustix::io::Errno::EXIST) => {}
                        Err(error) => {
                            return Err(Error::Io {
                                action: "create installation directory",
                                source: error.into(),
                            });
                        }
                    }
                    io(
                        "open installation directory",
                        open_directory(directory.fd(), name),
                    )?
                }
                Err(error) => {
                    return Err(Error::Io {
                        action: "open installation directory without symlinks",
                        source: error,
                    });
                }
            };
            directory.path.push(name);
            let metadata = check_directory(&file, &directory.path)?;
            directory.entries.push(Entry {
                name: name.to_owned(),
                file,
                identity: (metadata.dev(), metadata.ino()),
            });
        }
        directory.verify()?;
        Ok(directory)
    }

    pub(super) fn fd(&self) -> &File {
        &self
            .entries
            .last()
            .expect("directory includes filesystem root")
            .file
    }

    pub(super) fn require_controlled(&self) -> Result<()> {
        self.verify()?;
        let metadata = io("inspect controlled directory", self.fd().metadata())?;
        if metadata.mode() & 0o022 != 0 {
            return Err(Error::UnsafePath(self.path.clone()));
        }
        Ok(())
    }

    pub(super) fn verify(&self) -> Result<()> {
        for pair in self.entries.windows(2) {
            let opened = io(
                "recheck installation parent",
                open_directory(&pair[0].file, &pair[1].name),
            )?;
            let metadata = check_directory(&opened, &self.path)?;
            if (metadata.dev(), metadata.ino()) != pair[1].identity {
                return Err(Error::UnsafePath(self.path.clone()));
            }
        }
        Ok(())
    }

    pub(super) fn sync(&self) -> Result<()> {
        #[cfg(test)]
        if self.fail_next_sync.replace(false) {
            return Err(Error::Io {
                action: "sync installation directory",
                source: std::io::Error::other("injected directory sync failure"),
            });
        }
        io("sync installation directory", self.fd().sync_all())
    }

    #[cfg(test)]
    pub(super) fn fail_next_sync(&self) {
        self.fail_next_sync.set(true);
    }

    pub(super) fn open_file(&self, name: &str, writable: bool) -> Result<Option<File>> {
        self.verify()?;
        let access = if writable {
            OFlags::RDWR
        } else {
            OFlags::RDONLY
        };
        match rustix::fs::openat(
            self.fd(),
            name,
            access | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        ) {
            Ok(fd) => {
                let file = File::from(fd);
                check_regular(&file, &self.path.join(name), false)?;
                Ok(Some(file))
            }
            Err(rustix::io::Errno::NOENT) => Ok(None),
            Err(source) => Err(Error::Io {
                action: "open installation file without symlinks",
                source: source.into(),
            }),
        }
    }

    pub(super) fn create_file(&self, name: &str, mode: Mode) -> Result<File> {
        self.verify()?;
        let fd = rustix::fs::openat(
            self.fd(),
            name,
            OFlags::RDWR | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            mode,
        )
        .map_err(|source| Error::Io {
            action: "create exclusive installation file",
            source: source.into(),
        })?;
        let file = File::from(fd);
        check_regular(&file, &self.path.join(name), false)?;
        Ok(file)
    }

    pub(super) fn temporary(&self, prefix: &str) -> Result<(String, File)> {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        for _ in 0..32 {
            let time = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|_| Error::InvalidEnvironment("system clock is before the Unix epoch"))?
                .as_nanos();
            let name = format!(
                "{prefix}{time:032x}{:08x}{:016x}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::Relaxed)
            );
            match self.create_file(&name, Mode::from_raw_mode(0o600)) {
                Ok(file) => return Ok((name, file)),
                Err(Error::Io { source, .. })
                    if source.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }
        Err(Error::InvalidEnvironment(
            "could not reserve an installation temporary file",
        ))
    }

    pub(super) fn rename(&self, old: &str, new: &str, absent: bool) -> Result<()> {
        self.verify()?;
        let flags = if absent {
            rustix::fs::RenameFlags::NOREPLACE
        } else {
            rustix::fs::RenameFlags::empty()
        };
        rustix::fs::renameat_with(self.fd(), old, self.fd(), new, flags).map_err(|source| {
            Error::Io {
                action: "publish installation file",
                source: source.into(),
            }
        })
    }

    pub(super) fn unlink(&self, name: &str) -> Result<()> {
        self.verify()?;
        rustix::fs::unlinkat(self.fd(), name, AtFlags::empty()).map_err(|source| Error::Io {
            action: "remove owned installation file",
            source: source.into(),
        })
    }
}

pub(super) fn check_regular(file: &File, path: &Path, source: bool) -> Result<Metadata> {
    let metadata = io("inspect installation file", file.metadata())?;
    let uid = rustix::process::geteuid().as_raw();
    if !metadata.is_file()
        || metadata.nlink() != 1
        || metadata.mode() & 0o7022 != 0
        || (metadata.uid() != uid && !(source && metadata.uid() == 0))
    {
        return Err(Error::UnsafePath(path.to_owned()));
    }
    Ok(metadata)
}

#[cfg(test)]
mod tests {
    use super::safe_traversal_permissions;

    #[test]
    fn writable_ancestors_require_root_ownership_and_the_sticky_bit() {
        for (owner, mode, user, expected) in [
            (0, 0o755, 501, true),
            (0, 0o777, 501, false),
            (0, 0o775, 501, false),
            (0, 0o1777, 501, true),
            (0, 0o1777, 0, true),
            (501, 0o700, 501, true),
            (501, 0o755, 501, true),
            (501, 0o1777, 501, false),
            (501, 0o770, 501, false),
            (502, 0o755, 501, false),
        ] {
            assert_eq!(
                safe_traversal_permissions(owner, mode, user),
                expected,
                "owner={owner}, mode={mode:o}, user={user}"
            );
        }
    }
}
