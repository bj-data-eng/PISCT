//! One resolved workspace, one preparation, one domain command. No service gate.

use pisct_db::Database;
use pisct_ledger::{LedgerConfig, LedgerOwner, LedgerReader, WorkspaceName};

use crate::application::{ledger_error, validate_binding, validate_namespaces};
use crate::registry::{database_error, invalid};
use crate::{Application, ErrorKind, HostError, Phase, Result};

impl Application {
    /// Executes the caller's ledger command and exact guard without refreshing it.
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
        validate_namespaces(workspace, &ledger)?;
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
