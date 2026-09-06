#[path = "diagnostics.rs"]
mod diagnostics;
#[path = "filesystem.rs"]
mod filesystem;
#[path = "receipt.rs"]
mod receipt;

use filesystem::Directory;
use receipt::{
    Identity, Pending, Receipt, StoredReceipt, Temporary, observe, remove_exact, require_identity,
};
use std::fmt;
use std::fs::File;
use std::io::{Seek, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant};

type Result<T> = std::result::Result<T, Error>;

#[derive(Debug)]
enum Error {
    InvalidEnvironment(&'static str),
    UnsafePath(PathBuf),
    ForeignFile(PathBuf),
    InvalidReceipt,
    LockTimeout,
    Io {
        action: &'static str,
        source: std::io::Error,
    },
    Cleanup {
        operation: Box<Error>,
        cleanup: Box<Error>,
    },
    #[cfg(test)]
    Interrupted(Checkpoint),
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidEnvironment(reason) => formatter.write_str(reason),
            Self::UnsafePath(path) => write!(formatter, "unsafe ownership, permissions, type, links, or changed parent at {}; correct that path before retrying", diagnostics::quoted(path)),
            Self::ForeignFile(path) => write!(formatter, "unrecognized or changed file at {}; inspect and move it aside manually before retrying", diagnostics::quoted(path)),
            Self::InvalidReceipt => formatter.write_str("invalid ownership.json; preserve it and inspect its contents and permissions before retrying"),
            Self::LockTimeout => formatter.write_str("another installer holds install.lock; wait for it to finish and retry"),
            Self::Io { action, source } => write!(formatter, "{action}: {}", source.to_string().escape_default()),
            Self::Cleanup { operation, cleanup } => write!(formatter, "{operation}; temporary cleanup also failed: {cleanup}"),
            #[cfg(test)]
            Self::Interrupted(checkpoint) => write!(formatter, "simulated interruption at {checkpoint:?}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Cleanup { operation, .. } => Some(operation),
            _ => None,
        }
    }
}

#[derive(Debug)]
struct Config {
    home: PathBuf,
    state: Option<PathBuf>,
    source: PathBuf,
    path: Option<std::ffi::OsString>,
    lock_timeout: Duration,
    #[cfg(test)]
    interruption: Option<Checkpoint>,
}

#[derive(Debug, PartialEq, Eq)]
enum Change {
    Installed,
    Updated,
    Uninstalled,
    Unchanged,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Checkpoint {
    #[cfg(test)]
    RecoverySync,
    BeforePending,
    BeforeRename,
    AfterRename,
    AfterUnlink,
    #[cfg(test)]
    BeforeRecordPublish,
}

impl Config {
    fn environment() -> Result<Self> {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|home| home.is_absolute())
            .ok_or(Error::InvalidEnvironment(
                "HOME must be set to an absolute directory",
            ))?;
        let state = std::env::var_os("XDG_STATE_HOME")
            .filter(|path| !path.is_empty())
            .map(PathBuf::from);
        if state.as_ref().is_some_and(|path| !path.is_absolute()) {
            return Err(Error::InvalidEnvironment(
                "XDG_STATE_HOME must be absolute or empty",
            ));
        }
        let source = std::env::current_exe().map_err(|source| Error::Io {
            action: "locate running executable",
            source,
        })?;
        Ok(Self {
            home,
            state,
            source,
            path: std::env::var_os("PATH"),
            lock_timeout: Duration::from_secs(3),
            #[cfg(test)]
            interruption: None,
        })
    }

    fn checkpoint(&self, checkpoint: Checkpoint) -> Result<()> {
        #[cfg(test)]
        if self.interruption == Some(checkpoint) {
            return Err(Error::Interrupted(checkpoint));
        }
        #[cfg(not(test))]
        let _ = checkpoint;
        Ok(())
    }
}

