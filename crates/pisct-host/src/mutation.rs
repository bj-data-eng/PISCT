use std::sync::{Arc, Mutex};

use pisct_core::{
    Command as CoreCommand, CommandResult as CoreCommandResult, CoreError, CoreHandle,
    HostExecutionContext, Query as CoreQuery, QueryResult as CoreQueryResult,
    WorkspaceName as CoreWorkspaceName, WorkspaceQuiescenceQuery,
};
use pisct_ledger::{
    Command as LedgerCommand, CommandResult as LedgerCommandResult, LedgerError, LedgerHandle,
};
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use crate::generation::{GenerationFailure, GenerationRequest, GenerationResult};

struct Admission {
    closed: bool,
}

#[derive(Clone)]
pub(crate) struct MutationShutdown {
    token: CancellationToken,
    admission: Arc<Mutex<Admission>>,
}

impl MutationShutdown {
    pub(crate) fn request(&self) {
        let mut admission = self
            .admission
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !admission.closed {
            admission.closed = true;
            self.token.cancel();
        }
    }
}

#[derive(Clone)]
pub(crate) struct MutationHandle {
    sender: mpsc::Sender<Request>,
    shutdown: MutationShutdown,
}

impl MutationHandle {
    pub(crate) async fn generate(
        &self,
        request: GenerationRequest,
    ) -> Result<GenerationResult, MutationFailure> {
        let (response, receiver) = oneshot::channel();
        self.admit(Request::Generate { request, response }).await?;
        receiver.await.map_err(|_| MutationFailure::Unavailable)?
    }

    pub(crate) async fn core(
        &self,
        context: HostExecutionContext,
        command: CoreCommand,
    ) -> Result<CoreCommandResult, MutationFailure> {
        let (response, receiver) = oneshot::channel();
        self.admit(Request::Core {
            context,
            command: Box::new(command),
            response,
        })
        .await?;
        receiver.await.map_err(|_| MutationFailure::Unavailable)?
    }

    pub(crate) async fn ledger(
        &self,
        command: LedgerCommand,
    ) -> Result<LedgerCommandResult, MutationFailure> {
        let (response, receiver) = oneshot::channel();
        self.admit(Request::Ledger { command, response }).await?;
        receiver.await.map_err(|_| MutationFailure::Unavailable)?
    }

    pub(crate) async fn ledger_purge(
        &self,
        workspace: String,
        command: LedgerCommand,
    ) -> Result<LedgerCommandResult, MutationFailure> {
        let (response, receiver) = oneshot::channel();
        self.admit(Request::LedgerPurge {
            workspace,
            command,
            response,
        })
        .await?;
        receiver.await.map_err(|_| MutationFailure::Unavailable)?
    }

    async fn admit(&self, request: Request) -> Result<(), MutationFailure> {
        let permit = self
            .shutdown
            .token
            .run_until_cancelled(self.sender.reserve())
            .await
            .ok_or(MutationFailure::Shutdown)?
            .map_err(|_| MutationFailure::Unavailable)?;
        let admission = self
            .shutdown
            .admission
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if admission.closed {
            return Err(MutationFailure::Shutdown);
        }
        permit.send(request);
        Ok(())
    }
}

enum Request {
    Generate {
        request: GenerationRequest,
        response: oneshot::Sender<Result<GenerationResult, MutationFailure>>,
    },
    Core {
        context: HostExecutionContext,
        command: Box<CoreCommand>,
        response: oneshot::Sender<Result<CoreCommandResult, MutationFailure>>,
    },
    Ledger {
        command: LedgerCommand,
        response: oneshot::Sender<Result<LedgerCommandResult, MutationFailure>>,
    },
    LedgerPurge {
        workspace: String,
        command: LedgerCommand,
        response: oneshot::Sender<Result<LedgerCommandResult, MutationFailure>>,
    },
}

pub(crate) struct MutationOwner {
    receiver: mpsc::Receiver<Request>,
    seed_sender: Option<mpsc::Sender<Request>>,
    shutdown: MutationShutdown,
    core: CoreHandle,
    ledger: LedgerHandle,
    snapshot_limit: pisct_core::GenerationSnapshotLimit,
    output_limit: pisct_generation::GenerationLimits,
}

