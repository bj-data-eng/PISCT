use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::Arc,
};

#[cfg(test)]
use std::sync::{
    Mutex,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};

use tokio::{
    net::TcpListener,
    sync::oneshot,
    task::{JoinHandle, JoinSet},
    time::Instant,
};

use super::{
    SharedRuntimeError, accept_connections,
    authority::{LoopbackEndpoint, RuntimeIdentity, RuntimeLease, RuntimeRecord},
};
use crate::coordination::{
    mcp::CoordinationService,
    runtime::{CoordinationRuntime, CoordinationRuntimeConfig},
    store::RepositoryMutationAdmissionRegistry,
    verification::VerificationProcessOwners,
};

pub(super) const COOPERATIVE_PEER_SHUTDOWN: std::time::Duration = std::time::Duration::from_secs(4);
pub(super) const ABSOLUTE_PEER_SHUTDOWN: std::time::Duration = std::time::Duration::from_secs(5);

#[derive(Debug)]
pub(super) struct LeaderRuntime {
    resources: Option<LeaderResources>,
    retention: FailClosedRetentionDestination,
    #[cfg(test)]
    reaper_control: Option<LeaderReaperTestControl>,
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
        let record = RuntimeRecord::new(&identity, lease.generation, endpoint);
        record.publish(&lease.paths)?;

        let repository_mutations = Arc::clone(runtime.repository_mutation_registry());
        let verification_process_owners = runtime.service().verification_process_owners().clone();
        let service = runtime.service().clone();
        let accept_record = record.clone();
        let tasks = SharedTaskSetOwner::spawn(listener, service, accept_record);
        Ok(Self {
            resources: Some(LeaderResources {
                tasks,
                runtime,
                repository_mutations,
                verification_process_owners,
                lease,
            }),
            retention: FailClosedRetentionDestination::default(),
            #[cfg(test)]
            reaper_control: None,
        })
    }

    pub(super) async fn serve_stdio(self) -> Result<(), SharedRuntimeError> {
        let service = self
            .resources
            .as_ref()
            .expect("leader runtime exists until shutdown")
            .runtime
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
        let mut resources = self
            .resources
            .take()
            .expect("leader resources exist until shutdown");
        let (mut shutdown, deadlines) = resources.tasks.shutdown().await;
        if shutdown.is_ok()
            && !resources
                .verification_process_owners
                .wait_for_zero_until(deadlines.absolute)
                .await
        {
            shutdown = Err(IncompletePeerShutdown::unresolved_owner());
        }
        let admission_available = !resources.repository_mutations.has_fail_closed_admission();
        if shutdown.is_ok() && admission_available {
            resources.release_after_proven_shutdown();
            return stdio_result;
        }

        let pending_peers = shutdown
            .as_ref()
            .err()
            .and_then(|unresolved| unresolved.pending_peers);
        self.retention.retain(FailClosedRuntimeOwner {
            _unresolved: shutdown.err(),
            _resources: resources,
        });
        Err(SharedRuntimeError::IncompleteShutdown { pending_peers })
    }

    #[cfg(test)]
    pub(super) fn install_reaper_test_control(&mut self, control: LeaderReaperTestControl) {
        self.retention.sink = Some(control.sink());
        self.reaper_control = Some(control);
    }

    #[cfg(test)]
    pub(super) fn force_incomplete_peer_shutdown_for_test(&mut self) {
        self.resources
            .as_mut()
            .expect("leader resources")
            .tasks
            .force_incomplete = true;
    }

    #[cfg(test)]
    pub(super) fn shutdown_request_counter_for_test(&self) -> Arc<AtomicUsize> {
        Arc::clone(
            &self
                .resources
                .as_ref()
                .expect("leader resources")
                .tasks
                .shutdown_requests,
        )
    }

    #[cfg(test)]
    pub(super) fn peer_task_control_for_test(&self) -> PeerTaskTestControl {
        self.resources
            .as_ref()
            .expect("leader resources")
            .tasks
            .peer_control
            .clone()
    }

    #[cfg(test)]
    pub(super) fn verification_process_owner_for_test(
        &self,
    ) -> crate::coordination::verification::VerificationProcessOwner {
        self.resources
            .as_ref()
            .expect("leader resources")
            .verification_process_owners
            .acquire()
    }

    #[cfg(test)]
    pub(super) fn repository_mutation_registry_for_test(
        &self,
    ) -> &Arc<RepositoryMutationAdmissionRegistry> {
        &self
            .resources
            .as_ref()
            .expect("leader resources")
            .repository_mutations
    }

    #[cfg(test)]
    pub(super) fn registry_is_exact_runtime_family_for_test(&self) -> bool {
        let resources = self.resources.as_ref().expect("leader resources");
        resources
            .runtime
            .owns_exact_repository_mutation_registry(&resources.repository_mutations)
    }
}