fn lock(directory: &Directory, timeout: Duration) -> Result<File> {
    let mut file =
        match directory.create_file("install.lock", rustix::fs::Mode::from_raw_mode(0o600)) {
            Ok(file) => {
                directory.sync()?;
                file
            }
            Err(Error::Io { source, .. }) if source.kind() == std::io::ErrorKind::AlreadyExists => {
                directory
                    .open_file("install.lock", true)?
                    .ok_or_else(|| Error::UnsafePath(directory.path.join("install.lock")))?
            }
            Err(error) => return Err(error),
        };
    let metadata = file.metadata().map_err(|source| Error::Io {
        action: "inspect installation lock",
        source,
    })?;
    if metadata.len() != 0 || metadata.mode() & 0o077 != 0 {
        return Err(Error::UnsafePath(directory.path.join("install.lock")));
    }
    let identity = Identity::read(&mut file, &directory.path.join("install.lock"), false)?;
    let deadline = Instant::now() + timeout;
    loop {
        match rustix::fs::flock(&file, rustix::fs::FlockOperation::NonBlockingLockExclusive) {
            Ok(()) => break,
            Err(rustix::io::Errno::WOULDBLOCK) => {
                if Instant::now() >= deadline {
                    return Err(Error::LockTimeout);
                }
                std::thread::sleep(
                    Duration::from_millis(10)
                        .min(deadline.saturating_duration_since(Instant::now())),
                );
            }
            Err(source) => {
                return Err(Error::Io {
                    action: "lock installer",
                    source: source.into(),
                });
            }
        }
    }
    require_identity(directory, "install.lock", Some(&identity))?;
    Ok(file)
}

fn reconcile(
    bin: &Directory,
    state: &Directory,
    stored: &mut StoredReceipt,
) -> Result<(Option<Identity>, bool)> {
    let target = observe(bin, "pisct")?;
    let Some(receipt) = stored.receipt.clone() else {
        if target.is_some() {
            return Err(Error::ForeignFile(bin.path.join("pisct")));
        }
        return Ok((None, false));
    };
    if let Some(pending) = receipt.pending {
        if target.as_ref() == Some(&pending.identity) {
            remove_exact(bin, &pending.temporary, &pending.identity)?;
            bin.sync()?;
            stored.store(
                state,
                Some(Receipt::new(Some(pending.identity.clone()), None)),
            )?;
            return Ok((Some(pending.identity), true));
        }
        if target.is_some() && target != receipt.current {
            return Err(Error::ForeignFile(bin.path.join("pisct")));
        }
        remove_exact(bin, &pending.temporary, &pending.identity)?;
        let reconciled = target
            .clone()
            .map(|current| Receipt::new(Some(current), None));
        bin.sync()?;
        stored.store(state, reconciled)?;
        return Ok((target, false));
    }
    if target.is_some() && target != receipt.current {
        return Err(Error::ForeignFile(bin.path.join("pisct")));
    }
    if target.is_none() {
        bin.sync()?;
        stored.store(state, None)?;
    }
    Ok((target, false))
}

