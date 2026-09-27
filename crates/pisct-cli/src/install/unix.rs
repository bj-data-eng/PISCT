#[path = "artifacts.rs"]
mod artifacts;
#[path = "diagnostics.rs"]
mod diagnostics;
#[path = "filesystem.rs"]
mod filesystem;
#[path = "receipt.rs"]
mod receipt;

use artifacts::{CLI, Current, DASHBOARD, Source, observed_owned};
use filesystem::Directory;
use receipt::{Identity, StoredReceipt, remove_exact, require_identity};
use std::fmt;
use std::fs::File;
use std::io::Write;
use std::os::unix::fs::MetadataExt;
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
) -> Result<(Current, bool)> {
    let receipt = stored.receipt.clone();
    let cli = receipt.as_ref().and_then(|receipt| receipt.current.clone());
    let dashboard = receipt
        .as_ref()
        .and_then(|receipt| receipt.dashboard.clone());
    let mut pending = receipt.as_ref().and_then(|receipt| receipt.pending.clone());
    let mut pending_dashboard = receipt
        .as_ref()
        .and_then(|receipt| receipt.pending_dashboard.clone());
    // Validate both destinations and journalled stages before cleaning either.
    let current = Current {
        cli: observed_owned(bin, CLI, &cli, &mut pending)?,
        dashboard: observed_owned(bin, DASHBOARD, &dashboard, &mut pending_dashboard)?,
    };
    let recovered = pending.as_ref().is_some_and(|pending| {
        current
            .cli
            .as_ref()
            .is_some_and(|now| now.matches_recorded(&pending.identity))
    }) || pending_dashboard.as_ref().is_some_and(|pending| {
        current
            .dashboard
            .as_ref()
            .is_some_and(|now| now.matches_recorded(&pending.identity))
    });
    if pending.is_some()
        || pending_dashboard.is_some()
        || current.cli != cli
        || current.dashboard != dashboard
    {
        // Historical pairs were not rename-atomic. Preserve published slots and
        // discard only identified unpublished stages. Installation then updates
        // the CLI and retires the owned companion; uninstall removes both.
        for pending in [pending, pending_dashboard].into_iter().flatten() {
            remove_exact(bin, &pending.temporary, &pending.identity)?;
        }
        bin.sync()?;
        stored.store(state, current.receipt())?;
    }
    Ok((current, recovered))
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
    let (mut current, recovered) = reconcile(&bin, &state, &mut stored)?;
    if uninstall {
        if current.any() {
            for (name, identity) in [(DASHBOARD, &current.dashboard), (CLI, &current.cli)] {
                if let Some(identity) = identity {
                    remove_exact(&bin, name, identity)?;
                }
            }
            config.checkpoint(Checkpoint::AfterUnlink)?;
            stored.store(&state, None)?;
            return Ok(Change::Uninstalled);
        }
        return Ok(Change::Unchanged);
    }
    let mut source = Source::open(config)?;
    let was_installed = current.any();
    let mut staged = source.stage(config, &bin, &current)?;
    if !staged.any() {
        current.require(&bin)?;
        let retired = current.retire_dashboard(config, &bin)?;
        if retired {
            stored.store(&state, current.receipt())?;
        }
        return Ok(if recovered || retired {
            Change::Updated
        } else {
            Change::Unchanged
        });
    }
    if let Err(error) = bin
        .sync()
        .and_then(|()| config.checkpoint(Checkpoint::BeforePending))
    {
        return Err(staged.failure(error));
    }
    let publication = stored.store(&state, Some(staged.receipt(&current)));
    // A record rename may have succeeded even when its directory sync failed.
    // In that uncertain case recovery owns the staged file on the next retry.
    staged.retain_recorded(stored.receipt.as_ref());
    if let Err(error) = publication {
        return Err(staged.failure(error));
    }
    config.checkpoint(Checkpoint::BeforeRename)?;
    staged.publish(config, &bin, &mut current)?;
    current.retire_dashboard(config, &bin)?;
    stored.store(&state, current.receipt())?;
    Ok(if was_installed {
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
