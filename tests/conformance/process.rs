use std::{
    ffi::OsStr,
    fmt,
    io::{self, Read},
    path::Path,
    process::{Child, Command, ExitStatus, Output, Stdio},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
    thread::{self, JoinHandle, ThreadId},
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

type OutputReader = JoinHandle<io::Result<BoundedOutput>>;

static TRACKED_PROCESS_CLEANUPS: OnceLock<Mutex<Vec<TrackedProcessCleanup>>> = OnceLock::new();

#[derive(Debug)]
struct TrackedProcessCleanup {
    thread_id: ThreadId,
    thread: JoinHandle<()>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ObservedProcessCleanup {
    pub(super) spawned_processes: usize,
    pub(super) live_processes: usize,
    pub(super) pending_reaper: bool,
}

#[derive(Debug)]
pub(super) struct TrackedTestProcess {
    child: Option<Child>,
    stdout_thread: Option<OutputReader>,
    stderr_thread: Option<OutputReader>,
    metrics: ScenarioMetrics,
    active: bool,
    pending_cleanup: Option<Arc<AtomicBool>>,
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
            if name.to_string_lossy().starts_with("PISCT_") {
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
            if name.to_string_lossy().starts_with("PISCT_") {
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
        let stdout = match child.stdout.take() {
            Some(stdout) => stdout,
            None => {
                let reaped = kill_and_wait_after_incomplete_spawn(child);
                return Err(format!(
                    "tracked test process was spawned without stdout; cleanup_pending={}",
                    !reaped
                ));
            }
        };
        let stderr = match child.stderr.take() {
            Some(stderr) => stderr,
            None => {
                let reaped = kill_and_wait_after_incomplete_spawn(child);
                return Err(format!(
                    "tracked test process was spawned without stderr; cleanup_pending={}",
                    !reaped
                ));
            }
        };
        let stdout_thread = thread::spawn(move || read_bounded_output(stdout));
        let stderr_thread = thread::spawn(move || read_bounded_output(stderr));
        metrics.process_started();
        Ok(Self {
            child: Some(child),
            stdout_thread: Some(stdout_thread),
            stderr_thread: Some(stderr_thread),
            metrics,
            active: true,
            pending_cleanup: None,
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
                let (stdout, stderr, output_detail, pending_readers) = self.take_output();
                self.child.take();
                self.finish_cleanup(pending_readers);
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
        let (stdout, stderr, output_detail, pending_readers) = self.take_output();
        self.finish_cleanup(pending_readers);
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

    fn take_output(&mut self) -> (Vec<u8>, Vec<u8>, Option<String>, Vec<OutputReader>) {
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
            [self.stdout_thread.take(), self.stderr_thread.take()]
                .into_iter()
                .flatten()
                .collect(),
        )
    }

    fn finish_cleanup(&mut self, pending_readers: Vec<OutputReader>) {
        if self.child.is_none() && pending_readers.is_empty() {
            self.mark_stopped();
            return;
        }
        let metrics = self.active.then(|| {
            self.active = false;
            self.metrics.clone()
        });
        self.pending_cleanup = Some(retain_tracked_process_cleanup(
            self.child.take(),
            pending_readers,
            metrics,
        ));
    }

    fn mark_stopped(&mut self) {
        if self.active {
            self.metrics.process_stopped();
            self.active = false;
        }
    }

    fn cleanup_snapshot(&self) -> ObservedProcessCleanup {
        let pending_cleanup = self
            .pending_cleanup
            .as_ref()
            .is_some_and(|pending| pending.load(Ordering::Acquire));
        let snapshot = self.metrics.snapshot();
        ObservedProcessCleanup {
            spawned_processes: usize::try_from(snapshot.process_total).unwrap_or(usize::MAX),
            live_processes: usize::try_from(snapshot.process_live).unwrap_or(usize::MAX),
            pending_reaper: self.child.is_some()
                || self.stdout_thread.is_some()
                || self.stderr_thread.is_some()
                || pending_cleanup,
        }
    }

    fn process_error(&mut self, detail: String) -> TrackedTestProcessError {
        let (stdout, stderr, output_detail, pending_readers) = self.take_output();
        self.finish_cleanup(pending_readers);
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
        if self.child.is_some() && self.kill_and_reap().0.is_ok() {
            self.child.take();
        }
        if self.active
            || self.child.is_some()
            || self.stdout_thread.is_some()
            || self.stderr_thread.is_some()
        {
            let (_, _, _, pending_readers) = self.take_output();
            self.finish_cleanup(pending_readers);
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
    thread: &mut Option<OutputReader>,
    deadline: Instant,
) -> (BoundedOutput, Option<String>) {
    let Some(reader) = thread.as_ref() else {
        return (
            BoundedOutput { bytes: Vec::new() },
            Some(format!("tracked test process {name} reader was absent")),
        );
    };
    while !reader.is_finished() && Instant::now() < deadline {
        thread::park_timeout(
            deadline
                .saturating_duration_since(Instant::now())
                .min(Duration::from_millis(5)),
        );
    }
    if !reader.is_finished() {
        return (
            BoundedOutput { bytes: Vec::new() },
            Some(format!(
                "tracked test process {name} reader did not finish within {FORCED_EXIT_TIMEOUT:?}"
            )),
        );
    }
    let reader = thread
        .take()
        .expect("finished tracked output reader remains present");
    match reader.join() {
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

fn kill_and_wait_after_incomplete_spawn(mut child: Child) -> bool {
    let _ = child.kill();
    let deadline = Instant::now() + FORCED_EXIT_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return true,
            Ok(None) if Instant::now() < deadline => {
                thread::park_timeout(Duration::from_millis(5));
            }
            Ok(None) | Err(_) => {
                drop(retain_tracked_process_cleanup(
                    Some(child),
                    Vec::new(),
                    None,
                ));
                return false;
            }
        }
    }
}

fn retain_tracked_process_cleanup(
    child: Option<Child>,
    readers: Vec<OutputReader>,
    metrics: Option<ScenarioMetrics>,
) -> Arc<AtomicBool> {
    let (registered, registration) = mpsc::sync_channel(0);
    let pending = Arc::new(AtomicBool::new(true));
    let background_pending = pending.clone();
    let cleanup = thread::spawn(move || {
        let _ = registration.recv();
        if let Some(mut child) = child {
            let _ = child.kill();
            loop {
                match child.try_wait() {
                    Ok(Some(_)) => break,
                    Ok(None) | Err(_) => thread::park_timeout(Duration::from_millis(5)),
                }
            }
        }
        for reader in readers {
            while !reader.is_finished() {
                thread::park_timeout(Duration::from_millis(5));
            }
            let _ = reader.join();
        }
        if let Some(metrics) = metrics {
            metrics.process_stopped();
        }
        background_pending.store(false, Ordering::Release);
        release_tracked_process_cleanup(thread::current().id());
    });
    let thread_id = cleanup.thread().id();
    let mut cleanups = tracked_process_cleanups()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    reap_finished_tracked_process_cleanups(&mut cleanups);
    cleanups.push(TrackedProcessCleanup {
        thread_id,
        thread: cleanup,
    });
    drop(cleanups);
    let _ = registered.send(());
    pending
}

fn tracked_process_cleanups() -> &'static Mutex<Vec<TrackedProcessCleanup>> {
    TRACKED_PROCESS_CLEANUPS.get_or_init(|| Mutex::new(Vec::new()))
}

fn reap_finished_tracked_process_cleanups(cleanups: &mut Vec<TrackedProcessCleanup>) {
    let mut index = 0;
    while index < cleanups.len() {
        if cleanups[index].thread.is_finished() {
            let cleanup = cleanups.swap_remove(index);
            let _ = cleanup.thread.join();
        } else {
            index += 1;
        }
    }
}

fn release_tracked_process_cleanup(thread_id: ThreadId) {
    let mut cleanups = tracked_process_cleanups()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(index) = cleanups
        .iter()
        .position(|cleanup| cleanup.thread_id == thread_id)
    {
        drop(cleanups.swap_remove(index));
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
        Self::spawn_executable(fixture, Path::new(env!("CARGO_BIN_EXE_pisct-mcp")))
    }

    pub(crate) fn spawn_executable(
        fixture: &ScenarioFixture,
        executable: &Path,
    ) -> Result<Self, HarnessError> {
        Self::spawn_with_metrics(
            executable,
            fixture.root(),
            fixture.database(),
            fixture.metrics(),
        )
    }

    fn spawn_with_metrics(
        executable: &Path,
        working_directory: &Path,
        database: &Path,
        metrics: ScenarioMetrics,
    ) -> Result<Self, HarnessError> {
        let spawned_at = Instant::now();
        let mut command = Command::new(executable);
        command
            .arg("serve")
            .current_dir(working_directory)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("PISCT_") {
                command.env_remove(name);
            }
        }
        command
            .env("PISCT_COORDINATION_DB", database)
            .env("PISCT_DASHBOARD_ADDR", "127.0.0.1:0");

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
