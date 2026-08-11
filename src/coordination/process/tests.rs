use std::{
    ffi::OsString,
    fs,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

use tokio::sync::mpsc;

use super::{
    CancellableProcessOutcome, ExecutionPolicy, ProcessOutcome, ProcessRequest, StreamLimit,
    SupervisorCompletion, Terminator, TimeoutCleanup, execute_with_policy,
    execute_with_policy_cancellable,
    stream_capture::{DrainLifecycleEvent, DrainLifecycleProbe, DrainStream},
};

const EXECUTION_DEADLINE: Duration = Duration::from_millis(200);
const TERMINATOR_DEADLINE: Duration = Duration::from_millis(100);
const CLEANUP_DEADLINE: Duration = Duration::from_millis(800);
const DIAGNOSTIC_MARGIN: Duration = Duration::from_secs(2);
const PROCESS_OBSERVATION_DEADLINE: Duration = Duration::from_secs(1);
const ASYNC_ASSERTION_DEADLINE: Duration = Duration::from_secs(4);

static FIXTURE_COUNTER: AtomicU64 = AtomicU64::new(0);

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
        supervisor_completion: SupervisorCompletion::Report,
        drain_lifecycle_probe: None,
    }
}

struct FixtureReadinessFile(PathBuf);

impl FixtureReadinessFile {
    fn new(label: &str) -> Self {
        let sequence = FIXTURE_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "surgeist-agent-{label}-{}-{sequence}",
            std::process::id()
        ));
        let _ = fs::remove_file(&path);
        Self(path)
    }

    fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for FixtureReadinessFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

async fn receive_lifecycle_event(
    events: &mut mpsc::UnboundedReceiver<DrainLifecycleEvent>,
    context: &str,
) -> DrainLifecycleEvent {
    tokio::time::timeout(ASYNC_ASSERTION_DEADLINE, events.recv())
        .await
        .unwrap_or_else(|_| panic!("{context}: lifecycle event deadline expired"))
        .unwrap_or_else(|| panic!("{context}: lifecycle event channel closed"))
}

async fn await_ready_drains(events: &mut mpsc::UnboundedReceiver<DrainLifecycleEvent>) {
    let mut stdout_ready = false;
    let mut stderr_ready = false;
    while !(stdout_ready && stderr_ready) {
        match receive_lifecycle_event(events, "awaiting both drain readiness events").await {
            DrainLifecycleEvent::Ready(DrainStream::Stdout) => stdout_ready = true,
            DrainLifecycleEvent::Ready(DrainStream::Stderr) => stderr_ready = true,
            event => panic!("drain exited before both readers were ready: {event:?}"),
        }
    }
}

