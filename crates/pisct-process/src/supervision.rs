//! One command owns one process group until the last destructive signal.
//!
//! The direct child is observed with `WNOWAIT`, not Tokio's process reaper. Its
//! unreaped PID pins the group identity even when the command exits before its
//! descendants. After reaping, only nondestructive group-existence probes are
//! permitted. A recycled group can cause a conservative cleanup failure, never
//! a signal to an unrelated process.

use std::error::Error;
use std::fmt;
use std::io;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::Duration;

use rustix::io::Errno;
use rustix::process::{
    Pid, Signal as ProcessSignal, WaitId, WaitIdOptions, getppid, kill_process, kill_process_group,
    test_kill_process_group, waitid,
};
use tokio::signal::unix::{Signal, SignalKind, signal};
use tokio::time::{Instant, sleep, sleep_until};

const POLL_INTERVAL: Duration = Duration::from_millis(20);
const FINAL_CLEANUP_BUDGET: Duration = Duration::from_secs(5);
const EMERGENCY_REAP_BUDGET: Duration = Duration::from_millis(200);

#[derive(Debug)]
pub(crate) enum Outcome {
    Exited(ExitStatus),
    TimedOut,
    Interrupted(i32),
    ParentGone,
}

#[derive(Debug)]
pub(crate) struct RunError {
    phase: &'static str,
    problem: &'static str,
    source: Option<io::Error>,
}

impl RunError {
    fn io(phase: &'static str, problem: &'static str, source: impl Into<io::Error>) -> Self {
        Self {
            phase,
            problem,
            source: Some(source.into()),
        }
    }

    fn state(phase: &'static str, problem: &'static str) -> Self {
        Self {
            phase,
            problem,
            source: None,
        }
    }
}

impl fmt::Display for RunError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.phase, self.problem)?;
        if let Some(source) = &self.source {
            write!(f, ": {source}")?;
        }
        Ok(())
    }
}

impl Error for RunError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.source.as_ref().map(|source| source as &dyn Error)
    }
}

/// The binary awaits this operation to completion. Dropping its future is not
/// an advertised cleanup protocol; the guard only provides a panic fallback.
pub(crate) async fn run(
    mut command: Command,
    timeout: Duration,
    grace: Duration,
) -> Result<Outcome, RunError> {
    let deadline = Instant::now()
        .checked_add(timeout)
        .ok_or_else(|| RunError::state("configuration", "timeout exceeds the monotonic clock"))?;
    if Instant::now().checked_add(grace).is_none() {
        return Err(RunError::state(
            "configuration",
            "grace period exceeds the monotonic clock",
        ));
    }
    let parent = getppid();
    let mut signals = Signals::install()?;
    command
        .stdin(Stdio::null())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .process_group(0);
    let child = command
        .spawn()
        .map_err(|source| RunError::io("spawn", "could not start the command", source))?;
    let mut owned = OwnedChild::new(child);

    let trigger = monitor(&mut owned, &mut signals, parent, deadline).await;
    // Cleanup failure takes precedence over the command's status or trigger:
    // a successful command with an unconfirmed group is not successful cleanup.
    let status = owned.cleanup(&mut signals, grace).await?;
    match trigger? {
        Trigger::Exited => Ok(Outcome::Exited(status)),
        Trigger::TimedOut => Ok(Outcome::TimedOut),
        Trigger::Interrupted(number) => Ok(Outcome::Interrupted(number)),
        Trigger::ParentGone => Ok(Outcome::ParentGone),
    }
}

enum Trigger {
    Exited,
    TimedOut,
    Interrupted(i32),
    ParentGone,
}

struct Signals {
    interrupt: Signal,
    terminate: Signal,
    hangup: Signal,
    child: Signal,
}

