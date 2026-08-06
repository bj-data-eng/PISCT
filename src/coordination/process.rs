use std::{
    ffi::OsString,
    io,
    path::PathBuf,
    process::{ExitStatus, Stdio},
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

use tokio::{
    io::{AsyncRead, AsyncReadExt},
    process::{Child, Command},
    sync::mpsc,
    task::JoinHandle,
    time::{Instant, timeout_at},
};

#[derive(Clone, Copy)]
pub(super) struct StreamLimit(usize);

impl StreamLimit {
    pub(super) const fn new(bytes: usize) -> Self {
        Self(bytes)
    }
}

pub(super) struct ProcessRequest {
    executable: OsString,
    arguments: Vec<OsString>,
    environment: Vec<(OsString, OsString)>,
    working_directory: PathBuf,
    wall_deadline: Duration,
    stdout_limit: StreamLimit,
    stderr_limit: StreamLimit,
    diagnostic_label: String,
}

impl ProcessRequest {
    pub(super) fn new(
        executable: OsString,
        arguments: Vec<OsString>,
        working_directory: PathBuf,
        wall_deadline: Duration,
        stdout_limit: StreamLimit,
        stderr_limit: StreamLimit,
        diagnostic_label: String,
    ) -> Self {
        Self {
            executable,
            arguments,
            environment: Vec::new(),
            working_directory,
            wall_deadline,
            stdout_limit,
            stderr_limit,
            diagnostic_label,
        }
    }

    pub(super) fn with_environment(mut self, environment: Vec<(OsString, OsString)>) -> Self {
        self.environment = environment;
        self
    }
}

#[derive(Debug)]
pub(super) struct CapturedStream {
    bytes: Vec<u8>,
    truncated: bool,
}

#[derive(Debug, Default)]
struct CaptureState {
    bytes: Vec<u8>,
    truncated: bool,
    drained: bool,
    read_error: Option<io::ErrorKind>,
}

impl CaptureState {
    fn retain(&mut self, bytes: &[u8], limit: StreamLimit) {
        let available = limit.0.saturating_sub(self.bytes.len());
        let retained = available.min(bytes.len());
        self.bytes.extend_from_slice(&bytes[..retained]);
        self.truncated |= retained < bytes.len();
    }

    fn captured(&self) -> CapturedStream {
        CapturedStream {
            bytes: self.bytes.clone(),
            truncated: self.truncated,
        }
    }
}

impl CapturedStream {
    pub(super) fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub(super) const fn truncated(&self) -> bool {
        self.truncated
    }
}

#[derive(Debug)]
pub(super) struct ProcessOutput {
    stdout: CapturedStream,
    stderr: CapturedStream,
}

impl ProcessOutput {
    pub(super) const fn stdout(&self) -> &CapturedStream {
        &self.stdout
    }

    pub(super) const fn stderr(&self) -> &CapturedStream {
        &self.stderr
    }
}

#[derive(Debug)]
pub(super) struct CleanupReport {
    terminator_succeeded: bool,
    direct_child_reaped: bool,
    stdout_drained: bool,
    stderr_drained: bool,
}

impl CleanupReport {
    pub(super) const fn terminator_succeeded(&self) -> bool {
        self.terminator_succeeded
    }

    pub(super) const fn direct_child_reaped(&self) -> bool {
        self.direct_child_reaped
    }

    pub(super) const fn is_complete(&self) -> bool {
        self.terminator_succeeded
            && self.direct_child_reaped
            && self.stdout_drained
            && self.stderr_drained
    }
}

#[derive(Debug)]
pub(super) enum TimeoutCleanup {
    Complete(CleanupReport),
    Incomplete(CleanupReport),
}

#[derive(Debug)]
pub(super) enum ProcessOutcome {
    Success {
        label: String,
        status: ExitStatus,
        output: ProcessOutput,
    },
    NonZeroExit {
        label: String,
        status: ExitStatus,
        output: ProcessOutput,
    },
    SpawnFailure {
        label: String,
        error: io::Error,
    },
    WaitFailure {
        label: String,
        error: io::Error,
        cleanup: CleanupReport,
        output: ProcessOutput,
    },
    OutputFailure {
        label: String,
        cleanup: CleanupReport,
        output: ProcessOutput,
    },
    TimedOut {
        label: String,
        cleanup: TimeoutCleanup,
        output: ProcessOutput,
    },
}

#[derive(Clone, Copy)]
struct ExecutionPolicy {
    terminator_budget: Duration,
    cleanup_budget: Duration,
    terminator: Terminator,
}

const TERMINATOR_BUDGET: Duration = Duration::from_secs(1);
const CLEANUP_BUDGET: Duration = Duration::from_secs(5);

#[derive(Clone, Copy)]
enum Terminator {
    Platform,
    #[cfg(test)]
    Fail,
    #[cfg(test)]
    Hang,
}

pub(super) async fn execute(request: ProcessRequest) -> ProcessOutcome {
    execute_with_policy(
        request,
        ExecutionPolicy {
            terminator_budget: TERMINATOR_BUDGET,
            cleanup_budget: CLEANUP_BUDGET,
            terminator: Terminator::Platform,
        },
    )
    .await
}

#[cfg(test)]
pub(super) async fn execute_with_failed_terminator(request: ProcessRequest) -> ProcessOutcome {
    execute_with_policy(
        request,
        ExecutionPolicy {
            terminator_budget: TERMINATOR_BUDGET,
            cleanup_budget: CLEANUP_BUDGET,
            terminator: Terminator::Fail,
        },
    )
    .await
}

async fn execute_with_policy(request: ProcessRequest, policy: ExecutionPolicy) -> ProcessOutcome {
    let execution_deadline = Instant::now() + request.wall_deadline;
    let ProcessRequest {
        executable,
        arguments,
        environment,
        working_directory,
        stdout_limit,
        stderr_limit,
        diagnostic_label,
        ..
    } = request;

    let mut command = Command::new(executable);
    command
        .args(arguments)
        .envs(environment)
        .current_dir(working_directory)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    configure_process_group(&mut command);

    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            return ProcessOutcome::SpawnFailure {
                label: diagnostic_label,
                error,
            };
        }
    };
    let Some(process_id) = child.id() else {
        return ProcessOutcome::SpawnFailure {
            label: diagnostic_label,
            error: io::Error::other("spawned child has no process identifier"),
        };
    };
    let Some(stdout) = child.stdout.take() else {
        return ProcessOutcome::SpawnFailure {
            label: diagnostic_label,
            error: io::Error::other("spawned child has no stdout pipe"),
        };
    };
    let Some(stderr) = child.stderr.take() else {
        return ProcessOutcome::SpawnFailure {
            label: diagnostic_label,
            error: io::Error::other("spawned child has no stderr pipe"),
        };
    };
    let mut drains = DrainTasks::spawn(stdout, stdout_limit, stderr, stderr_limit);

    match timeout_at(execution_deadline, child.wait()).await {
        Ok(Ok(status)) => {
            if drains.complete_until(execution_deadline).await {
                let output = drains.output();
                if drains.completed_successfully() {
                    if status.success() {
                        ProcessOutcome::Success {
                            label: diagnostic_label,
                            status,
                            output,
                        }
                    } else {
                        ProcessOutcome::NonZeroExit {
                            label: diagnostic_label,
                            status,
                            output,
                        }
                    }
                } else {
                    ProcessOutcome::OutputFailure {
                        label: diagnostic_label,
                        cleanup: drains.report(true, true),
                        output,
                    }
                }
            } else {
                timeout_outcome(
                    diagnostic_label,
                    process_id,
                    &mut child,
                    true,
                    &mut drains,
                    policy,
                    execution_deadline,
                )
                .await
            }
        }
        Ok(Err(error)) => {
            let cleanup_deadline = Instant::now() + policy.cleanup_budget;
            let terminator_deadline =
                (Instant::now() + policy.terminator_budget).min(cleanup_deadline);
            let cleanup = cleanup_process(
                process_id,
                &mut child,
                false,
                &mut drains,
                policy.terminator,
                terminator_deadline,
                cleanup_deadline,
            )
            .await;
            ProcessOutcome::WaitFailure {
                label: diagnostic_label,
                error,
                output: drains.output(),
                cleanup,
            }
        }
        Err(_) => {
            timeout_outcome(
                diagnostic_label,
                process_id,
                &mut child,
                false,
                &mut drains,
                policy,
                execution_deadline,
            )
            .await
        }
    }
}

