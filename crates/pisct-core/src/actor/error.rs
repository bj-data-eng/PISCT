use super::*;

pub(super) fn authorize_command(context: HostExecutionContext, command: &Command) -> Result<()> {
    let authorized = match (context, command) {
        (HostExecutionContext::Coordinator, Command::SubmitRole(request)) => {
            matches!(request.submission(), RoleSubmission::Returned(_))
        }
        (HostExecutionContext::Coordinator, Command::SubmitEffect(request)) => {
            request.submission().outcome().status() == crate::EffectStatus::Interrupted
        }
        (HostExecutionContext::Coordinator, _) => true,
        (HostExecutionContext::Role(attempt), Command::SubmitRole(request)) => {
            request.submission().attempt() == attempt
        }
        (HostExecutionContext::Effect(checkout), Command::SubmitEffect(request)) => {
            request.submission().outcome().checkout() == checkout
        }
        (HostExecutionContext::Role(_), _) | (HostExecutionContext::Effect(_), _) => false,
    };
    if authorized {
        Ok(())
    } else {
        Err(CoreError::message(
            ErrorKind::InvalidTransition,
            match context {
                HostExecutionContext::Role(_) => Phase::Attempt,
                HostExecutionContext::Effect(_) => Phase::Effect,
                HostExecutionContext::Coordinator => Phase::Admission,
            },
            "host execution authority does not permit this command",
        ))
    }
}

pub(super) const fn is_fatal(kind: ErrorKind) -> bool {
    matches!(
        kind,
        ErrorKind::CommitOutcomeUnknown | ErrorKind::CorruptState
    )
}

pub(super) fn guard_repository_revision(
    attachment: &crate::RepositoryAttachment,
    expected: RepositoryRevision,
) -> Result<()> {
    if attachment.current_revision() == expected {
        Ok(())
    } else {
        Err(CoreError::message(
            ErrorKind::Stale,
            Phase::Repository,
            "repository logical revision changed",
        ))
    }
}

pub(super) fn map_git_error(error: GitError) -> CoreError {
    let kind = match error.kind() {
        pisct_git::ErrorKind::InvalidInput => ErrorKind::InvalidInput,
        pisct_git::ErrorKind::Unsupported => ErrorKind::Unsupported,
        pisct_git::ErrorKind::NotFound => ErrorKind::NotFound,
        pisct_git::ErrorKind::IdentityChanged | pisct_git::ErrorKind::Unstable => ErrorKind::Stale,
        pisct_git::ErrorKind::ResourceLimit => ErrorKind::ResourceLimit,
        pisct_git::ErrorKind::Backend => ErrorKind::Repository,
        pisct_git::ErrorKind::Cancelled => ErrorKind::Cancelled,
        pisct_git::ErrorKind::Shutdown => ErrorKind::Shutdown,
        _ => ErrorKind::Repository,
    };
    let message = format!("passive Git operation failed during {:?}", error.phase());
    CoreError::with_source(kind, Phase::Repository, message, error)
}

pub(super) async fn canonicalize_repository_worktree(
    worktree: &std::path::Path,
) -> Result<std::path::PathBuf> {
    let worktree = worktree.to_path_buf();
    tokio::task::spawn_blocking(move || std::fs::canonicalize(worktree))
        .await
        .map_err(|error| {
            CoreError::with_source(
                if error.is_panic() {
                    ErrorKind::Panic
                } else {
                    ErrorKind::Cancelled
                },
                Phase::Repository,
                "repository worktree canonicalization task did not complete",
                error,
            )
        })?
        .map_err(|error| {
            let kind = if error.kind() == std::io::ErrorKind::NotFound {
                ErrorKind::NotFound
            } else {
                ErrorKind::Repository
            };
            CoreError::with_source(
                kind,
                Phase::Repository,
                "repository worktree could not be canonicalized",
                error,
            )
        })
}

pub(super) fn repository_conflict(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::Conflict, Phase::Repository, message)
}

pub(super) fn repository_stale(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::Stale, Phase::Repository, message)
}

pub(super) fn invalid(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::InvalidInput, Phase::Normalize, message)
}

pub(super) fn not_found(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::NotFound, Phase::Query, message)
}

pub(super) fn conflict(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::Conflict, Phase::Planning, message)
}

pub(super) fn retry_conflict() -> CoreError {
    conflict("project mutation identity already has different meaning")
}

pub(super) fn retry_miss(immediate: bool) -> CoreError {
    if immediate {
        retry_conflict()
    } else {
        stale("project mutation identity is no longer current")
    }
}

pub(super) fn stale(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::Stale, Phase::Validate, message)
}

pub(super) fn corrupt(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::CorruptState, Phase::Decode, message)
}

pub(super) fn shutdown_error() -> CoreError {
    CoreError::message(
        ErrorKind::Shutdown,
        Phase::Admission,
        "core admission is closed",
    )
}

pub(super) fn owner_unavailable() -> CoreError {
    CoreError::message(
        ErrorKind::Unavailable,
        Phase::Admission,
        "core owner is not serving",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attempt(number: u32) -> crate::RoleAttemptPath {
        crate::RoleAttemptPath::new(
            "P01/V01".parse().expect("revision"),
            crate::RoleKind::Reviewer,
            crate::AttemptNumber::new(number).expect("attempt"),
        )
    }

    fn submission(attempt: crate::RoleAttemptPath, returned: bool) -> Command {
        let project = crate::ProjectKey::new(
            crate::WorkspaceName::new("workspace").expect("workspace"),
            "P01".parse().expect("project"),
        );
        let submission = if returned {
            crate::RoleSubmission::returned(attempt, crate::ReturnReason::Returned)
        } else {
            crate::RoleSubmission::Review(
                crate::ReviewDecision::new(
                    attempt,
                    crate::ReviewVerdict::Accepted,
                    Vec::new(),
                    &crate::CoreLimits::default(),
                )
                .expect("review decision"),
            )
        };
        Command::SubmitRole(
            crate::SubmitRole::new(project, crate::ProjectEpoch::INITIAL, submission)
                .expect("submission"),
        )
    }

    #[test]
    fn exact_role_context_is_the_only_role_result_authority() {
        let first = attempt(1);
        let second = attempt(2);
        assert!(
            authorize_command(HostExecutionContext::Role(first), &submission(first, false)).is_ok()
        );
        assert_eq!(
            authorize_command(
                HostExecutionContext::Role(second),
                &submission(first, false)
            )
            .expect_err("mismatched attempt")
            .kind(),
            ErrorKind::InvalidTransition,
        );
        assert_eq!(
            authorize_command(
                HostExecutionContext::Effect(
                    crate::EffectCheckout::new(
                        "P01/I01/S01/C01/V01".parse().expect("revision"),
                        crate::ActionKind::CycleVerification,
                        crate::EffectAttemptNumber::INITIAL,
                    )
                    .expect("checkout"),
                ),
                &submission(first, false)
            )
            .expect_err("effect cannot submit role result")
            .kind(),
            ErrorKind::InvalidTransition,
        );
    }

    #[test]
    fn coordinator_can_return_but_cannot_fabricate_role_evidence() {
        let attempt = attempt(1);
        assert!(
            authorize_command(
                HostExecutionContext::Coordinator,
                &submission(attempt, true)
            )
            .is_ok()
        );
        assert_eq!(
            authorize_command(
                HostExecutionContext::Coordinator,
                &submission(attempt, false)
            )
            .expect_err("coordinator review evidence")
            .kind(),
            ErrorKind::InvalidTransition,
        );
    }
}
