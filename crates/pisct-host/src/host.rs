use std::{
    future::Future,
    sync::atomic::{AtomicU64, Ordering},
};

use pisct_core::CoreOwner;
use pisct_db::Database;
use pisct_git::GitRuntime;
use pisct_ledger::LedgerOwner;
use pisct_mcp::Shutdown as McpShutdown;
use pisct_runtime::{
    Host, HostFactory, LeaderContext, Runtime, ServeExit as RuntimeServeExit, Session,
    ShutdownReason,
};
use tokio::task::JoinHandle;

use crate::{
    ErrorKind, HostConfig, HostError, Phase, Result,
    mutation::MutationOwner,
    supervision::OwnerSupervision,
    tools::{PisctCatalog, ToolHost, validate_registries},
};

type SupervisorTask = JoinHandle<Result<()>>;

/// Lazy factory consumed only after the local runtime acquires leadership.
pub struct PisctFactory {
    config: HostConfig,
}

impl PisctFactory {
    #[must_use]
    pub const fn new(config: HostConfig) -> Self {
        Self { config }
    }
}

impl HostFactory for PisctFactory {
    type Host = PisctHost;
    type Error = HostError;

    async fn open(self, context: LeaderContext) -> Result<Self::Host> {
        if context.authority_path().as_path() != self.config.state() {
            return Err(HostError::message(
                ErrorKind::InvalidConfiguration,
                Phase::Construction,
                "leader authority does not match the configured state path",
            ));
        }

        validate_registries().map_err(|message| {
            HostError::message(
                ErrorKind::InvalidConfiguration,
                Phase::Construction,
                message,
            )
        })?;

        let database = Database::open(self.config.state()).await.map_err(|error| {
            HostError::with_source(
                ErrorKind::Persistence,
                Phase::Construction,
                "PISCT database could not be opened",
                error,
            )
        })?;
        let ledger = LedgerOwner::open(database.clone(), self.config.ledger().clone())
            .await
            .map_err(|error| {
                HostError::with_source(
                    ErrorKind::Ledger,
                    Phase::Construction,
                    "ledger owner could not be opened",
                    error,
                )
            })?;
        let git = GitRuntime::new(self.config.git().clone()).map_err(|error| {
            HostError::with_source(
                ErrorKind::Core,
                Phase::Construction,
                "passive Git runtime could not be constructed",
                error,
            )
        })?;
        let core = match CoreOwner::open(database, git.clone(), self.config.core().clone()).await {
            Ok(core) => core,
            Err(error) => {
                let _ = git.shutdown().await;
                return Err(HostError::with_source(
                    ErrorKind::Core,
                    Phase::Construction,
                    "coordination core could not be opened",
                    error,
                ));
            }
        };
        drop(git);

        let core_handle = core.handle();
        let core_shutdown = core.shutdown();
        let ledger_handle = ledger.handle();
        let ledger_shutdown = ledger.shutdown();
        let mutations = MutationOwner::new(core_handle.clone(), ledger_handle.clone(), 64)
            .with_generation_limits(
                self.config.generation_snapshot(),
                self.config.generation_output(),
            );
        let mutation_handle = mutations.handle();
        let mutation_shutdown = mutations.shutdown();
        let tool_host = ToolHost::new(core_handle, ledger_handle, mutation_handle);

        // Catalog/schema validation is deterministic and belongs to host
        // construction, never to the first client request.
        drop(
            PisctCatalog::bind(self.config.server().clone(), tool_host.clone()).map_err(
                |error| {
                    HostError::with_source(
                        ErrorKind::Protocol,
                        Phase::Construction,
                        "MCP tool catalog could not be bound",
                        error,
                    )
                },
            )?,
        );

        let core_task = tokio::spawn(core.run());
        let ledger_task = tokio::spawn(ledger.run());
        let mutation_task = tokio::spawn(mutations.run());
        let (owners, supervisor_task) = OwnerSupervision::spawn(
            core_shutdown,
            ledger_shutdown,
            mutation_shutdown,
            core_task,
            ledger_task,
            mutation_task,
        );
        Ok(PisctHost {
            server: self.config.server().clone(),
            tool_host,
            owners,
            supervisor_task: Some(supervisor_task),
            peer_failure_count: AtomicU64::new(0),
        })
    }
}

/// Elected application host shared by the direct and authenticated sessions.
pub struct PisctHost {
    server: pisct_mcp::ServerConfig,
    tool_host: ToolHost,
    owners: OwnerSupervision,
    supervisor_task: Option<SupervisorTask>,
    peer_failure_count: AtomicU64,
}

impl Host for PisctHost {
    type Error = HostError;

    fn serve_session(&self, session: Session) -> impl Future<Output = Result<()>> + Send + '_ {
        let server = self.server.clone();
        let host = self.tool_host.clone();
        let owners = self.owners.clone();
        async move {
            let server = PisctCatalog::bind(server, host).map_err(|error| {
                HostError::with_source(
                    ErrorKind::Protocol,
                    Phase::Session,
                    "MCP tool catalog could not be bound for a session",
                    error,
                )
            })?;
            let (reader, writer, cancellation) = session.into_parts();
            let shutdown = McpShutdown::new();
            let serving = server.serve_io(reader, writer, shutdown.clone());
            tokio::pin!(serving);
            let exit = tokio::select! {
                biased;
                owner_failure = owners.failure() => {
                    shutdown.cancel();
                    let protocol_result = serving.await.map(|_| ()).map_err(|error| {
                        HostError::with_source(
                            ErrorKind::Protocol,
                            Phase::Session,
                            "MCP session also failed while owner shutdown propagated",
                            error,
                        )
                    });
                    return match protocol_result {
                        Ok(()) => Err(owner_failure),
                        Err(protocol_failure) => {
                            Err(HostError::aggregate(vec![owner_failure, protocol_failure]))
                        }
                    };
                }
                () = cancellation.cancelled() => {
                    shutdown.cancel();
                    serving.await
                }
                result = &mut serving => result,
            }
            .map_err(|error| {
                HostError::with_source(
                    ErrorKind::Protocol,
                    Phase::Session,
                    "MCP session failed",
                    error,
                )
            })?;
            let _ = exit;
            Ok(())
        }
    }

    fn observe_peer_failure(&self, _error: Self::Error) {
        self.peer_failure_count.fetch_add(1, Ordering::Relaxed);
    }

    fn shutdown(
        &mut self,
        _reason: ShutdownReason,
    ) -> impl Future<Output = Result<()>> + Send + 'static {
        self.owners.request_shutdown();
        let supervisor_task = self.supervisor_task.take();
        async move {
            let Some(task) = supervisor_task else {
                return Ok(());
            };
            task.await.map_err(|error| {
                HostError::with_source(
                    ErrorKind::Shutdown,
                    Phase::Shutdown,
                    "owner supervisor task panicked or was cancelled",
                    error,
                )
            })?
        }
    }
}

/// Elects local authority and serves the process standard streams.
pub async fn serve_stdio(config: HostConfig) -> Result<RuntimeServeExit> {
    let runtime_config = config.runtime().clone();
    Runtime::new(runtime_config, PisctFactory::new(config))
        .serve_stdio()
        .await
        .map_err(|error| {
            HostError::with_source(
                ErrorKind::Runtime,
                Phase::Election,
                "local PISCT runtime failed",
                error,
            )
        })
}
