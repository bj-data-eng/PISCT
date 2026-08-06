use std::{io, process::Stdio};

use tokio::{
    process::{Child, Command},
    sync::oneshot,
    time::{Instant, timeout_at},
};

use super::{
    CleanupReport, ExecutionPolicy, ProcessOutcome, ProcessRequest, TimeoutCleanup,
    platform::{Terminator, configure_process_group, terminator_command},
    stream_capture::DrainTasks,
};

pub(super) async fn execute_with_policy(
    request: ProcessRequest,
    policy: ExecutionPolicy,
) -> ProcessOutcome {
    let execution_deadline = Instant::now() + request.wall_deadline;
    let (completion_sender, completion_receiver) = oneshot::channel();
    tokio::spawn(async move {
        #[cfg(test)]
        if policy.supervisor_completion == super::SupervisorCompletion::Close {
            return;
        }
        let outcome = supervise(request, policy, execution_deadline).await;
        let _ = completion_sender.send(outcome);
    });

    match completion_receiver.await {
        Ok(outcome) => outcome,
        Err(_) => ProcessOutcome::ExecutorOwnerLost,
    }
}

async fn supervise(
    request: ProcessRequest,
    policy: ExecutionPolicy,
    execution_deadline: Instant,
) -> ProcessOutcome {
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
    #[cfg(not(test))]
    let mut drains = DrainTasks::spawn(stdout, stdout_limit, stderr, stderr_limit);
    #[cfg(test)]
    let mut drains = DrainTasks::spawn(
        stdout,
        stdout_limit,
        stderr,
        stderr_limit,
        policy.drain_lifecycle_probe.clone(),
    );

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