#[derive(Debug)]
struct LeaderResources {
    tasks: SharedTaskSetOwner,
    runtime: CoordinationRuntime,
    repository_mutations: Arc<RepositoryMutationAdmissionRegistry>,
    verification_process_owners: VerificationProcessOwners,
    lease: RuntimeLease,
}

impl LeaderResources {
    fn release_after_proven_shutdown(self) {
        let Self {
            tasks,
            runtime,
            repository_mutations,
            verification_process_owners,
            lease,
        } = self;
        drop(tasks);
        drop(runtime);
        drop(repository_mutations);
        drop(verification_process_owners);
        drop(lease);
    }
}

#[derive(Debug)]
struct FailClosedRuntimeOwner {
    _unresolved: Option<IncompletePeerShutdown>,
    _resources: LeaderResources,
}

#[derive(Debug, Default)]
struct FailClosedRetentionDestination {
    #[cfg(test)]
    sink: Option<FailClosedRetentionSink>,
}

impl FailClosedRetentionDestination {
    fn retain(&self, owner: FailClosedRuntimeOwner) {
        #[cfg(test)]
        if let Some(sink) = &self.sink {
            sink.retain(owner);
            return;
        }
        let _ = Box::leak(Box::new(owner));
    }
}

#[derive(Debug)]
struct ShutdownReaperOwner {
    resources: Option<LeaderResources>,
    retention: FailClosedRetentionDestination,
    #[cfg(test)]
    control: Option<LeaderReaperTestProbe>,
}

impl ShutdownReaperOwner {
    async fn reap(mut self) {
        #[cfg(test)]
        if let Some(control) = &self.control {
            control.after_ownership_transfer().await;
        }

        let (mut shutdown, deadlines) = self
            .resources
            .as_mut()
            .expect("reaper owns leader resources")
            .tasks
            .await_shutdown()
            .await;
        if shutdown.is_ok()
            && !self
                .resources
                .as_ref()
                .expect("reaper owns leader resources")
                .verification_process_owners
                .wait_for_zero_until(deadlines.absolute)
                .await
        {
            shutdown = Err(IncompletePeerShutdown::unresolved_owner());
        }
        let admission_available = !self
            .resources
            .as_ref()
            .expect("reaper owns leader resources")
            .repository_mutations
            .has_fail_closed_admission();
        let resources = self
            .resources
            .take()
            .expect("reaper releases leader resources once");
        if shutdown.is_ok() && admission_available {
            resources.release_after_proven_shutdown();
        } else {
            self.retention.retain(FailClosedRuntimeOwner {
                _unresolved: shutdown.err(),
                _resources: resources,
            });
        }
    }
}

impl Drop for ShutdownReaperOwner {
    fn drop(&mut self) {
        if let Some(resources) = self.resources.take() {
            self.retention.retain(FailClosedRuntimeOwner {
                _unresolved: None,
                _resources: resources,
            });
        }
    }
}

impl Drop for LeaderRuntime {
    fn drop(&mut self) {
        let Some(mut resources) = self.resources.take() else {
            return;
        };
        let _ = resources.tasks.request_shutdown();
        #[cfg(test)]
        let control = self.reaper_control.take();
        let reaper = ShutdownReaperOwner {
            resources: Some(resources),
            retention: std::mem::take(&mut self.retention),
            #[cfg(test)]
            control: control.as_ref().map(LeaderReaperTestControl::reaper_probe),
        };
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            drop(reaper);
            return;
        };
        let task = runtime.spawn(reaper.reap());
        #[cfg(test)]
        if let Some(control) = control {
            control.capture_reaper_task(task);
            return;
        }
        drop(task);
    }
}

#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LeaderReaperTestMode {
    Continue,
    Pause,
    Panic,
}

#[cfg(test)]
#[derive(Debug, Clone)]
pub(super) struct FailClosedRetentionSink {
    inner: Arc<FailClosedRetentionSinkInner>,
}

