use pisct_core::CoreShutdown;
use pisct_ledger::LedgerShutdown;
use tokio::{sync::watch, task::JoinHandle};
use tokio_util::sync::CancellationToken;

use crate::{ErrorKind, HostError, Phase, Result, mutation::MutationShutdown};

pub(crate) type CoreTask = JoinHandle<pisct_core::Result<pisct_core::ServeExit>>;
pub(crate) type LedgerTask = JoinHandle<pisct_ledger::Result<pisct_ledger::ServeExit>>;
pub(crate) type MutationTask = JoinHandle<()>;

#[derive(Clone, Debug)]
struct OwnerFailure {
    kind: ErrorKind,
    message: String,
}

/// Read-only failure observation plus one-way owner shutdown.
#[derive(Clone)]
pub(crate) struct OwnerSupervision {
    shutdown: CancellationToken,
    failure: watch::Receiver<Option<OwnerFailure>>,
}

impl OwnerSupervision {
    pub(crate) fn spawn(
        core_shutdown: CoreShutdown,
        ledger_shutdown: LedgerShutdown,
        mutation_shutdown: MutationShutdown,
        core_task: CoreTask,
        ledger_task: LedgerTask,
        mutation_task: MutationTask,
    ) -> (Self, JoinHandle<Result<()>>) {
        let shutdown = CancellationToken::new();
        let (failure_sender, failure) = watch::channel(None);
        let supervision = Self {
            shutdown: shutdown.clone(),
            failure,
        };
        let task = tokio::spawn(supervise(
            shutdown,
            failure_sender,
            core_shutdown,
            ledger_shutdown,
            mutation_shutdown,
            core_task,
            ledger_task,
            mutation_task,
        ));
        (supervision, task)
    }

    pub(crate) fn request_shutdown(&self) {
        self.shutdown.cancel();
    }

    pub(crate) async fn failure(&self) -> HostError {
        let mut receiver = self.failure.clone();
        loop {
            if let Some(failure) = receiver.borrow().clone() {
                return HostError::message(failure.kind, Phase::Session, failure.message);
            }
            if receiver.changed().await.is_err() {
                return HostError::message(
                    ErrorKind::Internal,
                    Phase::Session,
                    "owner supervisor stopped while a session remained active",
                );
            }
        }
    }
}

enum Trigger {
    Shutdown,
    Core(std::result::Result<pisct_core::Result<pisct_core::ServeExit>, tokio::task::JoinError>),
    Ledger(
        std::result::Result<pisct_ledger::Result<pisct_ledger::ServeExit>, tokio::task::JoinError>,
    ),
    Mutation(std::result::Result<(), tokio::task::JoinError>),
}

#[expect(
    clippy::too_many_arguments,
    reason = "the supervisor must own every shutdown capability and JoinHandle"
)]
async fn supervise(
    shutdown: CancellationToken,
    failure_sender: watch::Sender<Option<OwnerFailure>>,
    core_shutdown: CoreShutdown,
    ledger_shutdown: LedgerShutdown,
    mutation_shutdown: MutationShutdown,
    mut core_task: CoreTask,
    mut ledger_task: LedgerTask,
    mut mutation_task: MutationTask,
) -> Result<()> {
    let trigger = tokio::select! {
        biased;
        result = &mut core_task => Trigger::Core(result),
        result = &mut ledger_task => Trigger::Ledger(result),
        result = &mut mutation_task => Trigger::Mutation(result),
        () = shutdown.cancelled() => Trigger::Shutdown,
    };

    let mut failures = Vec::new();
    let mut core_complete = false;
    let mut ledger_complete = false;
    let mut mutation_complete = false;
    match trigger {
        Trigger::Shutdown => {}
        Trigger::Core(result) => {
            core_complete = true;
            failures.push(core_completion(result, true).expect("early core completion fails"));
        }
        Trigger::Ledger(result) => {
            ledger_complete = true;
            failures.push(ledger_completion(result, true).expect("early ledger completion fails"));
        }
        Trigger::Mutation(result) => {
            mutation_complete = true;
            failures
                .push(mutation_completion(result, true).expect("early mutation completion fails"));
        }
    }

    if let Some(primary) = failures.first() {
        let _ = failure_sender.send(Some(OwnerFailure {
            kind: primary.kind(),
            message: primary.to_string(),
        }));
    }

    // Mutations drain while their target owners are still available.
    mutation_shutdown.request();
    if !mutation_complete
        && let Some(error) = mutation_completion((&mut mutation_task).await, false)
    {
        failures.push(error);
    }

    // Both domain shutdowns are always requested and both handles are joined,
    // regardless of mutation cleanup or the other domain's outcome.
    core_shutdown.cancel();
    ledger_shutdown.request();
    let (core_result, ledger_result) = tokio::join!(
        async {
            if core_complete {
                None
            } else {
                Some((&mut core_task).await)
            }
        },
        async {
            if ledger_complete {
                None
            } else {
                Some((&mut ledger_task).await)
            }
        }
    );
    if let Some(result) = core_result
        && let Some(error) = core_completion(result, false)
    {
        failures.push(error);
    }
    if let Some(result) = ledger_result
        && let Some(error) = ledger_completion(result, false)
    {
        failures.push(error);
    }

    if failures.is_empty() {
        Ok(())
    } else {
        Err(HostError::aggregate(failures))
    }
}