impl MutationOwner {
    pub(crate) fn new(core: CoreHandle, ledger: LedgerHandle, capacity: usize) -> Self {
        let (sender, receiver) = mpsc::channel(capacity);
        Self {
            receiver,
            seed_sender: Some(sender),
            shutdown: MutationShutdown {
                token: CancellationToken::new(),
                admission: Arc::new(Mutex::new(Admission { closed: false })),
            },
            core,
            ledger,
            snapshot_limit: pisct_core::GenerationSnapshotLimit::default(),
            output_limit: pisct_generation::GenerationLimits::default(),
        }
    }

    pub(crate) fn with_generation_limits(
        mut self,
        snapshot: pisct_core::GenerationSnapshotLimit,
        output: pisct_generation::GenerationLimits,
    ) -> Self {
        self.snapshot_limit = snapshot;
        self.output_limit = output;
        self
    }

    pub(crate) fn handle(&self) -> MutationHandle {
        MutationHandle {
            sender: self
                .seed_sender
                .as_ref()
                .expect("seed sender exists before mutation owner starts")
                .clone(),
            shutdown: self.shutdown.clone(),
        }
    }

    pub(crate) fn shutdown(&self) -> MutationShutdown {
        self.shutdown.clone()
    }

    pub(crate) async fn run(mut self) {
        drop(self.seed_sender.take());
        loop {
            match self
                .shutdown
                .token
                .run_until_cancelled(self.receiver.recv())
                .await
            {
                None => {
                    self.receiver.close();
                    break;
                }
                Some(Some(request)) => self.process(request).await,
                Some(None) => return,
            }
        }
        while let Some(request) = self.receiver.recv().await {
            self.process(request).await;
        }
    }

    async fn process(&self, request: Request) {
        match request {
            Request::Generate { request, response } => {
                let result = crate::generation::generate(
                    &self.core,
                    request,
                    self.snapshot_limit,
                    self.output_limit,
                )
                .await
                .map_err(MutationFailure::Generation);
                let _ = response.send(result);
            }
            Request::Core {
                context,
                command,
                response,
            } => {
                let result = self
                    .core
                    .command_in(context, *command)
                    .await
                    .map_err(MutationFailure::Core);
                let _ = response.send(result);
            }
            Request::Ledger { command, response } => {
                let result = self
                    .ledger
                    .command(command)
                    .await
                    .map_err(MutationFailure::Ledger);
                let _ = response.send(result);
            }
            Request::LedgerPurge {
                workspace,
                command,
                response,
            } => {
                let result = match self.workspace_quiescent(&workspace).await {
                    Ok(()) => self
                        .ledger
                        .command(command)
                        .await
                        .map_err(MutationFailure::Ledger),
                    Err(error) => Err(error),
                };
                let _ = response.send(result);
            }
        }
    }

    async fn workspace_quiescent(&self, workspace: &str) -> Result<(), MutationFailure> {
        let workspace = CoreWorkspaceName::new(workspace.to_owned())
            .map_err(|error| MutationFailure::Invalid(error.to_string()))?;
        let query = CoreQuery::WorkspaceQuiescence(WorkspaceQuiescenceQuery::new(workspace));
        let result = self
            .core
            .query(query)
            .await
            .map_err(MutationFailure::Core)?;
        match result {
            CoreQueryResult::WorkspaceQuiescence(view) if view.is_quiescent() => Ok(()),
            CoreQueryResult::WorkspaceQuiescence(_) => Err(MutationFailure::NotQuiescent),
            _ => Err(MutationFailure::MalformedQuiescence),
        }
    }
}

#[derive(Debug)]
pub(crate) enum MutationFailure {
    Generation(GenerationFailure),
    Core(CoreError),
    Ledger(LedgerError),
    Invalid(String),
    NotQuiescent,
    MalformedQuiescence,
    Shutdown,
    Unavailable,
}

#[cfg(test)]
#[path = "mutation/generation_tests.rs"]
mod generation_tests;
