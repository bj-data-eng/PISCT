//! Windows supervision through safe, owned Job Object and process APIs.
//!
//! The wrapper joins a lifetime job before creating a child. The suspended child
//! therefore inherits containment even if this wrapper dies during admission to
//! its command job. Neither job permits breakaway or exposes an inherited handle.

use std::{
    error::Error,
    fmt, io,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
use tokio::{
    signal::windows as console,
    time::{Instant, sleep, sleep_until},
};
use win_custody::{Job, JobLimits, Launch, Process, ProcessAccess, WaitOutcome};
use win32job::{ExtendedLimitInfo, Job as AccountingJob};

const POLL_INTERVAL: Duration = Duration::from_millis(20);
const CLEANUP_BUDGET: Duration = Duration::from_secs(5);
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;

pub(crate) enum Outcome {
    Exited(u32),
    TimedOut,
    Interrupted,
    ParentGone,
}

#[derive(Debug)]
pub(crate) struct RunError {
    phase: &'static str,
    source: io::Error,
}

impl RunError {
    fn new(phase: &'static str, source: impl Into<io::Error>) -> Self {
        Self {
            phase,
            source: source.into(),
        }
    }
}

impl fmt::Display for RunError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.phase, self.source)
    }
}

impl Error for RunError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&self.source)
    }
}

pub(crate) async fn run(command: Command, timeout: Duration) -> Result<Outcome, RunError> {
    let deadline = Instant::now().checked_add(timeout).ok_or_else(|| {
        RunError::new(
            "configuration",
            io::Error::other("timeout exceeds the monotonic clock"),
        )
    })?;
    let parent = original_parent()?;
    let mut signals = Signals::install()?;
    let lifetime = LifetimeJob::admit()?;
    let job = Job::create(&JobLimits::new().kill_on_close(true))
        .map_err(|error| RunError::new("command job", error))?;
    let executable = resolve_program(command.get_program().as_ref())
        .map_err(|error| RunError::new("executable lookup", error))?;
    let stdout = io::stdout();
    let stderr = io::stderr();
    let mut launch = Launch::new(executable);
    launch
        .args(command.get_args())
        .stdout(&stdout)
        .stderr(&stderr)
        // Keep targeted console cancellation at the supervisor boundary. The
        // command tree is stopped through its job, rather than console fanout.
        .creation_flags(CREATE_NEW_PROCESS_GROUP)
        .create_no_window(false);
    if let Some(directory) = command.get_current_dir() {
        launch.current_dir(directory);
    }
    for (name, value) in command.get_envs() {
        if let Some(value) = value {
            launch.env(name, value);
        } else {
            launch.env_remove(name);
        }
    }
    // The safe dependency creates the child suspended, assigns the command job,
    // then resumes its original thread. Failure terminates the suspended child.
    // Closed stdin comes from Launch's explicit NUL slot; output is inherited.
    let child = launch
        .spawn_in_job(&job)
        .map_err(|error| RunError::new("spawn/admission", error))?;
    let trigger = monitor(&child, &parent, &mut signals, deadline).await;
    // Cleanup failure takes precedence over command status and cancellation.
    cleanup(&job, &lifetime).await?;
    trigger
}

async fn monitor(
    child: &Process,
    parent: &Process,
    signals: &mut Signals,
    deadline: Instant,
) -> Result<Outcome, RunError> {
    loop {
        if let Some(code) = child
            .exit_code()
            .map_err(|error| RunError::new("observe command", error))?
        {
            return Ok(Outcome::Exited(code));
        }
        match parent
            .wait(Some(Duration::ZERO))
            .map_err(|error| RunError::new("observe caller", error))?
        {
            WaitOutcome::Signaled => return Ok(Outcome::ParentGone),
            WaitOutcome::TimedOut => {}
            WaitOutcome::Abandoned => {
                return Err(RunError::new(
                    "observe caller",
                    io::Error::other("unexpected abandoned process handle"),
                ));
            }
        }
        tokio::select! {
            _ = signals.cancelled() => return Ok(Outcome::Interrupted),
            _ = sleep_until(deadline) => return Ok(Outcome::TimedOut),
            _ = sleep(POLL_INTERVAL) => {}
        }
    }
}

async fn cleanup(job: &Job, lifetime: &LifetimeJob) -> Result<(), RunError> {
    job.terminate(1)
        .map_err(|error| RunError::new("terminate command job", error))?;
    let deadline = Instant::now() + CLEANUP_BUDGET;
    loop {
        let remaining = lifetime
            .job()
            .query_process_id_list()
            .map_err(|error| RunError::new("verify command cleanup", io::Error::other(error)))?;
        // Only the wrapper itself can remain. Nested jobs are included, so this
        // also confirms descendants after the direct command has already exited.
        if remaining.as_slice() == [std::process::id() as usize] {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(RunError::new(
                "verify command cleanup",
                io::Error::other("owned processes remain after the cleanup deadline"),
            ));
        }
        sleep(POLL_INTERVAL).await;
    }
}