async fn timeout_outcome(
    label: String,
    process_id: u32,
    child: &mut Child,
    direct_child_reaped: bool,
    drains: &mut DrainTasks,
    policy: ExecutionPolicy,
    timeout_started: Instant,
) -> ProcessOutcome {
    let cleanup_deadline = timeout_started + policy.cleanup_budget;
    let terminator_deadline = (timeout_started + policy.terminator_budget).min(cleanup_deadline);
    let report = cleanup_process(
        process_id,
        child,
        direct_child_reaped,
        drains,
        policy.terminator,
        terminator_deadline,
        cleanup_deadline,
    )
    .await;
    let cleanup = if report.is_complete() {
        TimeoutCleanup::Complete(report)
    } else {
        TimeoutCleanup::Incomplete(report)
    };
    ProcessOutcome::TimedOut {
        label,
        cleanup,
        output: drains.output(),
    }
}

async fn cleanup_process(
    process_id: u32,
    child: &mut Child,
    direct_child_reaped: bool,
    drains: &mut DrainTasks,
    terminator: Terminator,
    terminator_deadline: Instant,
    cleanup_deadline: Instant,
) -> CleanupReport {
    let mut terminator_result = run_terminator(process_id, terminator, terminator_deadline).await;

    let direct_child_reaped = if direct_child_reaped {
        true
    } else {
        reap_direct_child(child, cleanup_deadline).await
    };
    let drains_finished = drains.complete_until(cleanup_deadline).await;
    if !drains_finished {
        drains.abort().await;
    }
    let terminator_reaped = match terminator_result.pending_reap.as_mut() {
        Some(terminator) => matches!(
            timeout_at(cleanup_deadline, terminator.wait()).await,
            Ok(Ok(_))
        ),
        None => true,
    };

    drains.report(
        terminator_result.succeeded && terminator_reaped,
        direct_child_reaped,
    )
}

