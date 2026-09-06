use std::future::Future;

use tokio::{
    runtime::Handle,
    time::{Instant, sleep_until, timeout_at},
};
use tokio_util::task::TaskTracker;

use crate::{
    ErrorKind, FollowerConnection, Phase, RuntimeConfig, ServeError,
    authority::{Authority, DiscoveryState},
    config::deadline_from,
    connection::{ConnectionAttempt, connect_follower},
};

/// Attaches to an existing authenticated leader without participating in election.
///
/// This operation only reads validated discovery state and connects to its
/// published loopback endpoint. It never acquires authority, invokes a host
/// factory, opens the authority base path, or starts a process. Unpublished,
/// stale, and temporarily unreachable leaders are retried within
/// [`crate::RuntimeLimits::election_timeout`], then return
/// [`ErrorKind::Unavailable`]. Invalid discovery records fail closed with
/// [`ErrorKind::Authority`]. Failed authentication returns
/// [`ErrorKind::Authentication`], or [`ErrorKind::Timeout`] if its deadline
/// expires, with [`Phase::Authentication`]. No endpoint or authentication
/// generation escapes.
///
/// The caller supplies a cancellation future, such as a cancellation token's
/// `cancelled()` future or [`std::future::pending`] when no explicit cancellation
/// is needed. If it resolves during attachment, this returns
/// [`ErrorKind::Cancelled`]. Cancellation is biased ahead of connection progress.
/// It does not govern the returned connection: the caller then owns its stream
/// and protocol lifecycle, including shutdown and any fresh attachment.
///
/// Explicit cancellation waits for outstanding read-only discovery work to
/// finish. Dropping this future closes any in-progress socket and retains an
/// outstanding discovery task until it finishes. The caller must keep its Tokio
/// runtime alive for that cleanup. No authority cleanup or mutation is needed.
pub async fn connect_existing(
    config: RuntimeConfig,
    cancellation: impl Future<Output = ()> + Send,
) -> Result<FollowerConnection, ServeError> {
    let runtime = Handle::try_current().map_err(|error| {
        ServeError::with_source(
            ErrorKind::Unavailable,
            Phase::Discovery,
            "attachment requires a caller-owned Tokio runtime",
            error,
        )
    })?;
    let discovery_tasks = DiscoveryTasks::new(runtime);
    let deadline = deadline_from(
        Instant::now(),
        config.limits().election_timeout(),
        Phase::Discovery,
    )?;
    let outcome = tokio::select! {
        biased;
        () = cancellation => Err(ServeError::message(
            ErrorKind::Cancelled,
            Phase::Discovery,
            "existing-leader attachment was cancelled",
        )),
        outcome = timeout_at(deadline, attach(&config, &discovery_tasks.tracker, deadline)) => {
            outcome.unwrap_or_else(|_| Err(ServeError::message(
                ErrorKind::Unavailable,
                Phase::Discovery,
                "no authenticated existing leader became available before the attachment deadline",
            )))
        }
    };
    discovery_tasks.finish().await;
    outcome
}

async fn attach(
    config: &RuntimeConfig,
    tasks: &TaskTracker,
    deadline: Instant,
) -> Result<FollowerConnection, ServeError> {
    let authority = Authority::new(config.authority());
    loop {
        let inspected = authority.clone();
        let discovery = tasks
            .spawn_blocking(move || inspected.read_discovery())
            .await
            .map_err(|error| {
                ServeError::with_source(
                    if error.is_panic() {
                        ErrorKind::Panic
                    } else {
                        ErrorKind::Cancelled
                    },
                    Phase::Discovery,
                    "owned discovery task did not complete normally",
                    error,
                )
            })?
            .map_err(|error| error.into_serve(Phase::Discovery))?;
        if let DiscoveryState::Published(discovery) = discovery {
            match connect_follower(discovery, config.limits(), deadline).await? {
                ConnectionAttempt::Connected(stream) => return Ok(FollowerConnection::new(stream)),
                ConnectionAttempt::AuthenticationFailed(error) => return Err(error),
                ConnectionAttempt::Unreachable => {}
            }
        }
        let retry = deadline_from(
            Instant::now(),
            config.limits().retry_interval(),
            Phase::Discovery,
        )?;
        sleep_until(retry.min(deadline)).await;
    }
}

/// Owns read-only blocking work even if the caller drops the attachment future.
struct DiscoveryTasks {
    tracker: TaskTracker,
    runtime: Handle,
}

impl DiscoveryTasks {
    fn new(runtime: Handle) -> Self {
        Self {
            tracker: TaskTracker::new(),
            runtime,
        }
    }

    async fn finish(&self) {
        self.tracker.close();
        self.tracker.wait().await;
    }
}

impl Drop for DiscoveryTasks {
    fn drop(&mut self) {
        self.tracker.close();
        if !self.tracker.is_empty() {
            let tracker = self.tracker.clone();
            // The reaper owns outstanding reads; they never own an authority
            // lease or mutate discovery, including after caller cancellation.
            drop(self.runtime.spawn(async move { tracker.wait().await }));
        }
    }
}

#[cfg(test)]
mod tests;
