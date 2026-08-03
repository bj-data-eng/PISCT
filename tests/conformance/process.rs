use std::{
    ffi::OsStr,
    path::Path,
    process::{Child, Command, ExitStatus, Output, Stdio},
    sync::mpsc::{self, Receiver, Sender},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use super::{
    client::{McpClient, start_client_transport},
    error::{FailureClass, HarnessError},
    fixture::ScenarioFixture,
    metrics::ScenarioMetrics,
};

const PROCESS_TIMEOUT: Duration = Duration::from_secs(10);
const FORCED_EXIT_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ObservedProcessCleanup {
    pub(super) spawned_processes: usize,
    pub(super) live_processes: usize,
    pub(super) pending_reaper: bool,
}

#[derive(Debug)]
pub(super) struct TrackedTestProcess {
    child: Option<Child>,
    metrics: ScenarioMetrics,
}

impl TrackedTestProcess {
    pub(super) fn spawn(
        working_directory: &Path,
        arguments: &[&str],
        environment: &[(&str, &OsStr)],
        metrics: ScenarioMetrics,
    ) -> Result<Self, String> {
        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        let mut command = Command::new(cargo);
        command
            .args(arguments)
            .current_dir(working_directory)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("SURGEIST_") {
                command.env_remove(name);
            }
        }
        for (name, value) in environment {
            command.env(name, value);
        }
        let child = command
            .spawn()
            .map_err(|error| format!("failed to spawn tracked test process: {error}"))?;
        metrics.process_started();
        Ok(Self {
            child: Some(child),
            metrics,
        })
    }

    pub(super) fn is_running(&mut self) -> Result<bool, String> {
        self.child
            .as_mut()
            .ok_or_else(|| "tracked test process was already reaped".to_owned())?
            .try_wait()
            .map(|status| status.is_none())
            .map_err(|error| format!("failed to inspect tracked test process: {error}"))
    }

    pub(super) fn finish(mut self) -> Result<(Output, ObservedProcessCleanup), String> {
        let child = self
            .child
            .take()
            .ok_or_else(|| "tracked test process was already reaped".to_owned())?;
        let output = child.wait_with_output();
        self.metrics.process_stopped();
        let output =
            output.map_err(|error| format!("failed to reap tracked test process: {error}"))?;
        let snapshot = self.metrics.snapshot();
        Ok((
            output,
            ObservedProcessCleanup {
                spawned_processes: usize::try_from(snapshot.process_total).unwrap_or(usize::MAX),
                live_processes: usize::try_from(snapshot.process_live).unwrap_or(usize::MAX),
                pending_reaper: self.child.is_some(),
            },
        ))
    }
}

impl Drop for TrackedTestProcess {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
            self.metrics.process_stopped();
        }
    }
}

#[derive(Debug)]
pub(crate) struct McpProcess {
    child: Option<Child>,
    client: McpClient,
    stdout_thread: Option<JoinHandle<()>>,
    stderr_thread: Option<JoinHandle<()>>,
    metrics: ScenarioMetrics,
    active: bool,
    deferred_reaper_gate: Option<Receiver<()>>,
}

impl McpProcess {
    pub(crate) fn spawn(fixture: &ScenarioFixture) -> Result<Self, HarnessError> {
        Self::spawn_with_metrics(fixture.root(), fixture.database(), fixture.metrics())
    }

    fn spawn_with_metrics(
        working_directory: &Path,
        database: &Path,
        metrics: ScenarioMetrics,
    ) -> Result<Self, HarnessError> {
        let spawned_at = Instant::now();
        let mut command = Command::new(env!("CARGO_BIN_EXE_surgeist-agent-mcp"));
        command
            .arg("serve")
            .current_dir(working_directory)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("SURGEIST_") {
                command.env_remove(name);
            }
        }
        command
            .env("SURGEIST_COORDINATION_DB", database)
            .env("SURGEIST_DASHBOARD_ADDR", "127.0.0.1:0");

        let mut child = command.spawn().map_err(|error| {
            HarnessError::new(
                FailureClass::Process,
                format!("failed to start production MCP binary: {error}"),
            )
        })?;
        let stdin = child.stdin.take().ok_or_else(|| {
            HarnessError::new(FailureClass::Harness, "spawned MCP process has no stdin")
        })?;
        let stdout = child.stdout.take().ok_or_else(|| {
            HarnessError::new(FailureClass::Harness, "spawned MCP process has no stdout")
        })?;
        let stderr = child.stderr.take().ok_or_else(|| {
            HarnessError::new(FailureClass::Harness, "spawned MCP process has no stderr")
        })?;
        let transport = start_client_transport(stdin, stdout, stderr, metrics.clone(), spawned_at);
        metrics.process_started();