async fn reap_direct_child(child: &mut Child, deadline: Instant) -> bool {
    let _ = child.start_kill();
    matches!(timeout_at(deadline, child.wait()).await, Ok(Ok(_)))
}

async fn run_terminator(
    process_id: u32,
    terminator_kind: Terminator,
    terminator_deadline: Instant,
) -> TerminatorResult {
    #[cfg(test)]
    if matches!(terminator_kind, Terminator::Fail) {
        return TerminatorResult::failed();
    }

    let mut command = terminator_command(process_id, terminator_kind);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let mut terminator = match command.spawn() {
        Ok(terminator) => terminator,
        Err(_) => return TerminatorResult::failed(),
    };
    match timeout_at(terminator_deadline, terminator.wait()).await {
        Ok(Ok(status)) => TerminatorResult {
            succeeded: status.success(),
            pending_reap: None,
        },
        Ok(Err(_)) => {
            let _ = terminator.start_kill();
            TerminatorResult {
                succeeded: false,
                pending_reap: Some(terminator),
            }
        }
        Err(_) => {
            let _ = terminator.start_kill();
            TerminatorResult {
                succeeded: false,
                pending_reap: Some(terminator),
            }
        }
    }
}

struct TerminatorResult {
    succeeded: bool,
    pending_reap: Option<Child>,
}

impl TerminatorResult {
    const fn failed() -> Self {
        Self {
            succeeded: false,
            pending_reap: None,
        }
    }
}