impl Signals {
    fn install() -> Result<Self, RunError> {
        fn install(kind: SignalKind) -> Result<Signal, RunError> {
            signal(kind).map_err(|source| {
                RunError::io(
                    "signal setup",
                    "could not install shutdown handling",
                    source,
                )
            })
        }

        Ok(Self {
            interrupt: install(SignalKind::interrupt())?,
            terminate: install(SignalKind::terminate())?,
            hangup: install(SignalKind::hangup())?,
            // Replaces inherited SIGCHLD=SIG_IGN so the child is not
            // automatically reaped. This stream never calls wait/waitpid.
            child: install(SignalKind::child())?,
        })
    }

    async fn interruption(&mut self) -> i32 {
        tokio::select! {
            _ = self.interrupt.recv() => ProcessSignal::INT.as_raw(),
            _ = self.terminate.recv() => ProcessSignal::TERM.as_raw(),
            _ = self.hangup.recv() => ProcessSignal::HUP.as_raw(),
        }
    }
}

async fn monitor(
    child: &mut OwnedChild,
    signals: &mut Signals,
    parent: Option<Pid>,
    deadline: Instant,
) -> Result<Trigger, RunError> {
    loop {
        if child.has_exited()? {
            return Ok(Trigger::Exited);
        }
        if getppid() != parent {
            return Ok(Trigger::ParentGone);
        }
        tokio::select! {
            biased;
            _ = signals.interrupt.recv() => return Ok(Trigger::Interrupted(ProcessSignal::INT.as_raw())),
            _ = signals.terminate.recv() => return Ok(Trigger::Interrupted(ProcessSignal::TERM.as_raw())),
            _ = signals.hangup.recv() => return Ok(Trigger::Interrupted(ProcessSignal::HUP.as_raw())),
            _ = sleep_until(deadline) => return Ok(Trigger::TimedOut),
            _ = signals.child.recv() => {},
            _ = sleep(POLL_INTERVAL) => {},
        }
    }
}

/// `child: Some` means that no owned code has reaped the direct child. Only
/// this state may send destructive signals to its PID and original group.
struct OwnedChild {
    child: Option<Child>,
    pid: Pid,
}

impl OwnedChild {
    fn new(child: Child) -> Self {
        Self {
            pid: Pid::from_child(&child),
            child: Some(child),
        }
    }

    fn has_exited(&mut self) -> Result<bool, RunError> {
        if self.child.is_none() {
            return Err(RunError::state(
                "observation",
                "child ownership is no longer available",
            ));
        }
        match observe_exit(self.pid) {
            Ok(exited) => Ok(exited),
            Err(source) => {
                if source == Errno::CHILD {
                    // Unexpected external reaping destroys the identity pin.
                    // Never signal this numeric ID after that observation.
                    self.child.take();
                }
                Err(RunError::io(
                    "observation",
                    "could not observe the unreaped command",
                    source,
                ))
            }
        }
    }

    fn signal_group(&mut self, signal: ProcessSignal) -> Result<(), RunError> {
        self.has_exited()?;
        ignore_absent(kill_process_group(self.pid, signal)).map_err(|source| {
            RunError::io(
                "cleanup",
                "could not signal the owned process group",
                source,
            )
        })
    }

    fn kill(&mut self) -> Result<(), RunError> {
        // Signal the group while its original leader's unreaped PID still
        // pins its identity. Also kill that exact child if it changed groups.
        let group = self.signal_group(ProcessSignal::KILL);
        if self.child.is_some() {
            let direct =
                ignore_absent(kill_process(self.pid, ProcessSignal::KILL)).map_err(|source| {
                    RunError::io("cleanup", "could not kill the owned command", source)
                });
            group.and(direct)
        } else {
            group
        }
    }

