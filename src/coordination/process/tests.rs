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