#[cfg(unix)]
fn configure_process_group(command: &mut Command) {
    use std::os::unix::process::CommandExt as _;

    command.as_std_mut().process_group(0);
}

#[cfg(windows)]
fn configure_process_group(command: &mut Command) {
    use std::os::windows::process::CommandExt as _;

    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    command
        .as_std_mut()
        .creation_flags(CREATE_NEW_PROCESS_GROUP);
}

#[cfg(unix)]
fn terminator_command(process_id: u32, terminator: Terminator) -> Command {
    #[cfg(test)]
    if matches!(terminator, Terminator::Hang) {
        let mut command = Command::new("sh");
        command.args(["-c", "while :; do :; done"]);
        return command;
    }
    let _ = terminator;

    let mut command = Command::new("kill");
    command.arg("-KILL").arg(format!("-{process_id}"));
    command
}

#[cfg(windows)]
fn terminator_command(process_id: u32, terminator: Terminator) -> Command {
    #[cfg(test)]
    if matches!(terminator, Terminator::Hang) {
        let mut command = Command::new("cmd.exe");
        command.args(["/D", "/Q", "/C", "for /L %i in () do @rem"]);
        return command;
    }
    let _ = terminator;

    let mut command = Command::new("taskkill.exe");
    command
        .arg("/PID")
        .arg(process_id.to_string())
        .args(["/T", "/F"]);
    command
}

struct DrainTasks {
    stdout: Option<JoinHandle<()>>,
    stderr: Option<JoinHandle<()>>,
    completion: mpsc::UnboundedReceiver<()>,
    stdout_state: Arc<Mutex<CaptureState>>,
    stderr_state: Arc<Mutex<CaptureState>>,
}

impl DrainTasks {
    fn spawn(
        stdout: impl AsyncRead + Unpin + Send + 'static,
        stdout_limit: StreamLimit,
        stderr: impl AsyncRead + Unpin + Send + 'static,
        stderr_limit: StreamLimit,
    ) -> Self {
        let (completion_sender, completion) = mpsc::unbounded_channel();
        let stdout_state = Arc::new(Mutex::new(CaptureState::default()));
        let stderr_state = Arc::new(Mutex::new(CaptureState::default()));
        let stdout = tokio::spawn(drain_stream(
            stdout,
            stdout_limit,
            Arc::clone(&stdout_state),
            completion_sender.clone(),
        ));
        let stderr = tokio::spawn(drain_stream(
            stderr,
            stderr_limit,
            Arc::clone(&stderr_state),
            completion_sender.clone(),
        ));
        drop(completion_sender);
        Self {
            stdout: Some(stdout),
            stderr: Some(stderr),
            completion,
            stdout_state,
            stderr_state,
        }
    }

    async fn complete_until(&mut self, deadline: Instant) -> bool {
        if self.stdout.is_none() && self.stderr.is_none() {
            return self.completed_successfully();
        }
        if !matches!(timeout_at(deadline, self.completion.recv()).await, Ok(None)) {
            return false;
        }
        self.join().await;
        true
    }

    async fn abort(&mut self) {
        if let Some(stdout) = &self.stdout {
            stdout.abort();
        }
        if let Some(stderr) = &self.stderr {
            stderr.abort();
        }
        self.join().await;
    }

    async fn join(&mut self) {
        let stdout = self.stdout.take();
        let stderr = self.stderr.take();
        if let (Some(stdout), Some(stderr)) = (stdout, stderr) {
            let _ = tokio::join!(stdout, stderr);
        }
    }

    fn completed_successfully(&self) -> bool {
        let stdout = lock_capture(&self.stdout_state);
        let stderr = lock_capture(&self.stderr_state);
        stdout.drained
            && stdout.read_error.is_none()
            && stderr.drained
            && stderr.read_error.is_none()
    }