/// This process-entry owner retains its handle until OS process teardown.
/// Closing it earlier would kill the wrapper before it returns its exit status.
/// Keeping it noninheritable ensures hard wrapper death closes the last handle.
struct LifetimeJob(Option<AccountingJob>);

impl LifetimeJob {
    fn admit() -> Result<Self, RunError> {
        let mut limits = ExtendedLimitInfo::new();
        limits.limit_kill_on_job_close();
        let job = AccountingJob::create_with_limit_info(&limits)
            .map_err(|error| RunError::new("lifetime job", io::Error::other(error)))?;
        job.assign_current_process()
            .map_err(|error| RunError::new("lifetime job admission", io::Error::other(error)))?;
        Ok(Self(Some(job)))
    }

    fn job(&self) -> &AccountingJob {
        self.0
            .as_ref()
            .expect("present until process-entry teardown")
    }
}

impl Drop for LifetimeJob {
    fn drop(&mut self) {
        if let Some(job) = self.0.take() {
            // Deliberate OS-lifetime retention, including error and unwind paths.
            // Windows closes this handle on process exit, not Rust scope exit.
            let _ = job.into_handle();
        }
    }
}

fn original_parent() -> Result<Process, RunError> {
    let mut system = System::new();
    let current = Pid::from_u32(std::process::id());
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[current]),
        true,
        ProcessRefreshKind::nothing(),
    );
    let pid = system
        .process(current)
        .and_then(|process| process.parent())
        .ok_or_else(|| {
            RunError::new(
                "caller admission",
                io::Error::other("cannot identify the original caller"),
            )
        })?;
    let parent = Process::open(pid.as_u32(), ProcessAccess::QueryLimitedAndSynchronize)
        .map_err(|error| RunError::new("caller admission", error))?;
    let own = Process::open(std::process::id(), ProcessAccess::QueryLimited)
        .map_err(|error| RunError::new("caller identity", error))?;
    let parent_birth = parent
        .creation_time()
        .map_err(|error| RunError::new("caller identity", error))?;
    let own_birth = own
        .creation_time()
        .map_err(|error| RunError::new("caller identity", error))?;
    if parent_birth > own_birth {
        return Err(RunError::new(
            "caller admission",
            io::Error::other("original caller has already disappeared"),
        ));
    }
    Ok(parent)
}

struct Signals {
    interrupt: console::CtrlC,
    break_event: console::CtrlBreak,
    close: console::CtrlClose,
    logoff: console::CtrlLogoff,
    shutdown: console::CtrlShutdown,
}

impl Signals {
    fn install() -> Result<Self, RunError> {
        let error = |source| RunError::new("console handler admission", source);
        Ok(Self {
            interrupt: console::ctrl_c().map_err(error)?,
            break_event: console::ctrl_break().map_err(error)?,
            close: console::ctrl_close().map_err(error)?,
            logoff: console::ctrl_logoff().map_err(error)?,
            shutdown: console::ctrl_shutdown().map_err(error)?,
        })
    }

    async fn cancelled(&mut self) {
        tokio::select! {
            _ = self.interrupt.recv() => {},
            _ = self.break_event.recv() => {},
            _ = self.close.recv() => {},
            _ = self.logoff.recv() => {},
            _ = self.shutdown.recv() => {},
        }
    }
}

fn resolve_program(program: &Path) -> io::Result<PathBuf> {
    if program.extension().is_some_and(|extension| {
        extension.eq_ignore_ascii_case("cmd") || extension.eq_ignore_ascii_case("bat")
    }) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "batch scripts require an explicit cmd.exe invocation",
        ));
    }
    let executable = if program.extension().is_none() {
        program.with_extension("exe")
    } else {
        program.to_owned()
    };
    if program.components().count() > 1 || program.is_absolute() {
        return executable.canonicalize();
    }
    let mut directories = Vec::new();
    if let Some(parent) = std::env::current_exe()?.parent() {
        directories.push(parent.to_owned());
    }
    directories.push(std::env::current_dir()?);
    if let Some(root) = std::env::var_os("SystemRoot") {
        let root = PathBuf::from(root);
        directories.extend([root.join("System32"), root.join("System"), root]);
    }
    if let Some(path) = std::env::var_os("PATH") {
        directories.extend(std::env::split_paths(&path));
    }
    for directory in directories {
        let candidate = directory.join(&executable);
        if candidate.is_file() {
            return candidate.canonicalize();
        }
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        "executable was not found in the native search path",
    ))
}