fn run(config: &Config, uninstall: bool) -> Result<Change> {
    if !config.home.is_absolute()
        || config
            .state
            .as_ref()
            .is_some_and(|path| !path.is_absolute())
    {
        return Err(Error::InvalidEnvironment(
            "HOME and XDG_STATE_HOME must be absolute",
        ));
    }
    // HOME itself is the one allowed canonicalized anchor (including /var on macOS).
    let home = config.home.canonicalize().map_err(|source| Error::Io {
        action: "resolve HOME",
        source,
    })?;
    let home_directory = Directory::open(&home, false)?;
    home_directory.require_controlled()?;
    let home_metadata = home_directory.fd().metadata().map_err(|source| Error::Io {
        action: "inspect HOME",
        source,
    })?;
    if home_metadata.uid() != rustix::process::geteuid().as_raw() {
        return Err(Error::UnsafePath(home));
    }
    Directory::open(&home.join(".local"), true)?.require_controlled()?;
    let state_base = config
        .state
        .clone()
        .unwrap_or_else(|| home.join(".local/state"));
    Directory::open(&state_base, true)?.require_controlled()?;
    let state = Directory::open(&state_base.join("pisct"), true)?;
    state.require_controlled()?;
    let _lock = lock(&state, config.lock_timeout)?;
    let bin = Directory::open(&home.join(".local/bin"), true)?;
    bin.require_controlled()?;
    let mut stored = StoredReceipt::load(&state)?;
    #[cfg(test)]
    if config.interruption == Some(Checkpoint::RecoverySync) {
        bin.fail_next_sync();
    }
    let (current, recovered) = reconcile(&bin, &state, &mut stored)?;
    if uninstall {
        if let Some(current) = current {
            remove_exact(&bin, "pisct", &current)?;
            config.checkpoint(Checkpoint::AfterUnlink)?;
            stored.store(&state, None)?;
            return Ok(Change::Uninstalled);
        }
        return Ok(Change::Unchanged);
    }
    let mut source = rustix::fs::open(
        &config.source,
        rustix::fs::OFlags::RDONLY
            | rustix::fs::OFlags::NOFOLLOW
            | rustix::fs::OFlags::NONBLOCK
            | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )
    .map(File::from)
    .map_err(|source| Error::Io {
        action: "open running executable",
        source: source.into(),
    })?;
    let source_identity = Identity::read(&mut source, &config.source, true)?;
    if current
        .as_ref()
        .is_some_and(|identity| identity.same_content(&source_identity))
    {
        require_identity(&bin, "pisct", current.as_ref())?;
        return Ok(if recovered {
            Change::Updated
        } else {
            Change::Unchanged
        });
    }
    let mut temporary = Temporary::new(&bin, receipt::TEMP_PREFIX)?;
    let preparation = (|| {
        source.rewind().map_err(|source| Error::Io {
            action: "rewind running executable",
            source,
        })?;
        std::io::copy(&mut source, &mut temporary.file).map_err(|source| Error::Io {
            action: "stage executable",
            source,
        })?;
        temporary
            .file
            .set_permissions(std::fs::Permissions::from_mode(0o755))
            .and_then(|()| temporary.file.sync_all())
            .map_err(|source| Error::Io {
                action: "sync staged executable",
                source,
            })?;
        let identity = Identity::read(&mut temporary.file, &bin.path.join(&temporary.name), false)?;
        if !source_identity.same_content(&identity)
            || Identity::read(&mut source, &config.source, true)? != source_identity
        {
            return Err(Error::UnsafePath(config.source.clone()));
        }
        bin.sync()?;
        config.checkpoint(Checkpoint::BeforePending)?;
        Ok(identity)
    })();
    let pending_identity = match preparation {
        Ok(identity) => identity,
        Err(error) => return Err(temporary.failure(error)),
    };
    let publication = stored.store(
        &state,
        Some(Receipt::new(
            current.clone(),
            Some(Pending {
                identity: pending_identity.clone(),
                temporary: temporary.name.clone(),
            }),
        )),
    );
    // A record rename may have succeeded even when its directory sync failed.
    // In that uncertain case recovery owns the staged file on the next retry.
    if stored
        .receipt
        .as_ref()
        .and_then(|receipt| receipt.pending.as_ref())
        .is_some_and(|pending| pending.temporary == temporary.name)
    {
        temporary.retain();
    }
    if let Err(error) = publication {
        return Err(temporary.failure(error));
    }
    config.checkpoint(Checkpoint::BeforeRename)?;
    require_identity(&bin, "pisct", current.as_ref())?;
    require_identity(&bin, &temporary.name, Some(&pending_identity))?;
    bin.rename(&temporary.name, "pisct", current.is_none())?;
    config.checkpoint(Checkpoint::AfterRename)?;
    bin.sync()?;
    stored.store(&state, Some(Receipt::new(Some(pending_identity), None)))?;
    Ok(if current.is_some() {
        Change::Updated
    } else {
        Change::Installed
    })
}

pub(crate) fn execute(uninstall: bool, hook: bool) -> ExitCode {
    let result = Config::environment().and_then(|config| {
        let change = run(&config, uninstall)?;
        let message = diagnostics::message(&config, change, uninstall, hook)?;
        if let Some(message) = message {
            writeln!(std::io::stdout().lock(), "{message}").map_err(|source| Error::Io {
                action: "report installation result",
                source,
            })?;
        }
        Ok(())
    });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let _ = writeln!(
                std::io::stderr().lock(),
                "pisct self {}: {error}. The operation may have completed; retry the same command unchanged after addressing the cause.",
                if uninstall { "uninstall" } else { "install" }
            );
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
