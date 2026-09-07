use std::sync::{Arc, Mutex};

use pisct_db::{Database, Preparation};
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use crate::{
    Command, CommandResult, ErrorKind, LedgerConfig, LedgerError, NavigationQuery,
    NavigationResult, Phase, Query, QueryResult, Result,
    store::{Authority, CommitResult, Persistence},
};

struct Admission {
    closed: bool,
}

/// One-way shutdown capability.
#[derive(Clone)]
pub struct LedgerShutdown {
    token: CancellationToken,
    admission: Arc<Mutex<Admission>>,
}

impl LedgerShutdown {
    /// Closes admission and requests an orderly drain.
    pub fn request(&self) {
        let mut admission = self
            .admission
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        admission.closed = true;
        self.token.cancel();
    }

    #[must_use]
    pub fn is_requested(&self) -> bool {
        self.token.is_cancelled()
    }
}

/// Why the owner stopped normally.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ServeExit {
    ShutdownRequested,
    HandlesDropped,
}

enum Request {
    Command {
        command: Command,
        response: oneshot::Sender<Result<CommandResult>>,
    },
    Query {
        query: Query,
        response: oneshot::Sender<Result<QueryResult>>,
    },
    Navigate {
        query: NavigationQuery,
        response: oneshot::Sender<Result<NavigationResult>>,
    },
}

/// Cloneable, bounded caller capability.
#[derive(Clone)]
pub struct LedgerHandle {
    sender: mpsc::Sender<Request>,
    shutdown: LedgerShutdown,
}

impl LedgerHandle {
    /// Admits one authoritative mutation into the FIFO mailbox.
    pub async fn command(&self, command: Command) -> Result<CommandResult> {
        let (response, receive) = oneshot::channel();
        self.admit(Request::Command { command, response }).await?;
        receive.await.map_err(|_| unavailable())?
    }

    /// Admits one read-only query into the FIFO mailbox.
    pub async fn query(&self, query: Query) -> Result<QueryResult> {
        let (response, receive) = oneshot::channel();
        self.admit(Request::Query { query, response }).await?;
        receive.await.map_err(|_| unavailable())?
    }

    /// Reads bounded current or exact navigation through the same FIFO owner.
    pub async fn navigate(&self, query: NavigationQuery) -> Result<NavigationResult> {
        let (response, receive) = oneshot::channel();
        self.admit(Request::Navigate { query, response }).await?;
        receive.await.map_err(|_| unavailable())?
    }

    async fn admit(&self, request: Request) -> Result<()> {
        let permit = self
            .shutdown
            .token
            .run_until_cancelled(self.sender.reserve())
            .await
            .ok_or_else(shutdown_error)?
            .map_err(|_| unavailable())?;
        let admission = self
            .shutdown
            .admission
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if admission.closed {
            return Err(shutdown_error());
        }
        permit.send(request);
        Ok(())
    }
}

/// Non-cloneable owner of the ledger database family and FIFO actor.
pub struct LedgerOwner {
    receiver: mpsc::Receiver<Request>,
    seed_sender: Option<mpsc::Sender<Request>>,
    shutdown: LedgerShutdown,
    persistence: Persistence,
    authority: Authority,
}

impl LedgerOwner {
    /// Loads or initializes the ledger namespace in a caller-owned database.
    pub async fn open(database: Database, config: LedgerConfig) -> Result<Self> {
        let capacity = config.limits().mailbox_capacity();
        let (persistence, authority) = Persistence::open(database, config.limits().clone()).await?;
        Ok(Self::from_parts(persistence, authority, capacity))
    }

    /// Reconstructs existing ledger authority from the caller's shared database
    /// preparation. This performs no I/O and never initializes missing storage.
    pub fn open_prepared(
        database: Database,
        preparation: Preparation,
        config: LedgerConfig,
    ) -> Result<Self> {
        let capacity = config.limits().mailbox_capacity();
        let (persistence, authority) =
            Persistence::open_prepared(database, preparation, config.limits().clone())?;
        Ok(Self::from_parts(persistence, authority, capacity))
    }

    fn from_parts(persistence: Persistence, authority: Authority, capacity: usize) -> Self {
        let (sender, receiver) = mpsc::channel(capacity);
        let shutdown = LedgerShutdown {
            token: CancellationToken::new(),
            admission: Arc::new(Mutex::new(Admission { closed: false })),
        };
        Self {
            receiver,
            seed_sender: Some(sender),
            shutdown,
            persistence,
            authority,
        }
    }

    #[must_use]
    pub fn handle(&self) -> LedgerHandle {
        LedgerHandle {
            sender: self
                .seed_sender
                .as_ref()
                .expect("seed sender exists before run")
                .clone(),
            shutdown: self.shutdown.clone(),
        }
    }

    #[must_use]
    pub fn shutdown(&self) -> LedgerShutdown {
        self.shutdown.clone()
    }

    /// Runs the owner inline on the caller's Tokio task.
    ///
    /// The returned future owns the database authority. Dropping or cancelling
    /// it drops that authority and closes admission; this crate never spawns or
    /// detaches an authority-owning task.
    pub async fn run(mut self) -> Result<ServeExit> {
        drop(self.seed_sender.take());
        let exit = loop {
            match self
                .shutdown
                .token
                .run_until_cancelled(self.receiver.recv())
                .await
            {
                None => {
                    self.receiver.close();
                    break ServeExit::ShutdownRequested;
                }
                Some(Some(request)) => self.process(request).await,
                Some(None) => break ServeExit::HandlesDropped,
            }
        };
        while let Some(request) = self.receiver.recv().await {
            self.process(request).await;
        }
        Ok(exit)
    }

    async fn process(&mut self, request: Request) {
        match request {
            Request::Navigate { query, response } => {
                let _ = response.send(self.authority.navigate(query, self.persistence.limits()));
            }
            Request::Query { query, response } => {
                let _ = response.send(self.authority.query(query, self.persistence.limits()));
            }
            Request::Command { command, response } => {
                let result = match self.authority.prepare(&self.persistence, command) {
                    Err(error) => Err(error),
                    Ok(prepared) => {
                        match self.persistence.commit(&self.authority, prepared).await {
                            Err(error) => Err(error),
                            Ok((result, CommitResult::Applied(authority))) => {
                                self.authority = authority;
                                Ok(result)
                            }
                            Ok((_, CommitResult::Diverged(authority, error))) => {
                                self.authority = authority;
                                Err(error)
                            }
                        }
                    }
                };
                let _ = response.send(result);
            }
        }
    }
}

impl Drop for LedgerOwner {
    fn drop(&mut self) {
        self.receiver.close();
        self.shutdown.request();
    }
}

fn shutdown_error() -> LedgerError {
    LedgerError::message(
        ErrorKind::Shutdown,
        Phase::Admission,
        "ledger admission is closed",
    )
}

fn unavailable() -> LedgerError {
    LedgerError::message(
        ErrorKind::Shutdown,
        Phase::Admission,
        "ledger owner is unavailable",
    )
}
