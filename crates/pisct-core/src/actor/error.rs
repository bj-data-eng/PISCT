use super::*;

pub(super) fn authorize_command(context: &HostExecutionContext, command: &Command) -> Result<()> {
    let authorized = match (context, command) {
        (HostExecutionContext::Coordinator, Command::SubmitRole(_)) => false,
        #[cfg(test)]
        (HostExecutionContext::Coordinator, Command::SubmitEffect(_)) => false,
        (
            HostExecutionContext::Coordinator,
            Command::ConfirmRepository(_)
            | Command::CreateProjectDraft(_)
            | Command::StartDraft(_)
            | Command::ReplaceDraft(_)
            | Command::PatchDraft(_)
            | Command::RebaseDraft(_)
            | Command::AbandonDraft(_)
            | Command::MoveDraftSubtree(_)
            | Command::PublishDraft(_)
            | Command::EstablishLifecycleBasis(_)
            | Command::CheckoutRole(_)
            | Command::SubmitAttestation(_)
            | Command::ResolveFinding(_)
            | Command::ConfirmCandidate(_)
            | Command::AbandonCandidate(_)
            | Command::DeleteDraftProject(_)
            | Command::SetProjectArchived(_)
            | Command::PurgePlanningPath(_),
        ) => true,
        #[cfg(test)]
        (HostExecutionContext::Coordinator, Command::CheckoutEffect(_)) => true,
        (HostExecutionContext::Role(project, attempt), Command::SubmitRole(request)) => {
            request.project() == project
                && project.project() == attempt.revision().path().project()
                && request.submission().attempt() == *attempt
        }
        #[cfg(test)]
        (HostExecutionContext::Effect(project, checkout), Command::SubmitEffect(request)) => {
            request.project() == project
                && project.project() == checkout.target().path().project()
                && request.submission().outcome().checkout() == *checkout
        }
        (HostExecutionContext::Role(_, _), _) => false,
        #[cfg(test)]
        (HostExecutionContext::Effect(_, _), _) => false,
    };
    if authorized {
        Ok(())
    } else {
        Err(CoreError::message(
            ErrorKind::InvalidTransition,
            match context {
                HostExecutionContext::Role(_, _) => Phase::Attempt,
                #[cfg(test)]
                HostExecutionContext::Effect(_, _) => Phase::Effect,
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

pub(super) fn resource_limit(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::ResourceLimit, Phase::Validate, message)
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

    fn project(workspace: &str) -> crate::ProjectKey {
        crate::ProjectKey::new(
            crate::WorkspaceName::new(workspace).expect("workspace"),
            "P01".parse().expect("project"),
        )
    }

    fn submission_in(workspace: &str, attempt: crate::RoleAttemptPath, returned: bool) -> Command {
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
            crate::SubmitRole::new(project(workspace), crate::ProjectEpoch::INITIAL, submission)
                .expect("submission"),
        )
    }

    fn submission(attempt: crate::RoleAttemptPath, returned: bool) -> Command {
        submission_in("workspace", attempt, returned)
    }

    #[test]
    fn exact_role_context_is_the_only_role_result_authority() {
        let first = attempt(1);
        let second = attempt(2);
        let context = HostExecutionContext::role(project("workspace"), first)
            .expect("role execution context");
        assert!(authorize_command(&context, &submission(first, false)).is_ok());
        assert_eq!(
            authorize_command(
                &HostExecutionContext::role(project("workspace"), second)
                    .expect("role execution context"),
                &submission(first, false)
            )
            .expect_err("mismatched attempt")
            .kind(),
            ErrorKind::InvalidTransition,
        );
    }

    #[test]
    fn coordinator_cannot_return_or_submit_role_evidence() {
        let attempt = attempt(1);
        for command in [submission(attempt, true), submission(attempt, false)] {
            assert_eq!(
                authorize_command(&HostExecutionContext::Coordinator, &command)
                    .expect_err("coordinator role result")
                    .kind(),
                ErrorKind::InvalidTransition,
            );
        }
    }

    #[test]
    fn only_coordinator_can_answer_an_attestation() {
        let project_key = project("workspace");
        let target = "P01/I01/S01/C01/V01".parse().expect("revision");
        let command = Command::SubmitAttestation(
            crate::SubmitAttestation::new(
                project_key,
                crate::ProjectEpoch::INITIAL,
                crate::ActionKind::CycleVerification,
                crate::ActionTarget::Revision(target),
                crate::AttestationContractRevision::INITIAL,
                crate::AttestationAnswer::Yes,
            )
            .expect("attestation submission"),
        );
        assert!(authorize_command(&HostExecutionContext::Coordinator, &command).is_ok());
        assert_eq!(
            authorize_command(
                &HostExecutionContext::role(project("workspace"), attempt(1))
                    .expect("role execution context"),
                &command,
            )
            .expect_err("role cannot answer attestation")
            .kind(),
            ErrorKind::InvalidTransition,
        );
    }

    #[test]
    fn identical_relative_role_paths_do_not_cross_workspaces() {
        let role = attempt(1);
        let foreign_role =
            HostExecutionContext::role(project("foreign"), role).expect("foreign role context");
        assert_eq!(
            authorize_command(&foreign_role, &submission_in("workspace", role, false))
                .expect_err("relative role identity cannot cross workspaces")
                .kind(),
            ErrorKind::InvalidTransition,
        );
    }
}