#[cfg(test)]
#[derive(Debug)]
struct FailClosedRetentionSinkInner {
    owners: Mutex<Vec<FailClosedRuntimeOwner>>,
    retained: tokio::sync::Notify,
}

#[cfg(test)]
impl FailClosedRetentionSink {
    pub(super) fn new() -> Self {
        Self {
            inner: Arc::new(FailClosedRetentionSinkInner {
                owners: Mutex::new(Vec::new()),
                retained: tokio::sync::Notify::new(),
            }),
        }
    }

    fn retain(&self, owner: FailClosedRuntimeOwner) {
        lock_test(&self.inner.owners).push(owner);
        self.inner.retained.notify_waiters();
    }

    pub(super) fn retained_count(&self) -> usize {
        lock_test(&self.inner.owners).len()
    }

    pub(super) async fn wait_for_retained(&self) {
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            loop {
                let retained = self.inner.retained.notified();
                if self.retained_count() != 0 {
                    return;
                }
                retained.await;
            }
        })
        .await
        .expect("fail-closed retention deadline");
    }

    pub(super) fn release_all(&self) {
        lock_test(&self.inner.owners).clear();
    }
}

#[cfg(test)]
#[derive(Debug, Clone)]
pub(super) struct LeaderReaperTestControl {
    inner: Arc<LeaderReaperTestControlInner>,
    cleanup: Arc<LeaderReaperTestCleanup>,
}

#[cfg(test)]
#[derive(Debug)]
struct LeaderReaperTestControlInner {
    mode: LeaderReaperTestMode,
    sink: FailClosedRetentionSink,
    transferred: AtomicBool,
    transferred_event: tokio::sync::Notify,
}

#[cfg(test)]
#[derive(Debug)]
struct LeaderReaperTestCleanup {
    reaper_task: Mutex<Option<JoinHandle<()>>>,
}

#[cfg(test)]
#[derive(Debug)]
struct LeaderReaperTestProbe {
    inner: Arc<LeaderReaperTestControlInner>,
}

#[cfg(test)]
impl LeaderReaperTestControl {
    pub(super) fn new(mode: LeaderReaperTestMode, sink: FailClosedRetentionSink) -> Self {
        Self {
            inner: Arc::new(LeaderReaperTestControlInner {
                mode,
                sink,
                transferred: AtomicBool::new(false),
                transferred_event: tokio::sync::Notify::new(),
            }),
            cleanup: Arc::new(LeaderReaperTestCleanup {
                reaper_task: Mutex::new(None),
            }),
        }
    }

    fn sink(&self) -> FailClosedRetentionSink {
        self.inner.sink.clone()
    }

    fn reaper_probe(&self) -> LeaderReaperTestProbe {
        LeaderReaperTestProbe {
            inner: Arc::clone(&self.inner),
        }
    }

    fn capture_reaper_task(&self, task: JoinHandle<()>) {
        *lock_test(&self.cleanup.reaper_task) = Some(task);
    }

    pub(super) fn take_reaper_task(&self) -> Option<JoinHandle<()>> {
        lock_test(&self.cleanup.reaper_task).take()
    }

    pub(super) async fn wait_for_ownership_transfer(&self) {
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            loop {
                let transferred = self.inner.transferred_event.notified();
                if self.inner.transferred.load(Ordering::SeqCst) {
                    return;
                }
                transferred.await;
            }
        })
        .await
        .expect("reaper ownership-transfer deadline");
    }
}

#[cfg(test)]
impl LeaderReaperTestProbe {
    async fn after_ownership_transfer(&self) {
        self.inner.transferred.store(true, Ordering::SeqCst);
        self.inner.transferred_event.notify_waiters();
        match self.inner.mode {
            LeaderReaperTestMode::Continue => {}
            LeaderReaperTestMode::Pause => std::future::pending::<()>().await,
            LeaderReaperTestMode::Panic => panic!("injected reaper panic after transfer"),
        }
    }
}

#[cfg(test)]
impl Drop for LeaderReaperTestCleanup {
    fn drop(&mut self) {
        let Some(task) = lock_test(&self.reaper_task).take() else {
            return;
        };
        task.abort();
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            drop(runtime.spawn(async move {
                let _ = task.await;
            }));
        }
    }
}

#[cfg(test)]
fn lock_test<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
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
    shutdown_deadlines: Option<PeerShutdownDeadlines>,
    #[cfg(test)]
    shutdown_requests: Arc<AtomicUsize>,
    #[cfg(test)]
    force_incomplete: bool,
    #[cfg(test)]
    peer_control: PeerTaskTestControl,
}