async fn await_owned_drain_shutdown(events: &mut mpsc::UnboundedReceiver<DrainLifecycleEvent>) {
    let mut stdout_exited = false;
    let mut stderr_exited = false;
    let mut stdout_joined = false;
    let mut stderr_joined = false;
    while !(stdout_exited && stderr_exited && stdout_joined && stderr_joined) {
        match receive_lifecycle_event(events, "awaiting owned drain exits and joins").await {
            DrainLifecycleEvent::Ready(stream) => {
                panic!("duplicate readiness event after cancellation: {stream:?}")
            }
            DrainLifecycleEvent::Exited(DrainStream::Stdout) => stdout_exited = true,
            DrainLifecycleEvent::Exited(DrainStream::Stderr) => stderr_exited = true,
            DrainLifecycleEvent::Joined(DrainStream::Stdout) => {
                assert!(stdout_exited, "stdout was joined before its task exited");
                stdout_joined = true;
            }
            DrainLifecycleEvent::Joined(DrainStream::Stderr) => {
                assert!(stderr_exited, "stderr was joined before its task exited");
                stderr_joined = true;
            }
        }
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

#[tokio::test]
async fn executor_owner_loss_is_unproven_cleanup() {
    let mut owner_loss_policy = policy(Terminator::Platform);
    owner_loss_policy.supervisor_completion = SupervisorCompletion::Close;

    let outcome = execute_with_watchdog(
        request("cargo", &["--version"], 128, 128),
        owner_loss_policy,
        "executor owner-loss fixture",
    )
    .await;

    assert!(
        matches!(outcome, ProcessOutcome::ExecutorOwnerLost),
        "owner completion loss must remain distinct with unproven cleanup: {outcome:?}"
    );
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
async fn assert_process_left_owned_group_by(
    pid: &str,
    owned_process_group: &str,
    started: Instant,
    diagnostic_deadline: Instant,
) {
    let diagnostic_budget = diagnostic_deadline.saturating_duration_since(started);
    let mut last_observation = None;

    loop {
        let now = Instant::now();
        if now >= diagnostic_deadline {
            break;
        }

        let remaining = diagnostic_deadline.saturating_duration_since(now);
        let observation = match tokio::time::timeout(remaining, observe_process(pid)).await {
            Ok(observation) => observation,
            Err(_) => break,
        };
        match observation {
            None => return,
            Some(observation)
                if observation.state == 'Z' || observation.process_group != owned_process_group =>
            {
                return;
            }
            Some(observation) => last_observation = Some(observation),
        }
    }

    panic!(
        "timed-out descendant {pid} did not leave owned process group {owned_process_group} after \
         {:?} (diagnostic deadline {diagnostic_budget:?}); last observation: {last_observation:?}",
        started.elapsed()
    );
}

#[cfg(unix)]
fn cancellation_fixture(readiness: &std::path::Path) -> ProcessRequest {
    cancellation_fixture_with_deadline(readiness, EXECUTION_DEADLINE)
}

#[cfg(unix)]
fn cancellation_fixture_with_deadline(
    readiness: &std::path::Path,
    wall_deadline: Duration,
) -> ProcessRequest {
    ProcessRequest::new(
        OsString::from("sh"),
        vec![
            OsString::from("-c"),
            OsString::from(
                "(while :; do :; done) & descendant=$!; \
                 printf '%s %s\\n' $$ \"$descendant\" > \"$1\"; \
                 while :; do :; done",
            ),
            OsString::from("surgeist-cancellation-fixture"),
            readiness.as_os_str().to_owned(),
        ],
        PathBuf::from(env!("CARGO_MANIFEST_DIR")),
        wall_deadline,
        StreamLimit::new(128),
        StreamLimit::new(128),
        "caller-cancellation process-tree fixture".to_owned(),
    )
}

#[cfg(windows)]
fn cancellation_fixture(readiness: &std::path::Path) -> ProcessRequest {
    let readiness = readiness.to_string_lossy().replace('\'', "''");
    let script = format!(
        "$descendant = Start-Process -FilePath powershell.exe -ArgumentList \
         @('-NoLogo','-NoProfile','-NonInteractive','-Command','while ($true) {{}}') \
         -NoNewWindow -PassThru; Set-Content -LiteralPath '{readiness}' \
         -Value \"$PID $($descendant.Id)\" -NoNewline; while ($true) {{}}"
    );
    ProcessRequest::new(
        OsString::from("powershell.exe"),
        ["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"]
            .into_iter()
            .map(OsString::from)
            .chain(std::iter::once(OsString::from(script)))
            .collect(),
        PathBuf::from(env!("CARGO_MANIFEST_DIR")),
        Duration::from_secs(1),
        StreamLimit::new(128),
        StreamLimit::new(128),
        "Windows caller-cancellation taskkill tree fixture".to_owned(),
    )
}

#[cfg(unix)]
async fn await_fixture_processes(readiness: &std::path::Path) -> (String, String) {
    tokio::time::timeout(ASYNC_ASSERTION_DEADLINE, async {
        loop {
            if let Ok(contents) = fs::read_to_string(readiness) {
                let mut fields = contents.split_whitespace();
                if let (Some(direct_child), Some(descendant), None) =
                    (fields.next(), fields.next(), fields.next())
                    && observe_process(direct_child)
                        .await
                        .is_some_and(|process| process.state != 'Z')
                    && observe_process(descendant)
                        .await
                        .is_some_and(|process| process.state != 'Z')
                {
                    return (direct_child.to_owned(), descendant.to_owned());
                }
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap_or_else(|_| {
        panic!(
            "process-tree fixture did not publish live direct-child and descendant identities \
             within {ASYNC_ASSERTION_DEADLINE:?}"
        )
    })
}

#[cfg(windows)]
async fn process_is_live(pid: &str) -> bool {
    let mut command = tokio::process::Command::new("tasklist.exe");
    let filter = format!("PID eq {pid}");
    command
        .args(["/FI", filter.as_str(), "/FO", "CSV", "/NH"])
        .kill_on_drop(true);
    let output = tokio::time::timeout(PROCESS_OBSERVATION_DEADLINE, command.output())
        .await
        .unwrap_or_else(|_| {
            panic!("process {pid} tasklist query exceeded {PROCESS_OBSERVATION_DEADLINE:?}")
        })
        .expect("tasklist process query must start");
    assert!(
        output.status.success(),
        "tasklist process query failed for PID {pid}: {:?}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).contains(&format!(",\"{pid}\","))
}

#[cfg(windows)]
async fn await_fixture_processes(readiness: &std::path::Path) -> (String, String) {
    tokio::time::timeout(ASYNC_ASSERTION_DEADLINE, async {
        loop {
            if let Ok(contents) = fs::read_to_string(readiness) {
                let mut fields = contents.split_whitespace();
                if let (Some(direct_child), Some(descendant), None) =
                    (fields.next(), fields.next(), fields.next())
                    && process_is_live(direct_child).await
                    && process_is_live(descendant).await
                {
                    return (direct_child.to_owned(), descendant.to_owned());
                }
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap_or_else(|_| {
        panic!(
            "Windows process-tree fixture did not publish live direct-child and descendant \
             identities within {ASYNC_ASSERTION_DEADLINE:?}"
        )
    })
}

#[cfg(unix)]
async fn await_process_tree_not_live(direct_child: &str, descendant: &str) -> bool {
    tokio::time::timeout(ASYNC_ASSERTION_DEADLINE, async {
        loop {
            let direct_live = observe_process(direct_child)
                .await
                .is_some_and(|process| process.state != 'Z');
            let descendant_live = observe_process(descendant)
                .await
                .is_some_and(|process| process.state != 'Z');
            if !direct_live && !descendant_live {
                return;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .is_ok()
}

#[cfg(windows)]
async fn await_process_tree_not_live(direct_child: &str, descendant: &str) -> bool {
    tokio::time::timeout(ASYNC_ASSERTION_DEADLINE, async {
        loop {
            if !process_is_live(direct_child).await && !process_is_live(descendant).await {
                return;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .is_ok()
}

#[cfg(unix)]
fn terminate_fixture_group(process_group: &str) {
    let _ = Command::new("kill")
        .arg("-KILL")
        .arg(format!("-{process_group}"))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

#[cfg(windows)]
fn terminate_fixture_group(direct_child: &str) {
    let _ = Command::new("taskkill.exe")
        .args(["/PID", direct_child, "/T", "/F"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

#[tokio::test]
async fn caller_cancellation_keeps_supervisor_until_child_tree_and_drains_are_clean() {
    let readiness = FixtureReadinessFile::new("caller-cancellation");
    let caller = tokio::spawn(execute_with_policy(
        cancellation_fixture(readiness.path()),
        policy(Terminator::Platform),
    ));
    let (direct_child, descendant) = await_fixture_processes(readiness.path()).await;

    caller.abort();
    assert!(
        caller
            .await
            .expect_err("awaiting caller must be cancelled")
            .is_cancelled(),
        "awaiting caller ended for a reason other than cancellation"
    );

    let cleaned = await_process_tree_not_live(&direct_child, &descendant).await;
    if !cleaned {
        terminate_fixture_group(&direct_child);
        let _ = await_process_tree_not_live(&direct_child, &descendant).await;
    }
    assert!(
        cleaned,
        "cancelled caller left direct child {direct_child} or descendant {descendant} live"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn stateless_peer_cancellation_reaps_request_and_readers() {
    let readiness = FixtureReadinessFile::new("stateless-request-cancellation");
    let (probe, gates, mut events) = DrainLifecycleProbe::closed();
    let mut gates = Some(gates);
    let mut execution_policy = policy(Terminator::Platform);
    execution_policy.drain_lifecycle_probe = Some(probe);
    let (cancel, cancelled) = tokio::sync::oneshot::channel();
    let execution = tokio::spawn(execute_with_policy_cancellable(
        cancellation_fixture_with_deadline(readiness.path(), Duration::from_secs(30)),
        execution_policy,
        async move {
            let _ = cancelled.await;
        },
    ));
    let (direct_child, descendant) = await_fixture_processes(readiness.path()).await;
    await_ready_drains(&mut events).await;

    cancel.send(()).expect("cancel stateless process request");
    let outcome = tokio::time::timeout(ASYNC_ASSERTION_DEADLINE, execution)
        .await
        .expect("stateless process cancellation deadline")
        .expect("stateless process cancellation join");
    let lifecycle = tokio::spawn(async move {
        await_owned_drain_shutdown(&mut events).await;
    });
    let lifecycle = tokio::time::timeout(ASYNC_ASSERTION_DEADLINE, lifecycle).await;
    let tree_reaped = await_process_tree_not_live(&direct_child, &descendant).await;
    if !matches!(lifecycle, Ok(Ok(()))) || !tree_reaped {
        terminate_fixture_group(&direct_child);
        drop(gates.take());
        let _ = await_process_tree_not_live(&direct_child, &descendant).await;
    }

    let CancellableProcessOutcome::Cancelled { cleanup, .. } = outcome else {
        panic!("request cancellation did not reach its owned terminal disposition: {outcome:?}");
    };
    assert!(cleanup.terminator_succeeded());
    assert!(cleanup.direct_child_reaped());
    assert!(
        matches!(lifecycle, Ok(Ok(()))),
        "request cancellation did not join both stream readers: {lifecycle:?}"
    );
    assert!(
        tree_reaped,
        "request cancellation left direct child {direct_child} or descendant {descendant} live"
    );
    drop(gates);
}

#[tokio::test]
async fn terminal_cleanup_owns_every_drain_task() {
    let readiness = FixtureReadinessFile::new("owned-drains");
    let (probe, gates, mut events) = DrainLifecycleProbe::closed();
    let mut execution_policy = policy(Terminator::Platform);
    execution_policy.drain_lifecycle_probe = Some(probe);
    let caller = tokio::spawn(execute_with_policy(
        cancellation_fixture(readiness.path()),
        execution_policy,
    ));
    let (direct_child, descendant) = await_fixture_processes(readiness.path()).await;
    await_ready_drains(&mut events).await;

    caller.abort();
    assert!(
        caller
            .await
            .expect_err("awaiting caller must be cancelled")
            .is_cancelled(),
        "awaiting caller ended for a reason other than cancellation"
    );

    let lifecycle = tokio::time::timeout(
        ASYNC_ASSERTION_DEADLINE,
        await_owned_drain_shutdown(&mut events),
    )
    .await;
    if lifecycle.is_err() {
        terminate_fixture_group(&direct_child);
        let _ = await_process_tree_not_live(&direct_child, &descendant).await;
    }
    lifecycle.unwrap_or_else(|_| {
        panic!(
            "cancelled caller did not leave a supervisor to observe two drain exits and two joins"
        )
    });
    assert!(
        await_process_tree_not_live(&direct_child, &descendant).await,
        "drain cleanup completed while direct child {direct_child} or descendant {descendant} \
         remained live"
    );
    drop(gates);

    let outcome_readiness = FixtureReadinessFile::new("terminal-outcome-drains");
    let (outcome_probe, outcome_gates, mut outcome_events) = DrainLifecycleProbe::closed();
    let mut outcome_policy = policy(Terminator::Platform);
    outcome_policy.drain_lifecycle_probe = Some(outcome_probe);
    let outcome_task = tokio::spawn(execute_with_policy(
        cancellation_fixture(outcome_readiness.path()),
        outcome_policy,
    ));
    let (outcome_direct_child, outcome_descendant) =
        await_fixture_processes(outcome_readiness.path()).await;
    await_ready_drains(&mut outcome_events).await;
    await_owned_drain_shutdown(&mut outcome_events).await;

    let outcome = tokio::time::timeout(ASYNC_ASSERTION_DEADLINE, outcome_task)
        .await
        .unwrap_or_else(|_| panic!("typed process outcome was not delivered after owned joins"))
        .expect("supervised process execution must not be cancelled");
    assert!(
        matches!(
            outcome,
            ProcessOutcome::TimedOut {
                cleanup: TimeoutCleanup::Incomplete(_),
                ..
            }
        ),
        "closed drain gates must exhaust cleanup only after owned abort-and-join: {outcome:?}"
    );
    assert!(
        await_process_tree_not_live(&outcome_direct_child, &outcome_descendant).await,
        "typed outcome arrived while direct child {outcome_direct_child} or descendant \
         {outcome_descendant} remained live"
    );
    drop(outcome_gates);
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
    assert!(
        executor_elapsed <= EXECUTION_DEADLINE + CLEANUP_DEADLINE + DIAGNOSTIC_MARGIN,
        "descendant-held pipes exceeded the diagnostic deadline: {:?}",
        executor_elapsed
    );
    assert_process_left_owned_group_by(
        descendant_pid,
        owned_process_group,
        started,
        started + EXECUTION_DEADLINE + CLEANUP_DEADLINE + DIAGNOSTIC_MARGIN,
    )
    .await;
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