    async fn cleanup(
        &mut self,
        signals: &mut Signals,
        grace: Duration,
    ) -> Result<ExitStatus, RunError> {
        let term_error = self.signal_group(ProcessSignal::TERM).err();
        if self.child.is_none() {
            return Err(term_error.unwrap_or_else(|| {
                RunError::state("cleanup", "child identity was lost before cleanup")
            }));
        }
        // A zombie leader can keep a group-existence probe positive, so an
        // early 'group empty' inference here would be unsound. A second user
        // interruption explicitly skips the remaining cooperative grace.
        tokio::select! {
            _ = sleep(grace) => {},
            _ = signals.interruption() => {},
        }
        let kill_error = self.kill().err();
        let deadline = Instant::now() + FINAL_CLEANUP_BUDGET;
        while !self.has_exited()? {
            if Instant::now() >= deadline {
                return Err(kill_error.or(term_error).unwrap_or_else(|| {
                    RunError::state(
                        "cleanup",
                        "command did not exit after SIGKILL; cleanup is unconfirmed",
                    )
                }));
            }
            sleep(POLL_INTERVAL).await;
        }
        let mut child = self
            .child
            .take()
            .ok_or_else(|| RunError::state("reap", "child identity was lost before reaping"))?;
        // WNOWAIT just proved this is nonblocking. Taking the child first
        // permanently disables every destructive-signal path, including Drop.
        let status = child
            .wait()
            .map_err(|source| RunError::io("reap", "could not reap the exited command", source))?;
        if let Err(absence_error) = (RetiredGroup { pid: self.pid }).wait_absent(deadline).await {
            return Err(kill_error.or(term_error).unwrap_or(absence_error));
        }
        // Darwin returns EPERM when a group contains only the unreaped zombie
        // leader. Do not normalize permission failures on their own: successful
        // reaping plus observed group absence is what proves cleanup here.
        Ok(status)
    }
}

impl Drop for OwnedChild {
    fn drop(&mut self) {
        if self.child.is_none() {
            return;
        }
        // Best effort only: SIGKILL of this wrapper, aborting panics, escaped
        // sessions, and uninterruptible kernel waits are not containable here.
        let _ = self.kill();
        if self.child.is_none() {
            return;
        }
        let deadline = std::time::Instant::now() + EMERGENCY_REAP_BUDGET;
        loop {
            match self.has_exited() {
                Ok(true) => {
                    if let Some(mut child) = self.child.take() {
                        let _ = child.wait();
                    }
                    return;
                }
                Ok(false) if std::time::Instant::now() < deadline => {
                    std::thread::sleep(POLL_INTERVAL);
                }
                _ => return,
            }
        }
    }
}

/// Reaping consumes signaling authority. This type can only observe absence.
struct RetiredGroup {
    pid: Pid,
}

impl RetiredGroup {
    async fn wait_absent(self, deadline: Instant) -> Result<(), RunError> {
        loop {
            match test_kill_process_group(self.pid) {
                Err(Errno::SRCH) => return Ok(()),
                // Darwin can report EPERM for a group made up of zombies.
                // Neither it nor EINTR establishes absence; keep observing.
                Ok(()) | Err(Errno::PERM | Errno::INTR) => {}
                Err(source) => {
                    return Err(RunError::io(
                        "cleanup observation",
                        "could not confirm process-group absence",
                        source,
                    ));
                }
            }
            if Instant::now() >= deadline {
                return Err(RunError::state(
                    "cleanup observation",
                    "process group still exists after SIGKILL; cleanup is unconfirmed",
                ));
            }
            sleep(POLL_INTERVAL).await;
        }
    }
}

fn observe_exit(pid: Pid) -> Result<bool, Errno> {
    match waitid(
        WaitId::Pid(pid),
        WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT,
    ) {
        Ok(status) => Ok(status.is_some()),
        Err(Errno::INTR) => Ok(false),
        Err(source) => Err(source),
    }
}

fn ignore_absent(result: Result<(), Errno>) -> Result<(), Errno> {
    match result {
        Err(Errno::SRCH) => Ok(()),
        result => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn exited_leader_cleanup_depends_on_absence_not_zombie_signal_errors() {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "exit 17"]);
        let outcome = run(command, Duration::from_secs(3), Duration::ZERO)
            .await
            .unwrap();
        assert!(matches!(outcome, Outcome::Exited(status) if status.code() == Some(17)));
    }
}
