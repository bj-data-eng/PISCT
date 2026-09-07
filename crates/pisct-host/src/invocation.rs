//! One resolved workspace, one preparation, one domain command. No service gate.

use pisct_core::{
    Command, CommandResult, CoreConfig, CoreOwner, CoreReader, HostExecutionContext, WorkspaceName,
};
use pisct_db::Database;
use pisct_ledger::{LedgerConfig, LedgerOwner, LedgerReader};

use crate::application::{
    core_error, ledger_error, new_git, validate_binding, validate_namespaces,
};
use crate::registry::{database_error, invalid};
use crate::{Application, ErrorKind, HostError, Phase, Result};

impl Application {
    /// Executes exactly the caller's command and guards. Preparation conflicts
    /// return to the caller; the application never replaces guards or retries.
    pub async fn command_core(
        &self,
        workspace: &WorkspaceName,
        context: HostExecutionContext,
        command: Command,
    ) -> Result<CommandResult> {
        if command_workspace(&command) != workspace {
            return Err(invalid(
                "command workspace differs from the selected database",
            ));
        }
        let location = self.registered_workspace(workspace).await?;
        let database = Database::open_existing(location.database())
            .await
            .map_err(database_error)?;
        let preparation = database.prepare().await.map_err(database_error)?;
        validate_binding(preparation.snapshot(), workspace)?;
        let ledger = LedgerReader::from_snapshot(preparation.snapshot(), LedgerConfig::default())
            .map_err(ledger_error)?;
        let git = new_git()?;
        let opened =
            CoreOwner::open_prepared(database, preparation, git.clone(), CoreConfig::default());
        let owner = match opened {
            Ok(owner) => owner,
            Err(error) => {
                let _ = git.shutdown().await;
                return Err(core_error(error));
            }
        };
        if let Err(error) = validate_namespaces(workspace, owner.reader(), &ledger) {
            let _ = git.shutdown().await;
            return Err(error);
        }
        let handle = owner.handle();
        let shutdown = owner.shutdown();
        // These futures are owned and awaited together. CLI signal termination
        // is a process crash, handled by DB atomicity and unchanged reconciliation,
        // not an application promise to survive process destruction.
        let (closed, result) = tokio::join!(owner.run(), async {
            let result = handle.command_in(context, command).await;
            shutdown.cancel();
            result
        });
        complete(
            result.map_err(core_error),
            closed.map(|_| ()).map_err(core_error),
        )
    }

    /// Ledger and core quiescence use one captured snapshot. A role checkout
    /// racing this purge changes the private DB revision, so both cannot commit.
    pub async fn command_ledger(
        &self,
        workspace: &WorkspaceName,
        command: pisct_ledger::Command,
    ) -> Result<pisct_ledger::CommandResult> {
        if command.guard().workspace().as_str() != workspace.as_str() {
            return Err(invalid(
                "ledger command workspace differs from selected database",
            ));
        }
        let location = self.registered_workspace(workspace).await?;
        let database = Database::open_existing(location.database())
            .await
            .map_err(database_error)?;
        let preparation = database.prepare().await.map_err(database_error)?;
        validate_binding(preparation.snapshot(), workspace)?;
        let ledger = LedgerReader::from_snapshot(preparation.snapshot(), LedgerConfig::default())
            .map_err(ledger_error)?;
        let mut core =
            CoreReader::from_snapshot(preparation.snapshot(), new_git()?, CoreConfig::default())
                .map_err(core_error)?;
        let checked = async {
            validate_namespaces(workspace, &core, &ledger)?;
            if matches!(&command, pisct_ledger::Command::Purge(_)) {
                let pisct_core::QueryResult::WorkspaceQuiescence(view) = core.query(pisct_core::Query::WorkspaceQuiescence(pisct_core::WorkspaceQuiescenceQuery::new(workspace.clone()))).await.map_err(core_error)? else { unreachable!("exact owner result") };
                if !view.is_quiescent() { return Err(HostError::message(ErrorKind::Conflict, Phase::Invocation, "workspace has live assignments; inspect owners and return them explicitly before purge")); }
            }
            Ok(())
        }.await;
        let cleanup = core.shutdown().await.map_err(core_error);
        checked?;
        cleanup?;
        let owner = LedgerOwner::open_prepared(database, preparation, LedgerConfig::default())
            .map_err(ledger_error)?;
        let handle = owner.handle();
        let shutdown = owner.shutdown();
        let (closed, result) = tokio::join!(owner.run(), async {
            let result = handle.command(command).await;
            shutdown.request();
            result
        });
        complete(
            result.map_err(ledger_error),
            closed.map(|_| ()).map_err(ledger_error),
        )
    }
}

fn complete<T>(result: Result<T>, cleanup: Result<()>) -> Result<T> {
    match (result, cleanup) {
        (Ok(value), Ok(())) => Ok(value),
        (Err(error), Ok(())) => Err(error),
        (Ok(_), Err(error)) => Err(HostError::with_source(
            ErrorKind::OutcomeUnknown,
            Phase::Shutdown,
            "command returned successfully but owner cleanup failed; reconcile the original request unchanged",
            error,
        )),
        (Err(primary), Err(cleanup)) => Err(HostError::aggregate(vec![primary, cleanup])),
    }
}

fn command_workspace(command: &Command) -> &WorkspaceName {
    match command {
        Command::ConfirmRepository(value) => value.preview().preview().repository().workspace(),
        Command::CreateProjectDraft(value) => value.project().workspace(),
        Command::StartDraft(value) => value.project().workspace(),
        Command::ReplaceDraft(value) => value.project().workspace(),
        Command::PatchDraft(value) => value.project().workspace(),
        Command::RebaseDraft(value) => value.project().workspace(),
        Command::AbandonDraft(value) => value.project().workspace(),
        Command::MoveDraftSubtree(value) => value.project().workspace(),
        Command::PublishDraft(value) => value.project().workspace(),
        Command::EstablishLifecycleBasis(value) => value.project().workspace(),
        Command::CheckoutRole(value) => value.project().workspace(),
        Command::SubmitRole(value) => value.project().workspace(),
        Command::SubmitAttestation(value) => value.project().workspace(),
        Command::ResolveFinding(value) => value.project().workspace(),
        Command::ConfirmCandidate(value) => value.project().workspace(),
        Command::AbandonCandidate(value) => value.project().workspace(),
        Command::DeleteDraftProject(value) => value.project().workspace(),
        Command::SetProjectArchived(value) => value.project().workspace(),
        Command::PurgePlanningPath(value) => value.project().workspace(),
    }
}
