use std::{ffi::OsString, io, path::PathBuf, process::ExitStatus, time::Duration};

mod execution;
mod platform;
mod stream_capture;

use execution::{
    execute_with_policy, execute_with_policy_cancellation, execute_with_policy_cancellation_owned,
};
use platform::Terminator;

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
    ExecutorOwnerLost,
}

#[derive(Debug)]
pub(super) enum CancellableProcessOutcome {
    Completed(ProcessOutcome),
    Cancelled { cleanup: CleanupReport },
}

#[cfg(test)]
#[derive(Clone, Copy, PartialEq, Eq)]
enum SupervisorCompletion {
    Report,
    Close,
}

struct ExecutionPolicy {
    terminator_budget: Duration,
    cleanup_budget: Duration,
    terminator: Terminator,
    #[cfg(test)]
    supervisor_completion: SupervisorCompletion,
    #[cfg(test)]
    drain_lifecycle_probe: Option<stream_capture::DrainLifecycleProbe>,
}

const TERMINATOR_BUDGET: Duration = Duration::from_secs(1);
const CLEANUP_BUDGET: Duration = Duration::from_secs(5);

pub(super) async fn execute(request: ProcessRequest) -> ProcessOutcome {
    execute_with_policy(
        request,
        ExecutionPolicy {
            terminator_budget: TERMINATOR_BUDGET,
            cleanup_budget: CLEANUP_BUDGET,
            terminator: Terminator::Platform,
            #[cfg(test)]
            supervisor_completion: SupervisorCompletion::Report,
            #[cfg(test)]
            drain_lifecycle_probe: None,
        },
    )
    .await
}

pub(super) async fn execute_cancellable(
    request: ProcessRequest,
    cancellation: impl Future<Output = ()> + Send + 'static,
) -> CancellableProcessOutcome {
    execute_with_policy_cancellation(
        request,
        ExecutionPolicy {
            terminator_budget: TERMINATOR_BUDGET,
            cleanup_budget: CLEANUP_BUDGET,
            terminator: Terminator::Platform,
            #[cfg(test)]
            supervisor_completion: SupervisorCompletion::Report,
            #[cfg(test)]
            drain_lifecycle_probe: None,
        },
        cancellation,
    )
    .await
}

pub(super) async fn execute_cancellable_owned(
    request: ProcessRequest,
    cancellation: impl Future<Output = ()> + Send + 'static,
    ownership: impl Send + 'static,
) -> CancellableProcessOutcome {
    execute_with_policy_cancellation_owned(
        request,
        ExecutionPolicy {
            terminator_budget: TERMINATOR_BUDGET,
            cleanup_budget: CLEANUP_BUDGET,
            terminator: Terminator::Platform,
            #[cfg(test)]
            supervisor_completion: SupervisorCompletion::Report,
            #[cfg(test)]
            drain_lifecycle_probe: None,
        },
        cancellation,
        ownership,
    )
    .await
}

#[cfg(test)]
async fn execute_with_policy_cancellable(
    request: ProcessRequest,
    policy: ExecutionPolicy,
    cancellation: impl Future<Output = ()> + Send + 'static,
) -> CancellableProcessOutcome {
    execute_with_policy_cancellation(request, policy, cancellation).await
}

#[cfg(test)]
pub(super) async fn execute_with_failed_terminator(request: ProcessRequest) -> ProcessOutcome {
    execute_with_policy(
        request,
        ExecutionPolicy {
            terminator_budget: TERMINATOR_BUDGET,
            cleanup_budget: CLEANUP_BUDGET,
            terminator: Terminator::Fail,
            supervisor_completion: SupervisorCompletion::Report,
            drain_lifecycle_probe: None,
        },
    )
    .await
}

#[cfg(test)]
pub(super) async fn execute_with_owner_loss(request: ProcessRequest) -> ProcessOutcome {
    execute_with_policy(
        request,
        ExecutionPolicy {
            terminator_budget: TERMINATOR_BUDGET,
            cleanup_budget: CLEANUP_BUDGET,
            terminator: Terminator::Platform,
            supervisor_completion: SupervisorCompletion::Close,
            drain_lifecycle_probe: None,
        },
    )
    .await
}

#[cfg(test)]
mod tests;