        Ok(Self {
            child: Some(child),
            client: transport.client,
            stdout_thread: Some(transport.stdout_thread),
            stderr_thread: Some(transport.stderr_thread),
            metrics,
            active: true,
            deferred_reaper_gate: None,
        })
    }

    pub(crate) fn client(&self) -> McpClient {
        self.client.clone()
    }

    pub(super) fn defer_reaping_until_released(&mut self) -> Sender<()> {
        assert!(
            self.child.is_some(),
            "cannot defer reaping without a live child handle"
        );
        let (release, gate) = mpsc::channel();
        assert!(
            self.deferred_reaper_gate.replace(gate).is_none(),
            "deferred reaping was already armed"
        );
        release
    }

    pub(crate) fn close(mut self) -> Result<ExitStatus, HarnessError> {
        self.client.close_stdin();
        let status = match wait_for_exit(
            self.child
                .as_mut()
                .expect("MCP child is present before close"),
        ) {
            Ok(status) => status,
            Err(error) => {
                return Err(self.client.error(error.class, error.detail));
            }
        };
        self.child.take();
        self.join_readers();
        self.mark_stopped();
        if !status.success() {
            return Err(self.client.error(
                FailureClass::Process,
                format!("MCP process exited unsuccessfully: {status}"),
            ));
        }
        Ok(status)
    }

    pub(crate) fn terminate(mut self) -> Result<ExitStatus, HarnessError> {
        let kill_error = self
            .child
            .as_mut()
            .expect("MCP child is present before termination")
            .kill()
            .err();
        self.client.close_stdin();
        let status = match wait_for_exit(
            self.child
                .as_mut()
                .expect("MCP child is present while awaiting termination"),
        ) {
            Ok(status) => status,
            Err(error) => {
                return Err(self.client.error(error.class, error.detail));
            }
        };
        self.child.take();
        self.join_readers();
        self.mark_stopped();
        if let Some(error) = kill_error {
            return Err(self.client.error(
                FailureClass::Process,
                format!(
                    "initial MCP termination request failed as {error}; process exited as {status}"
                ),
            ));
        }
        Ok(status)
    }

    fn join_readers(&mut self) {
        let deadline = Instant::now() + FORCED_EXIT_TIMEOUT;
        if let Some(thread) = self.stdout_thread.take() {
            join_reader_until(thread, deadline);
        }
        if let Some(thread) = self.stderr_thread.take() {
            join_reader_until(thread, deadline);
        }
    }

    fn mark_stopped(&mut self) {
        if self.active {
            self.metrics.process_stopped();
            self.active = false;
        }
    }
}

impl Drop for McpProcess {
    fn drop(&mut self) {
        self.client.close_stdin();
        let reaper_gate = self.deferred_reaper_gate.take();
        let force_deferred_reaping = reaper_gate.is_some() && self.child.is_some();
        let reaped = !force_deferred_reaping && self.child.as_mut().is_none_or(force_reap);
        if reaped {
            self.child.take();
            self.mark_stopped();
        } else if let Some(child) = self.child.take() {
            let metrics = self.metrics.clone();
            self.active = false;
            drop(spawn_background_reaper_after(child, metrics, reaper_gate));
        }
        self.join_readers();
    }
}

fn force_reap(child: &mut Child) -> bool {
    if child.try_wait().ok().flatten().is_some() {
        return true;
    }
    let _ = child.kill();
    poll_until_reaped(FORCED_EXIT_TIMEOUT, || {
        child.try_wait().ok().flatten().is_some()
    })
}

fn poll_until_reaped(timeout: Duration, mut reaped: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if reaped() {
            return true;
        }
        let now = Instant::now();
        if now >= deadline {
            return false;
        }
        thread::park_timeout(
            deadline
                .saturating_duration_since(now)
                .min(Duration::from_millis(5)),
        );
    }
}

fn spawn_background_reaper(child: Child, metrics: ScenarioMetrics) -> JoinHandle<()> {
    spawn_background_reaper_after(child, metrics, None)
}

fn spawn_background_reaper_after(
    mut child: Child,
    metrics: ScenarioMetrics,
    gate: Option<Receiver<()>>,
) -> JoinHandle<()> {
    thread::spawn(move || {
        if let Some(gate) = gate {
            let _ = gate.recv_timeout(PROCESS_TIMEOUT);
        }
        let _ = child.kill();
        if child.wait().is_ok() {
            metrics.process_stopped();
        }
    })
}