fn core_completion(
    result: std::result::Result<pisct_core::Result<pisct_core::ServeExit>, tokio::task::JoinError>,
    early: bool,
) -> Option<HostError> {
    match result {
        Ok(Ok(exit)) if early => Some(HostError::message(
            ErrorKind::Core,
            Phase::Shutdown,
            format!("core owner stopped before host shutdown: {exit:?}"),
        )),
        Ok(Ok(_)) => None,
        Ok(Err(error)) => Some(HostError::with_source(
            ErrorKind::Core,
            Phase::Shutdown,
            "core owner failed",
            error,
        )),
        Err(error) => Some(HostError::with_source(
            ErrorKind::Core,
            Phase::Shutdown,
            "core owner task panicked or was cancelled",
            error,
        )),
    }
}

fn ledger_completion(
    result: std::result::Result<
        pisct_ledger::Result<pisct_ledger::ServeExit>,
        tokio::task::JoinError,
    >,
    early: bool,
) -> Option<HostError> {
    match result {
        Ok(Ok(exit)) if early => Some(HostError::message(
            ErrorKind::Ledger,
            Phase::Shutdown,
            format!("ledger owner stopped before host shutdown: {exit:?}"),
        )),
        Ok(Ok(_)) => None,
        Ok(Err(error)) => Some(HostError::with_source(
            ErrorKind::Ledger,
            Phase::Shutdown,
            "ledger owner failed",
            error,
        )),
        Err(error) => Some(HostError::with_source(
            ErrorKind::Ledger,
            Phase::Shutdown,
            "ledger owner task panicked or was cancelled",
            error,
        )),
    }
}

fn mutation_completion(
    result: std::result::Result<(), tokio::task::JoinError>,
    early: bool,
) -> Option<HostError> {
    match result {
        Ok(()) if early => Some(HostError::message(
            ErrorKind::Internal,
            Phase::Shutdown,
            "host mutation owner stopped before host shutdown",
        )),
        Ok(()) => None,
        Err(error) => Some(HostError::with_source(
            ErrorKind::Internal,
            Phase::Shutdown,
            "host mutation owner task panicked or was cancelled",
            error,
        )),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use pisct_core::{CoreConfig, CoreOwner};
    use pisct_db::Database;
    use pisct_git::{GitLimits, GitRuntime};
    use pisct_ledger::{LedgerConfig, LedgerOwner};
    use tokio::time::{Duration, timeout};

    use super::*;
    use crate::mutation::MutationOwner;

    async fn owners(
        path: &Path,
    ) -> (
        CoreOwner,
        LedgerOwner,
        crate::mutation::MutationOwner,
        pisct_core::CoreHandle,
        pisct_ledger::LedgerHandle,
    ) {
        let database = Database::open(path).await.expect("database");
        let ledger = LedgerOwner::open(database.clone(), LedgerConfig::default())
            .await
            .expect("ledger");
        let git = GitRuntime::new(GitLimits::default()).expect("Git runtime");
        let core = CoreOwner::open(database, git, CoreConfig::default())
            .await
            .expect("core");
        let core_handle = core.handle();
        let ledger_handle = ledger.handle();
        let mutations = MutationOwner::new(core_handle.clone(), ledger_handle.clone(), 4);
        (core, ledger, mutations, core_handle, ledger_handle)
    }

    #[tokio::test]
    async fn early_normal_core_completion_is_reported_and_drives_cleanup() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let (core, ledger, mutations, _core_handle, _ledger_handle) =
            owners(&directory.path().join("state.db")).await;
        let core_shutdown = core.shutdown();
        let force_early_stop = core_shutdown.clone();
        let ledger_shutdown = ledger.shutdown();
        let mutation_shutdown = mutations.shutdown();
        let mutation_handle = mutations.handle();
        let core_task = tokio::spawn(core.run());
        let ledger_task = tokio::spawn(ledger.run());
        let mutation_task = tokio::spawn(mutations.run());
        let (supervision, supervisor_task) = OwnerSupervision::spawn(
            core_shutdown,
            ledger_shutdown,
            mutation_shutdown,
            core_task,
            ledger_task,
            mutation_task,
        );

        force_early_stop.cancel();
        let failure = timeout(Duration::from_secs(2), supervision.failure())
            .await
            .expect("early completion must wake sessions");
        assert_eq!(failure.kind(), ErrorKind::Core);
        assert!(failure.to_string().contains("stopped before host shutdown"));

        drop(mutation_handle);
        supervision.request_shutdown();
        let result = timeout(Duration::from_secs(2), supervisor_task)
            .await
            .expect("supervisor must finish")
            .expect("supervisor task must join");
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn mutation_panic_still_shuts_down_and_joins_both_domains() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let (core, ledger, mutations, core_handle, ledger_handle) =
            owners(&directory.path().join("state.db")).await;
        let core_shutdown = core.shutdown();
        let observed_core_shutdown = core_shutdown.clone();
        let ledger_shutdown = ledger.shutdown();
        let observed_ledger_shutdown = ledger_shutdown.clone();
        let mutation_shutdown = mutations.shutdown();
        let core_task = tokio::spawn(core.run());
        let ledger_task = tokio::spawn(ledger.run());
        let mutation_task = tokio::spawn(async move { panic!("injected mutation panic") });
        let (_supervision, supervisor_task) = OwnerSupervision::spawn(
            core_shutdown,
            ledger_shutdown,
            mutation_shutdown,
            core_task,
            ledger_task,
            mutation_task,
        );

        let result = timeout(Duration::from_secs(2), supervisor_task)
            .await
            .expect("supervisor must finish")
            .expect("supervisor task must join");
        assert!(result.is_err());
        assert!(observed_core_shutdown.is_cancelled());
        assert!(observed_ledger_shutdown.is_requested());
        drop((core_handle, ledger_handle, mutations));
    }
}