impl SharedTaskSetOwner {
    fn spawn(listener: TcpListener, service: CoordinationService, record: RuntimeRecord) -> Self {
        let (shutdown, shutdown_request) = oneshot::channel();
        #[cfg(test)]
        let peer_control = PeerTaskTestControl::new();
        let task = tokio::spawn(accept_connections(
            listener,
            service,
            record,
            shutdown_request,
            #[cfg(test)]
            peer_control.clone(),
        ));
        Self {
            shutdown: Some(shutdown),
            task,
            shutdown_deadlines: None,
            #[cfg(test)]
            shutdown_requests: Arc::new(AtomicUsize::new(0)),
            #[cfg(test)]
            force_incomplete: false,
            #[cfg(test)]
            peer_control,
        }
    }

    fn request_shutdown(&mut self) -> PeerShutdownDeadlines {
        if let Some(deadlines) = self.shutdown_deadlines {
            return deadlines;
        }
        let deadlines = PeerShutdownDeadlines::from_now();
        self.shutdown_deadlines = Some(deadlines);
        if let Some(shutdown) = self.shutdown.take() {
            #[cfg(test)]
            self.shutdown_requests.fetch_add(1, Ordering::SeqCst);
            let _ = shutdown.send(deadlines);
        }
        deadlines
    }

    async fn shutdown(&mut self) -> (Result<(), IncompletePeerShutdown>, PeerShutdownDeadlines) {
        self.request_shutdown();
        self.await_shutdown().await
    }

    async fn await_shutdown(
        &mut self,
    ) -> (Result<(), IncompletePeerShutdown>, PeerShutdownDeadlines) {
        let deadlines = self.request_shutdown();
        let shutdown = match (&mut self.task).await {
            Ok(PeerTaskSetExit::Complete) => Ok(()),
            Ok(PeerTaskSetExit::Incomplete(tasks)) => Err(IncompletePeerShutdown {
                pending_peers: Some(tasks.len()),
                tasks: Some(tasks),
            }),
            Err(_) => Err(IncompletePeerShutdown {
                pending_peers: None,
                tasks: None,
            }),
        };
        #[cfg(test)]
        if self.force_incomplete {
            let mut tasks = JoinSet::new();
            tasks.spawn(std::future::pending::<Result<(), SharedRuntimeError>>());
            return (
                Err(IncompletePeerShutdown {
                    pending_peers: Some(1),
                    tasks: Some(tasks),
                }),
                deadlines,
            );
        }
        (shutdown, deadlines)
    }
}

#[cfg(test)]
#[derive(Debug, Clone)]
pub(super) struct PeerTaskTestControl {
    inner: Arc<PeerTaskTestControlInner>,
}

#[cfg(test)]
#[derive(Debug)]
struct PeerTaskTestControlInner {
    paused: AtomicBool,
    reached_flag: AtomicBool,
    reached: tokio::sync::Notify,
    release: tokio::sync::Notify,
}

#[cfg(test)]
impl PeerTaskTestControl {
    fn new() -> Self {
        Self {
            inner: Arc::new(PeerTaskTestControlInner {
                paused: AtomicBool::new(false),
                reached_flag: AtomicBool::new(false),
                reached: tokio::sync::Notify::new(),
                release: tokio::sync::Notify::new(),
            }),
        }
    }

    pub(super) fn pause(&self) {
        self.inner.paused.store(true, Ordering::SeqCst);
    }

    pub(super) async fn wait_until_reached(&self) {
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            loop {
                let reached = self.inner.reached.notified();
                if self.inner.reached_flag.load(Ordering::SeqCst) {
                    return;
                }
                reached.await;
            }
        })
        .await
        .expect("paused peer task reach deadline");
    }

    pub(super) async fn pause_after_authentication(&self) {
        if self.inner.paused.load(Ordering::SeqCst) {
            self.inner.reached_flag.store(true, Ordering::SeqCst);
            self.inner.reached.notify_waiters();
            self.inner.release.notified().await;
        }
    }
}

#[derive(Debug)]
struct IncompletePeerShutdown {
    pending_peers: Option<usize>,
    tasks: Option<JoinSet<Result<(), SharedRuntimeError>>>,
}

impl IncompletePeerShutdown {
    const fn unresolved_owner() -> Self {
        Self {
            pending_peers: None,
            tasks: None,
        }
    }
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