    fn report(&self, terminator_succeeded: bool, direct_child_reaped: bool) -> CleanupReport {
        let stdout = lock_capture(&self.stdout_state);
        let stderr = lock_capture(&self.stderr_state);
        CleanupReport {
            terminator_succeeded,
            direct_child_reaped,
            stdout_drained: stdout.drained && stdout.read_error.is_none(),
            stderr_drained: stderr.drained && stderr.read_error.is_none(),
        }
    }

    fn output(&self) -> ProcessOutput {
        ProcessOutput {
            stdout: lock_capture(&self.stdout_state).captured(),
            stderr: lock_capture(&self.stderr_state).captured(),
        }
    }
}

async fn drain_stream(
    mut stream: impl AsyncRead + Unpin,
    limit: StreamLimit,
    state: Arc<Mutex<CaptureState>>,
    _completion_guard: mpsc::UnboundedSender<()>,
) {
    let mut buffer = [0_u8; 8192];
    loop {
        match stream.read(&mut buffer).await {
            Ok(0) => {
                lock_capture(&state).drained = true;
                break;
            }
            Ok(read) => lock_capture(&state).retain(&buffer[..read], limit),
            Err(error) => {
                lock_capture(&state).read_error = Some(error.kind());
                break;
            }
        }
    }
}

