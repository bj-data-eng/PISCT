use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use rmcp::ServiceExt;
use tokio::{
    net::TcpListener,
    sync::oneshot,
    task::{JoinHandle, JoinSet},
    time::Instant,
};

use super::{
    SharedRuntimeError, accept_connections,
    authority::{LoopbackEndpoint, RuntimeIdentity, RuntimeLease, RuntimeRecord, remove_if_exists},
};
use crate::coordination::{
    mcp::CoordinationService,
    runtime::{CoordinationRuntime, CoordinationRuntimeConfig},
};

pub(super) const COOPERATIVE_PEER_SHUTDOWN: std::time::Duration = std::time::Duration::from_secs(4);
pub(super) const ABSOLUTE_PEER_SHUTDOWN: std::time::Duration = std::time::Duration::from_secs(5);

#[derive(Debug)]
pub(super) struct LeaderRuntime {
    runtime: Option<CoordinationRuntime>,
    lease: Option<RuntimeLease>,
    tasks: Option<SharedTaskSetOwner>,
}

impl LeaderRuntime {
    pub(super) async fn open(
        config: CoordinationRuntimeConfig,
        identity: RuntimeIdentity,
        lease: RuntimeLease,
    ) -> Result<Self, SharedRuntimeError> {
        Self::open_with_publication_hook(config, identity, lease, |_| Ok(())).await
    }

    pub(super) async fn open_with_publication_hook<F>(
        config: CoordinationRuntimeConfig,
        identity: RuntimeIdentity,
        lease: RuntimeLease,
        before_publication: F,
    ) -> Result<Self, SharedRuntimeError>
    where
        F: FnOnce(&RuntimeLease) -> Result<(), SharedRuntimeError>,
    {
        if !config.dashboard_address.ip().is_loopback() {
            return Err(SharedRuntimeError::InvalidConfiguration(format!(
                "dashboard address '{}' is not loopback",
                config.dashboard_address
            )));
        }

        let listener =
            TcpListener::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)).await?;
        let endpoint = LoopbackEndpoint::from_bound(listener.local_addr()?)?;
        lease.validate_for_publication()?;
        let runtime = CoordinationRuntime::open(config, &lease)
            .await
            .map_err(|error| SharedRuntimeError::Unavailable(error.to_string()))?;
        before_publication(&lease)?;
        lease.validate_for_publication()?;
        remove_if_exists(&lease.paths.record)?;
        let record = RuntimeRecord::new(&identity, lease.generation, endpoint);
        record.publish(&lease.paths)?;

        let service = runtime.service().clone();
        let accept_record = record.clone();
        let tasks = SharedTaskSetOwner::spawn(listener, service, accept_record);
        Ok(Self {
            runtime: Some(runtime),
            lease: Some(lease),
            tasks: Some(tasks),
        })
    }

    pub(super) async fn serve_stdio(self) -> Result<(), SharedRuntimeError> {
        let service = self
            .runtime
            .as_ref()
            .expect("leader runtime exists until shutdown")
            .service()
            .clone();
        let result = service
            .serve(rmcp::transport::stdio())
            .await
            .map_err(|error| SharedRuntimeError::Mcp(error.to_string()))?
            .waiting()
            .await
            .map(|_| ())
            .map_err(|error| SharedRuntimeError::Mcp(error.to_string()));
        self.shutdown(result).await
    }

    pub(super) async fn shutdown(
        mut self,
        stdio_result: Result<(), SharedRuntimeError>,
    ) -> Result<(), SharedRuntimeError> {
        let shutdown = self
            .tasks
            .as_mut()
            .expect("leader task owner exists until shutdown")
            .shutdown()
            .await;
        match shutdown {
            Ok(()) => {
                drop(self.tasks.take());
                drop(self.runtime.take());
                drop(self.lease.take());
                stdio_result
            }
            Err(unresolved) => {
                let pending_peers = unresolved.pending_peers;
                Box::leak(Box::new(FailClosedRuntimeOwner {
                    _runtime: self
                        .runtime
                        .take()
                        .expect("failed shutdown retains the runtime"),
                    _lease: self
                        .lease
                        .take()
                        .expect("failed shutdown retains the lease"),
                    _tasks: (
                        self.tasks
                            .take()
                            .expect("failed shutdown retains the task owner"),
                        unresolved,
                    ),
                }));
                Err(SharedRuntimeError::IncompleteShutdown { pending_peers })
            }
        }
    }
}

#[derive(Debug)]
struct FailClosedRuntimeOwner<T> {
    _runtime: CoordinationRuntime,
    _lease: RuntimeLease,
    _tasks: T,
}

impl Drop for LeaderRuntime {
    fn drop(&mut self) {
        let retained = (self.runtime.take(), self.lease.take(), self.tasks.take());
        if let (Some(runtime), Some(lease), Some(mut tasks)) = retained {
            tasks.request_shutdown();
            Box::leak(Box::new(FailClosedRuntimeOwner {
                _runtime: runtime,
                _lease: lease,
                _tasks: tasks,
            }));
        }
    }
}
#[derive(Debug, Clone, Copy)]
pub(super) struct PeerShutdownDeadlines {
    pub(super) cooperative: Instant,
    pub(super) absolute: Instant,
}

impl PeerShutdownDeadlines {
    pub(super) fn from_now() -> Self {
        let started = Instant::now();
        Self {
            cooperative: started + COOPERATIVE_PEER_SHUTDOWN,
            absolute: started + ABSOLUTE_PEER_SHUTDOWN,
        }
    }
}

#[derive(Debug)]
struct SharedTaskSetOwner {
    shutdown: Option<oneshot::Sender<PeerShutdownDeadlines>>,
    task: JoinHandle<PeerTaskSetExit>,
}

impl SharedTaskSetOwner {
    fn spawn(listener: TcpListener, service: CoordinationService, record: RuntimeRecord) -> Self {
        let (shutdown, shutdown_request) = oneshot::channel();
        let task = tokio::spawn(accept_connections(
            listener,
            service,
            record,
            shutdown_request,
        ));
        Self {
            shutdown: Some(shutdown),
            task,
        }
    }

    fn request_shutdown(&mut self) {
        let deadlines = PeerShutdownDeadlines::from_now();
        if let Some(shutdown) = self.shutdown.take() {
            let _ = shutdown.send(deadlines);
        }
    }

    async fn shutdown(&mut self) -> Result<(), IncompletePeerShutdown> {
        self.request_shutdown();
        match (&mut self.task).await {
            Ok(PeerTaskSetExit::Complete) => Ok(()),
            Ok(PeerTaskSetExit::Incomplete(tasks)) => Err(IncompletePeerShutdown {
                pending_peers: Some(tasks.len()),
                tasks: Some(tasks),
            }),
            Err(_) => Err(IncompletePeerShutdown {
                pending_peers: None,
                tasks: None,
            }),
        }
    }
}

#[derive(Debug)]
struct IncompletePeerShutdown {
    pending_peers: Option<usize>,
    tasks: Option<JoinSet<Result<(), SharedRuntimeError>>>,
}

impl Drop for IncompletePeerShutdown {
    fn drop(&mut self) {
        if let Some(tasks) = self.tasks.as_mut() {
            tasks.abort_all();
        }
    }
}

#[derive(Debug)]
pub(super) enum PeerTaskSetExit {
    Complete,
    Incomplete(JoinSet<Result<(), SharedRuntimeError>>),
}
