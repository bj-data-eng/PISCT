use std::{
    ffi::OsStr,
    fmt,
    io::{self, Read},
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
pub(super) const MAX_TRACKED_DIAGNOSTIC_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ObservedProcessCleanup {
    pub(super) spawned_processes: usize,
    pub(super) live_processes: usize,
    pub(super) pending_reaper: bool,
}

#[derive(Debug)]
pub(super) struct TrackedTestProcess {
    child: Option<Child>,
    stdout_thread: Option<JoinHandle<io::Result<BoundedOutput>>>,
    stderr_thread: Option<JoinHandle<io::Result<BoundedOutput>>>,
    metrics: ScenarioMetrics,
    active: bool,
}

#[derive(Debug)]
struct BoundedOutput {
    bytes: Vec<u8>,
}

#[derive(Debug)]
pub(super) enum TrackedTestProcessError {
    Timeout {
        timeout: Duration,
        status: ExitStatus,
        stdout: Vec<u8>,
        stderr: Vec<u8>,
        cleanup: ObservedProcessCleanup,
    },
    Process {
        detail: String,
        stdout: Vec<u8>,
        stderr: Vec<u8>,
        cleanup: ObservedProcessCleanup,
    },
}

impl fmt::Display for TrackedTestProcessError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Timeout {
                timeout,
                status,
                stdout,
                stderr,
                cleanup,
            } => write!(
                formatter,
                "tracked test process exceeded {timeout:?} and was killed and reaped as {status}; cleanup={cleanup:?}\nstdout (bounded to {MAX_TRACKED_DIAGNOSTIC_BYTES} bytes):\n{}\nstderr (bounded to {MAX_TRACKED_DIAGNOSTIC_BYTES} bytes):\n{}",
                String::from_utf8_lossy(stdout),
                String::from_utf8_lossy(stderr)
            ),
            Self::Process {
                detail,
                stdout,
                stderr,
                cleanup,
            } => write!(
                formatter,
                "{detail}; cleanup={cleanup:?}\nstdout (bounded to {MAX_TRACKED_DIAGNOSTIC_BYTES} bytes):\n{}\nstderr (bounded to {MAX_TRACKED_DIAGNOSTIC_BYTES} bytes):\n{}",
                String::from_utf8_lossy(stdout),
                String::from_utf8_lossy(stderr)
            ),
        }
    }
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
        Self::spawn_command(command, metrics)
    }

    pub(super) fn spawn_executable(
        executable: &Path,
        working_directory: &Path,
        arguments: &[&str],
        environment: &[(&str, &OsStr)],
        metrics: ScenarioMetrics,
    ) -> Result<Self, String> {
        let mut command = Command::new(executable);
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
        Self::spawn_command(command, metrics)
    }

    fn spawn_command(mut command: Command, metrics: ScenarioMetrics) -> Result<Self, String> {
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command
            .spawn()
            .map_err(|error| format!("failed to spawn tracked test process: {error}"))?;
        let stdout = child.stdout.take().ok_or_else(|| {
            kill_and_wait_after_incomplete_spawn(&mut child);
            "tracked test process was spawned without stdout".to_owned()
        })?;
        let stderr = child.stderr.take().ok_or_else(|| {
            kill_and_wait_after_incomplete_spawn(&mut child);
            "tracked test process was spawned without stderr".to_owned()
        })?;
        let stdout_thread = thread::spawn(move || read_bounded_output(stdout));
        let stderr_thread = thread::spawn(move || read_bounded_output(stderr));
        metrics.process_started();
        Ok(Self {
            child: Some(child),
            stdout_thread: Some(stdout_thread),
            stderr_thread: Some(stderr_thread),
            metrics,
            active: true,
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

    pub(super) fn finish_with_timeout(
        mut self,
        timeout: Duration,
    ) -> Result<(Output, ObservedProcessCleanup), TrackedTestProcessError> {
        let deadline = Instant::now() + timeout;
        let status = loop {
            if self.child.is_none() {
                return Err(
                    self.process_error("tracked test process was already reaped".to_owned())
                );
            }
            let child = self
                .child
                .as_mut()
                .expect("tracked child was checked before status polling");
            match child.try_wait() {
                Ok(Some(status)) => break Ok(status),
                Ok(None) if Instant::now() < deadline => {
                    thread::park_timeout(Duration::from_millis(5));
                }
                Ok(None) => break Err(None),
                Err(error) => {
                    break Err(Some(format!(
                        "failed to inspect tracked test process: {error}"
                    )));
                }
            }
        };

        match status {
            Ok(status) => self.complete(status),
            Err(detail) => {
                let (status, cleanup_detail) = self.kill_and_reap();
                let status = match status {
                    Ok(status) => status,
                    Err(reap_error) => {
                        return Err(self.process_error(match detail {
                            Some(detail) => format!("{detail}; {reap_error}"),
                            None => reap_error,
                        }));
                    }
                };
                let (stdout, stderr, output_detail) = self.take_output();
                self.mark_stopped();
                self.child.take();
                let cleanup = self.cleanup_snapshot();
                if detail.is_none() && cleanup_detail.is_none() && output_detail.is_none() {
                    Err(TrackedTestProcessError::Timeout {
                        timeout,
                        status,
                        stdout,
                        stderr,
                        cleanup,
                    })
                } else {
                    let mut details = Vec::new();
                    if let Some(detail) = detail {
                        details.push(detail);
                    } else {
                        details.push(format!("tracked test process exceeded {timeout:?}"));
                    }
                    if let Some(detail) = cleanup_detail {
                        details.push(detail);
                    }
                    if let Some(detail) = output_detail {
                        details.push(detail);
                    }
                    Err(TrackedTestProcessError::Process {
                        detail: details.join("; "),
                        stdout,
                        stderr,
                        cleanup,
                    })
                }
            }
        }
    }

    fn complete(
        mut self,
        status: ExitStatus,
    ) -> Result<(Output, ObservedProcessCleanup), TrackedTestProcessError> {
        self.child.take();
        let (stdout, stderr, output_detail) = self.take_output();
        self.mark_stopped();
        let cleanup = self.cleanup_snapshot();
        if let Some(detail) = output_detail {
            return Err(TrackedTestProcessError::Process {
                detail,
                stdout,
                stderr,
                cleanup,
            });
        }
        Ok((
            Output {
                status,
                stdout,
                stderr,
            },
            cleanup,
        ))
    }

    fn kill_and_reap(&mut self) -> (Result<ExitStatus, String>, Option<String>) {
        let child = self
            .child
            .as_mut()
            .expect("tracked child exists while kill and reap runs");
        let kill_error = child
            .kill()
            .err()
            .map(|error| format!("failed to kill tracked test process: {error}"));
        let forced_deadline = Instant::now() + FORCED_EXIT_TIMEOUT;
        loop {
            match child.try_wait() {
                Ok(Some(status)) => return (Ok(status), kill_error),
                Ok(None) if Instant::now() < forced_deadline => {
                    thread::park_timeout(Duration::from_millis(5));
                }
                Ok(None) => {
                    return (
                        Err(format!(
                            "killed tracked test process did not report exit within {FORCED_EXIT_TIMEOUT:?}"
                        )),
                        kill_error,
                    );
                }
                Err(error) => {
                    return (
                        Err(format!(
                            "failed to reap killed tracked test process: {error}"
                        )),
                        kill_error,
                    );
                }
            }
        }
    }

    fn take_output(&mut self) -> (Vec<u8>, Vec<u8>, Option<String>) {
        let deadline = Instant::now() + FORCED_EXIT_TIMEOUT;
        let (stdout, stdout_error) =
            take_bounded_reader("stdout", &mut self.stdout_thread, deadline);
        let (stderr, stderr_error) =
            take_bounded_reader("stderr", &mut self.stderr_thread, deadline);
        let detail = [stdout_error, stderr_error]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>();
        (
            stdout.bytes,
            stderr.bytes,
            (!detail.is_empty()).then(|| detail.join("; ")),
        )
    }

    fn mark_stopped(&mut self) {
        if self.active {
            self.metrics.process_stopped();
            self.active = false;
        }
    }

    fn cleanup_snapshot(&self) -> ObservedProcessCleanup {
        let snapshot = self.metrics.snapshot();
        ObservedProcessCleanup {
            spawned_processes: usize::try_from(snapshot.process_total).unwrap_or(usize::MAX),
            live_processes: usize::try_from(snapshot.process_live).unwrap_or(usize::MAX),
            pending_reaper: self.child.is_some(),
        }
    }

    fn process_error(&mut self, detail: String) -> TrackedTestProcessError {
        let (stdout, stderr, output_detail) = self.take_output();
        self.mark_stopped();
        let cleanup = self.cleanup_snapshot();
        TrackedTestProcessError::Process {
            detail: output_detail.map_or(detail.clone(), |output| format!("{detail}; {output}")),
            stdout,
            stderr,
            cleanup,
        }
    }
}

impl Drop for TrackedTestProcess {
    fn drop(&mut self) {
        if self.child.is_some() {
            let _ = self.kill_and_reap();
            self.child.take();
            self.mark_stopped();
        }
    }
}

fn read_bounded_output(mut reader: impl Read) -> io::Result<BoundedOutput> {
    let mut bytes = Vec::new();
    let mut chunk = [0_u8; 8192];
    loop {
        let read = reader.read(&mut chunk)?;
        if read == 0 {
            return Ok(BoundedOutput { bytes });
        }
        if read >= MAX_TRACKED_DIAGNOSTIC_BYTES {
            bytes.clear();
            bytes.extend_from_slice(&chunk[read - MAX_TRACKED_DIAGNOSTIC_BYTES..read]);
            continue;
        }
        let overflow = bytes
            .len()
            .saturating_add(read)
            .saturating_sub(MAX_TRACKED_DIAGNOSTIC_BYTES);
        if overflow > 0 {
            bytes.drain(..overflow);
        }
        bytes.extend_from_slice(&chunk[..read]);
    }
}

fn take_bounded_reader(
    name: &str,
    thread: &mut Option<JoinHandle<io::Result<BoundedOutput>>>,
    deadline: Instant,
) -> (BoundedOutput, Option<String>) {
    let Some(thread) = thread.take() else {
        return (
            BoundedOutput { bytes: Vec::new() },
            Some(format!("tracked test process {name} reader was absent")),
        );
    };
    while !thread.is_finished() && Instant::now() < deadline {
        thread::park_timeout(
            deadline
                .saturating_duration_since(Instant::now())
                .min(Duration::from_millis(5)),
        );
    }
    if !thread.is_finished() {
        return (
            BoundedOutput { bytes: Vec::new() },
            Some(format!(
                "tracked test process {name} reader did not finish within {FORCED_EXIT_TIMEOUT:?}"
            )),
        );
    }
    match thread.join() {
        Ok(Ok(output)) => (output, None),
        Ok(Err(error)) => (
            BoundedOutput { bytes: Vec::new() },
            Some(format!(
                "failed to drain tracked test process {name}: {error}"
            )),
        ),
        Err(_) => (
            BoundedOutput { bytes: Vec::new() },
            Some(format!("tracked test process {name} reader panicked")),
        ),
    }
}

fn kill_and_wait_after_incomplete_spawn(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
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
        ffi::OsStr,
        fs,
        process::{Command, Stdio},
        thread,
        time::{Duration, Instant},
    };

    use super::{
        MAX_TRACKED_DIAGNOSTIC_BYTES, McpProcess, TrackedTestProcess, TrackedTestProcessError,
        force_reap, poll_until_reaped, spawn_background_reaper,
    };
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

    #[test]
    fn tracked_test_process_fixture() {
        let Some(mode) = std::env::var_os("SURGEIST_TRACKED_TEST_PROCESS_FIXTURE") else {
            return;
        };
        if mode == OsStr::new("timeout") {
            let chunk = "x".repeat(MAX_TRACKED_DIAGNOSTIC_BYTES * 2);
            println!("timeout-stdout:{chunk}");
            eprintln!("timeout-stderr:{chunk}");
            thread::park_timeout(Duration::from_secs(30));
        } else {
            println!("normal-stdout");
            eprintln!("normal-stderr");
        }
    }

    fn tracked_fixture_process(mode: &str, metrics: ScenarioMetrics) -> TrackedTestProcess {
        let mut command = Command::new(std::env::current_exe().expect("current test executable"));
        command
            .arg("--exact")
            .arg("conformance::process::tests::tracked_test_process_fixture")
            .arg("--nocapture")
            .env("SURGEIST_TRACKED_TEST_PROCESS_FIXTURE", mode);
        TrackedTestProcess::spawn_command(command, metrics).expect("tracked fixture child")
    }

    #[test]
    fn tracked_test_process_timeout_kills_reaps_and_reports_bounded_diagnostics() {
        let metrics = ScenarioMetrics::new();
        let fixture = ScenarioFixture::new_with_retention(
            "tracked-test-process-timeout",
            false,
            metrics.clone(),
        )
        .expect("timeout fixture");
        fs::write(fixture.root().join("pending-artifact"), b"pending").expect("timeout artifact");
        let process = tracked_fixture_process("timeout", metrics.clone());
        let started = Instant::now();

        let error = process
            .finish_with_timeout(Duration::from_millis(100))
            .expect_err("non-exiting child must time out");

        assert!(started.elapsed() < Duration::from_secs(2), "{error:?}");
        let TrackedTestProcessError::Timeout {
            stdout,
            stderr,
            cleanup,
            ..
        } = error
        else {
            panic!("expected typed timeout, got {error:?}");
        };
        assert!(stdout.len() <= MAX_TRACKED_DIAGNOSTIC_BYTES);
        assert!(stderr.len() <= MAX_TRACKED_DIAGNOSTIC_BYTES);
        assert!(String::from_utf8_lossy(&stdout).contains('x'));
        assert!(String::from_utf8_lossy(&stderr).contains('x'));
        assert_eq!(cleanup.live_processes, 0);
        assert!(!cleanup.pending_reaper);
        let snapshot = metrics.snapshot();
        assert_eq!(snapshot.process_total, 1);
        assert_eq!(snapshot.process_live, 0);
        let root = fixture.cleanup().expect("timeout fixture cleanup");
        assert!(!root.exists(), "timeout fixture or artifact remained");
    }

    #[test]
    fn tracked_test_process_normal_exit_captures_status_and_both_output_streams() {
        let metrics = ScenarioMetrics::new();
        let process = tracked_fixture_process("normal", metrics.clone());

        let (output, cleanup) = process
            .finish_with_timeout(Duration::from_secs(2))
            .expect("normal child finishes");

        assert!(output.status.success(), "{output:?}");
        assert!(String::from_utf8_lossy(&output.stdout).contains("normal-stdout"));
        assert!(String::from_utf8_lossy(&output.stderr).contains("normal-stderr"));
        assert_eq!(cleanup.live_processes, 0);
        assert!(!cleanup.pending_reaper);
        assert_eq!(metrics.snapshot().process_live, 0);
    }
}