fn lock_capture(state: &Mutex<CaptureState>) -> MutexGuard<'_, CaptureState> {
    state
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::{
        ffi::OsString,
        path::PathBuf,
        process::Command,
        time::{Duration, Instant},
    };

    use super::{
        ExecutionPolicy, ProcessOutcome, ProcessRequest, StreamLimit, Terminator, TimeoutCleanup,
        execute_with_policy,
    };

    const EXECUTION_DEADLINE: Duration = Duration::from_millis(200);
    const TERMINATOR_DEADLINE: Duration = Duration::from_millis(100);
    const CLEANUP_DEADLINE: Duration = Duration::from_millis(800);
    const DIAGNOSTIC_MARGIN: Duration = Duration::from_secs(2);
    #[cfg(unix)]
    const PROCESS_OBSERVATION_DEADLINE: Duration = Duration::from_secs(1);

    fn request(
        executable: &str,
        arguments: &[&str],
        stdout_limit: usize,
        stderr_limit: usize,
    ) -> ProcessRequest {
        ProcessRequest::new(
            OsString::from(executable),
            arguments.iter().map(OsString::from).collect(),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")),
            EXECUTION_DEADLINE,
            StreamLimit::new(stdout_limit),
            StreamLimit::new(stderr_limit),
            "focused process fixture".to_owned(),
        )
    }

    fn policy(terminator: Terminator) -> ExecutionPolicy {
        ExecutionPolicy {
            terminator_budget: TERMINATOR_DEADLINE,
            cleanup_budget: CLEANUP_DEADLINE,
            terminator,
        }
    }

    async fn execute_with_watchdog(
        request: ProcessRequest,
        policy: ExecutionPolicy,
        fixture_context: &str,
    ) -> ProcessOutcome {
        let watchdog_budget = request.wall_deadline
            + policy.terminator_budget
            + policy.cleanup_budget
            + DIAGNOSTIC_MARGIN;

        tokio::time::timeout(watchdog_budget, execute_with_policy(request, policy))
            .await
            .unwrap_or_else(|_| {
                panic!(
                    "{fixture_context}: executor watchdog expired after {watchdog_budget:?}; \
                     inspect the named child, descendant, pipe, and terminator state"
                )
            })
    }

    #[cfg(unix)]
    fn looping_child() -> ProcessRequest {
        request(
            "sh",
            &["-c", "printf '%s\\n' $$; while :; do :; done"],
            128,
            128,
        )
    }

    #[cfg(unix)]
    fn process_exists(pid: &str) -> bool {
        Command::new("kill")
            .args(["-0", pid])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }

    #[cfg(unix)]
    #[derive(Debug)]
    struct ProcessObservation {
        state: char,
        process_group: String,
    }

    #[cfg(unix)]
    async fn observe_process(pid: &str) -> Option<ProcessObservation> {
        let mut command = tokio::process::Command::new("ps");
        command
            .args(["-o", "state=,pgid=", "-p", pid])
            .kill_on_drop(true);
        let output = tokio::time::timeout(PROCESS_OBSERVATION_DEADLINE, command.output())
            .await
            .unwrap_or_else(|_| {
                panic!(
                    "process {pid} state/group observation exceeded {PROCESS_OBSERVATION_DEADLINE:?}"
                )
            })
            .expect("process state/group observation must start");
        if !output.status.success() {
            assert_eq!(
                output.status.code(),
                Some(1),
                "process {pid} observation failed: {:?}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(
                output.stdout.is_empty() && output.stderr.is_empty(),
                "missing process {pid} observation returned output: stdout={:?}, stderr={:?}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            return None;
        }

        let observed = String::from_utf8(output.stdout).expect("process observation is UTF-8");
        let mut fields = observed.split_whitespace();
        let state = fields.next()?;
        let process_group = fields
            .next()
            .unwrap_or_else(|| panic!("process {pid} observation omitted its process group"));
        assert!(
            fields.next().is_none(),
            "process {pid} observation returned unexpected fields: {observed:?}"
        );

        Some(ProcessObservation {
            state: state
                .chars()
                .next()
                .unwrap_or_else(|| panic!("process {pid} observation omitted its state")),
            process_group: process_group.to_owned(),
        })
    }

    #[cfg(unix)]
    fn timeout_details(outcome: ProcessOutcome) -> (TimeoutCleanup, String) {
        let ProcessOutcome::TimedOut {
            cleanup, output, ..
        } = outcome
        else {
            panic!("expected timeout outcome, received {outcome:?}");
        };
        let pid = String::from_utf8(output.stdout().bytes().to_vec())
            .expect("fixture pid is UTF-8")
            .trim()
            .to_owned();
        (cleanup, pid)
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn deadline_kills_and_reaps_owned_child() {
        let outcome = execute_with_watchdog(
            looping_child(),
            policy(Terminator::Platform),
            "looping-child fixture: platform termination and direct-child reap",
        )
        .await;
        let (cleanup, pid) = timeout_details(outcome);

        assert!(matches!(cleanup, TimeoutCleanup::Complete(_)));
        assert!(!process_exists(&pid), "timed-out child {pid} still exists");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn descendant_held_pipes_finish_cleanup_within_deadline() {
        let started = Instant::now();
        let outcome = execute_with_watchdog(
            request(
                "sh",
                &[
                    "-c",
                    "(while :; do :; done) & printf '%s %s\\n' $$ $!; while :; do :; done",
                ],
                128,
                128,
            ),
            policy(Terminator::Platform),
            "descendant-held-pipes fixture: descendant termination and stdout/stderr drain",
        )
        .await;
        let executor_elapsed = started.elapsed();
        let ProcessOutcome::TimedOut {
            cleanup, output, ..
        } = outcome
        else {
            panic!("expected timeout outcome, received {outcome:?}");
        };
        let fixture_details =
            String::from_utf8(output.stdout().bytes().to_vec()).expect("fixture details are UTF-8");
        let mut fixture_fields = fixture_details.split_whitespace();
        let owned_process_group = fixture_fields
            .next()
            .expect("fixture prints the direct-child process group");
        let descendant_pid = fixture_fields
            .next()
            .expect("fixture prints the descendant pid");
        assert!(
            fixture_fields.next().is_none(),
            "fixture returned unexpected fields: {fixture_details:?}"
        );

        assert!(matches!(cleanup, TimeoutCleanup::Complete(_)));
        if let Some(observation) = observe_process(descendant_pid).await {
            assert!(
                observation.state == 'Z' || observation.process_group != owned_process_group,
                "timed-out descendant {descendant_pid} remains live in owned process group \
                 {owned_process_group}: {observation:?}"
            );
        }
        assert!(
            executor_elapsed <= EXECUTION_DEADLINE + CLEANUP_DEADLINE + DIAGNOSTIC_MARGIN,
            "descendant-held pipes exceeded the diagnostic deadline: {:?}",
            executor_elapsed
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn stdout_and_stderr_limits_are_independent() {
        let outcome = execute_with_watchdog(
            request(
                "sh",
                &["-c", "yes x | head -c 131072; printf 01234567 >&2"],
                3,
                16,
            ),
            policy(Terminator::Platform),
            "independent-stream-limits fixture: child exit and stdout/stderr drain",
        )
        .await;
        let ProcessOutcome::Success { output, .. } = outcome else {
            panic!("expected successful output, received {outcome:?}");
        };

        assert_eq!(output.stdout().bytes(), b"x\nx");
        assert!(output.stdout().truncated());
        assert_eq!(output.stderr().bytes(), b"01234567");
        assert!(!output.stderr().truncated());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn failed_terminator_reports_incomplete_cleanup_within_deadline() {
        let started = Instant::now();
        let outcome = execute_with_watchdog(
            looping_child(),
            policy(Terminator::Fail),
            "failed-terminator fixture: direct-child reap and stdout/stderr drain",
        )
        .await;
        let (cleanup, pid) = timeout_details(outcome);
        let TimeoutCleanup::Incomplete(report) = cleanup else {
            panic!("failed terminator must report incomplete cleanup");
        };

        assert!(!report.terminator_succeeded());
        assert!(report.direct_child_reaped());
        assert!(!process_exists(&pid), "direct child {pid} was not reaped");
        assert!(
            started.elapsed() <= EXECUTION_DEADLINE + CLEANUP_DEADLINE + DIAGNOSTIC_MARGIN,
            "failed terminator exceeded the diagnostic deadline: {:?}",
            started.elapsed()
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn hung_terminator_reports_incomplete_cleanup_within_deadline() {
        let started = Instant::now();
        let outcome = execute_with_watchdog(
            looping_child(),
            policy(Terminator::Hang),
            "hung-terminator fixture: terminator timeout, direct-child reap, and pipe drain",
        )
        .await;
        let (cleanup, pid) = timeout_details(outcome);
        let TimeoutCleanup::Incomplete(report) = cleanup else {
            panic!("hung terminator must report incomplete cleanup");
        };

        assert!(!report.terminator_succeeded());
        assert!(report.direct_child_reaped());
        assert!(!process_exists(&pid), "direct child {pid} was not reaped");
        assert!(
            started.elapsed() <= EXECUTION_DEADLINE + CLEANUP_DEADLINE + DIAGNOSTIC_MARGIN,
            "hung terminator exceeded the diagnostic deadline: {:?}",
            started.elapsed()
        );
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn windows_tree_timeout_reaps_child_and_drains_pipes() {
        let outcome = execute_with_watchdog(
            request(
                "cmd.exe",
                &[
                    "/D",
                    "/Q",
                    "/C",
                    "start \"\" /B cmd.exe /D /Q /C \"for /L %i in () do @rem\" & for /L %i in () do @rem",
                ],
                128,
                128,
            ),
            policy(Terminator::Platform),
            "Windows process-tree fixture: taskkill tree termination, child reap, and pipe drain",
        )
        .await;

        assert!(matches!(
            outcome,
            ProcessOutcome::TimedOut {
                cleanup: TimeoutCleanup::Complete(_),
                ..
            }
        ));
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn windows_failed_terminator_reaps_direct_child_and_reports_incomplete() {
        let outcome = execute_with_watchdog(
            request(
                "cmd.exe",
                &["/D", "/Q", "/C", "for /L %i in () do @rem"],
                128,
                128,
            ),
            policy(Terminator::Fail),
            "Windows failed-terminator fixture: direct-child reap and pipe drain",
        )
        .await;
        let ProcessOutcome::TimedOut {
            cleanup: TimeoutCleanup::Incomplete(report),
            ..
        } = outcome
        else {
            panic!("expected incomplete timeout cleanup, received {outcome:?}");
        };

        assert!(report.direct_child_reaped());
    }
}