fn join_reader_until(thread: JoinHandle<()>, deadline: Instant) {
    while !thread.is_finished() && Instant::now() < deadline {
        thread::park_timeout(Duration::from_millis(5));
    }
    if thread.is_finished() {
        let _ = thread.join();
    }
}

fn wait_for_exit(child: &mut Child) -> Result<ExitStatus, HarnessError> {
    let deadline = Instant::now() + PROCESS_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) if Instant::now() < deadline => thread::park_timeout(Duration::from_millis(5)),
            Ok(None) => {
                child.kill().map_err(|error| {
                    HarnessError::new(
                        FailureClass::Process,
                        format!(
                            "MCP process did not exit within {PROCESS_TIMEOUT:?} and could not be killed: {error}"
                        ),
                    )
                })?;
                let forced_deadline = Instant::now() + FORCED_EXIT_TIMEOUT;
                loop {
                    match child.try_wait() {
                        Ok(Some(status)) => {
                            return Err(HarnessError::new(
                                FailureClass::Timeout,
                                format!(
                                    "MCP process did not exit within {PROCESS_TIMEOUT:?}; killed as {status}"
                                ),
                            ));
                        }
                        Ok(None) if Instant::now() < forced_deadline => {
                            thread::park_timeout(Duration::from_millis(5));
                        }
                        Ok(None) => {
                            return Err(HarnessError::new(
                                FailureClass::Timeout,
                                format!(
                                    "killed MCP process did not report exit within {FORCED_EXIT_TIMEOUT:?}"
                                ),
                            ));
                        }
                        Err(error) => {
                            return Err(HarnessError::new(
                                FailureClass::Process,
                                format!("failed to reap killed MCP process: {error}"),
                            ));
                        }
                    }
                }
            }
            Err(error) => {
                return Err(HarnessError::new(
                    FailureClass::Process,
                    format!("failed to read MCP process status: {error}"),
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        process::{Command, Stdio},
        time::Duration,
    };

    use super::{McpProcess, force_reap, poll_until_reaped, spawn_background_reaper};
    use crate::conformance::ScenarioFixture;
    use crate::conformance::metrics::ScenarioMetrics;

    #[test]
    fn p04_c02_t01_forced_reap_confirms_child_exit_before_cleanup_completes() {
        let metrics = ScenarioMetrics::new();
        let fixture = ScenarioFixture::new_with_retention("forced-reap", false, metrics.clone())
            .expect("fixture");
        let mut process = McpProcess::spawn(&fixture).expect("MCP process");
        let child = process.child.as_mut().expect("tracked MCP child");

        assert!(force_reap(child), "child was not reaped");
        assert!(
            child.try_wait().expect("child status").is_some(),
            "reaped child still appears live"
        );
        drop(process);
        assert_eq!(metrics.snapshot().process_live, 0);
        let root = fixture.cleanup().expect("fixture cleanup");
        assert!(!root.exists(), "fixture remained after child reap");
    }

    #[test]
    fn fallback_reap_poll_returns_at_its_deadline() {
        let mut polls = 0_u8;
        assert!(!poll_until_reaped(Duration::ZERO, || {
            polls = polls.saturating_add(1);
            false
        }));
        assert_eq!(polls, 1);

        assert!(poll_until_reaped(Duration::from_millis(20), || {
            polls = polls.saturating_add(1);
            polls == 3
        }));
        assert_eq!(polls, 3);
    }

    #[test]
    fn background_reaper_owns_child_until_exit_is_confirmed() {
        let metrics = ScenarioMetrics::new();
        let fixture =
            ScenarioFixture::new_with_retention("background-reap", false, metrics.clone())
                .expect("fixture");
        let child = Command::new(env!("CARGO_BIN_EXE_surgeist-agent-mcp"))
            .arg("serve")
            .current_dir(fixture.root())
            .env("SURGEIST_COORDINATION_DB", fixture.database())
            .env("SURGEIST_DASHBOARD_ADDR", "127.0.0.1:0")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("MCP child");
        metrics.process_started();

        spawn_background_reaper(child, metrics.clone())
            .join()
            .expect("background reaper");
        assert_eq!(metrics.snapshot().process_live, 0);
        let root = fixture.cleanup().expect("fixture cleanup");
        assert!(!root.exists(), "fixture remained after background reap");
    }
}
