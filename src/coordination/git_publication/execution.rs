use std::{ffi::OsString, path::Path, process::ExitStatus, time::Duration};

use crate::coordination::process::{
    ProcessOutcome, ProcessOutput, ProcessRequest, TimeoutCleanup, execute,
};

use super::{GIT_STREAM_LIMIT, PublicationMutationCleanupDisposition};

#[derive(Debug)]
pub(super) enum PublicationExecutionDisposition {
    SpawnFailed(String),
    Success(ProcessOutput),
    NonZeroExit {
        status: ExitStatus,
        output: ProcessOutput,
    },
    WaitFailed(String),
    OutputFailed(String),
    CompleteTimeoutCleanup(String),
    IncompleteCleanup(String),
    ExecutorOwnerLost(String),
}

pub(super) enum PublicationCommandFailure {
    ObservedTerminal {
        diagnostic: String,
        known_no_mutation: bool,
    },
    UnprovenMutation {
        cleanup_disposition: PublicationMutationCleanupDisposition,
        reason: String,
    },
}

impl PublicationExecutionDisposition {
    fn from_process_outcome(
        deadline: Duration,
        label: &'static str,
        outcome: ProcessOutcome,
    ) -> Self {
        match outcome {
            ProcessOutcome::Success { output, .. } => Self::Success(output),
            ProcessOutcome::NonZeroExit { status, output, .. } => {
                Self::NonZeroExit { status, output }
            }
            ProcessOutcome::SpawnFailure { error, .. } => {
                Self::SpawnFailed(format!("{label} spawn failed: {error}"))
            }
            ProcessOutcome::WaitFailure { error, output, .. } => Self::WaitFailed(format!(
                "{label} wait failed: {error}; {}",
                output_diagnostic(&output)
            )),
            ProcessOutcome::OutputFailure { output, .. } => Self::OutputFailed(format!(
                "{label} output capture failed; {}",
                output_diagnostic(&output)
            )),
            ProcessOutcome::TimedOut {
                cleanup: TimeoutCleanup::Complete(_),
                output,
                ..
            } => Self::CompleteTimeoutCleanup(format!(
                "{label} timed out after {deadline:?} with complete cleanup; {}",
                output_diagnostic(&output)
            )),
            ProcessOutcome::TimedOut {
                cleanup: TimeoutCleanup::Incomplete(_),
                output,
                ..
            } => Self::IncompleteCleanup(format!(
                "{label} timed out after {deadline:?} with incomplete cleanup; {}",
                output_diagnostic(&output)
            )),
            ProcessOutcome::ExecutorOwnerLost => Self::ExecutorOwnerLost(
                "publication Git executor owner lost; cleanup is unproven".to_owned(),
            ),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum PublicationCommandExecution {
    Execute,
    #[cfg(test)]
    InjectIncompleteCleanup,
    #[cfg(test)]
    InjectOwnerLoss,
}

pub(super) async fn execute_publication_git(
    worktree: &Path,
    arguments: Vec<OsString>,
    deadline: Duration,
    label: &'static str,
    execution: PublicationCommandExecution,
) -> PublicationExecutionDisposition {
    let request = ProcessRequest::new(
        OsString::from("git"),
        arguments,
        worktree.to_path_buf(),
        deadline,
        GIT_STREAM_LIMIT,
        GIT_STREAM_LIMIT,
        label.to_owned(),
    )
    .with_environment(vec![(
        OsString::from("GIT_CONFIG_NOSYSTEM"),
        OsString::from("1"),
    )]);
    match execution {
        PublicationCommandExecution::Execute => {
            PublicationExecutionDisposition::from_process_outcome(
                deadline,
                label,
                execute(request).await,
            )
        }
        #[cfg(test)]
        PublicationCommandExecution::InjectIncompleteCleanup => {
            PublicationExecutionDisposition::IncompleteCleanup(format!(
                "{label} timed out after {deadline:?} with incomplete cleanup; [stdout complete]  [stderr complete] "
            ))
        }
        #[cfg(test)]
        PublicationCommandExecution::InjectOwnerLoss => {
            PublicationExecutionDisposition::ExecutorOwnerLost(
                "publication Git executor owner lost; cleanup is unproven".to_owned(),
            )
        }
    }
}

pub(super) async fn execute_publication_mutation(
    worktree: &Path,
    arguments: Vec<OsString>,
    deadline: Duration,
    label: &'static str,
    execution: PublicationCommandExecution,
) -> Result<(), PublicationCommandFailure> {
    match execute_publication_git(worktree, arguments, deadline, label, execution).await {
        PublicationExecutionDisposition::Success(_) => Ok(()),
        PublicationExecutionDisposition::NonZeroExit { status, output } => {
            Err(PublicationCommandFailure::ObservedTerminal {
                known_no_mutation: true,
                diagnostic: format!(
                    "{label} exited with {status}; {}",
                    output_diagnostic(&output)
                ),
            })
        }
        PublicationExecutionDisposition::SpawnFailed(diagnostic) => {
            Err(PublicationCommandFailure::ObservedTerminal {
                known_no_mutation: true,
                diagnostic,
            })
        }
        PublicationExecutionDisposition::WaitFailed(diagnostic)
        | PublicationExecutionDisposition::OutputFailed(diagnostic)
        | PublicationExecutionDisposition::CompleteTimeoutCleanup(diagnostic) => {
            Err(PublicationCommandFailure::ObservedTerminal {
                known_no_mutation: false,
                diagnostic,
            })
        }
        PublicationExecutionDisposition::IncompleteCleanup(reason) => {
            Err(PublicationCommandFailure::UnprovenMutation {
                cleanup_disposition: PublicationMutationCleanupDisposition::IncompleteCleanup,
                reason,
            })
        }
        PublicationExecutionDisposition::ExecutorOwnerLost(reason) => {
            Err(PublicationCommandFailure::UnprovenMutation {
                cleanup_disposition: PublicationMutationCleanupDisposition::ExecutorOwnerLost,
                reason,
            })
        }
    }
}

pub(super) fn output_diagnostic(output: &ProcessOutput) -> String {
    let stdout_state = if output.stdout().truncated() {
        "stdout truncated"
    } else {
        "stdout complete"
    };
    let stderr_state = if output.stderr().truncated() {
        "stderr truncated"
    } else {
        "stderr complete"
    };
    format!(
        "[{stdout_state}] {} [{stderr_state}] {}",
        String::from_utf8_lossy(output.stdout().bytes()),
        String::from_utf8_lossy(output.stderr().bytes())
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn incomplete_cleanup_and_owner_loss_remain_typed() {
        let incomplete = execute_publication_git(
            Path::new("/unused-publication-worktree"),
            vec!["unused".into()],
            Duration::from_secs(1),
            "unused publication Git command",
            PublicationCommandExecution::InjectIncompleteCleanup,
        )
        .await;
        let owner_loss = execute_publication_git(
            Path::new("/unused-publication-worktree"),
            vec!["unused".into()],
            Duration::from_secs(1),
            "unused publication Git command",
            PublicationCommandExecution::InjectOwnerLoss,
        )
        .await;

        assert!(matches!(
            incomplete,
            PublicationExecutionDisposition::IncompleteCleanup(_)
        ));
        assert!(matches!(
            owner_loss,
            PublicationExecutionDisposition::ExecutorOwnerLost(_)
        ));
    }
}
