use std::{
    error::Error,
    fmt,
    future::Future,
    io, mem,
    ops::{Deref, DerefMut},
    panic::{AssertUnwindSafe, catch_unwind},
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
};

use tokio::{
    io::{AsyncRead, AsyncWrite, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::{OwnedSemaphorePermit, Semaphore},
    task::{JoinError, JoinHandle, JoinSet},
    time::{Instant, sleep_until, timeout_at},
};
use tokio_util::{sync::CancellationToken, task::TaskTracker};

use crate::{
    ErrorKind, Host, HostFactory, LeaderContext, Phase, Role, RuntimeConfig, ServeError, ServeExit,
    Session, ShutdownReason,
    authority::{Authority, Discovery, DiscoveryState, LeaseAcquisition, RuntimeLease},
    protocol,
    session::Cancellation,
};

/// Cloneable, idempotent, one-way runtime shutdown capability.
#[derive(Clone)]
pub struct Shutdown {
    token: CancellationToken,
}

impl Shutdown {
    fn new(token: CancellationToken) -> Self {
        Self { token }
    }

    /// Requests shutdown. Repeated requests have no additional effect.
    pub fn request(&self) {
        self.token.cancel();
    }

    /// Returns whether shutdown has been requested.
    #[must_use]
    pub fn is_requested(&self) -> bool {
        self.token.is_cancelled()
    }
}

impl fmt::Debug for Shutdown {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Shutdown")
            .field("is_requested", &self.is_requested())
            .finish_non_exhaustive()
    }
}

/// One configured local runtime and its not-yet-consumed host factory.
pub struct Runtime<Factory> {
    config: RuntimeConfig,
    factory: Factory,
    shutdown: Shutdown,
}

impl<Factory> Runtime<Factory> {
    /// Creates a runtime without performing election or invoking the factory.
    #[must_use]
    pub fn new(config: RuntimeConfig, factory: Factory) -> Self {
        Self {
            config,
            factory,
            shutdown: Shutdown::new(CancellationToken::new()),
        }
    }

    /// Returns a cloneable handle that can request owned shutdown.
    #[must_use]
    pub fn shutdown(&self) -> Shutdown {
        self.shutdown.clone()
    }
}

impl<Factory> fmt::Debug for Runtime<Factory> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Runtime")
            .field("config", &self.config)
            .field("factory", &std::any::type_name::<Factory>())
            .field("shutdown", &self.shutdown)
            .finish()
    }
}

impl<Factory> Runtime<Factory>
where
    Factory: HostFactory,
{
    /// Elects a role and serves process standard input/output on the caller's
    /// current Tokio runtime.
    pub async fn serve_stdio(self) -> Result<ServeExit, ServeError> {
        self.serve_io(tokio::io::stdin(), tokio::io::stdout()).await
    }

    /// Elects a role and serves one generic, opaque, full-duplex byte stream.
    pub async fn serve_io<Reader, Writer>(
        self,
        reader: Reader,
        writer: Writer,
    ) -> Result<ServeExit, ServeError>
    where
        Reader: AsyncRead + Send + 'static,
        Writer: AsyncWrite + Send + 'static,
    {
        let runtime = tokio::runtime::Handle::try_current().map_err(|error| {
            ServeError::with_source(
                ErrorKind::Unavailable,
                Phase::Election,
                "serving requires a caller-owned Tokio runtime",
                error,
            )
        })?;
        let Self {
            config,
            factory,
            shutdown,
        } = self;
        let task_shutdown = shutdown.clone();
        let handle = tokio::spawn(async move {
            run_supervisor(config, factory, reader, writer, task_shutdown).await
        });
        SupervisorWait::new(handle, shutdown, runtime).wait().await
    }
}

type SupervisorResult = Result<ServeExit, ServeError>;

struct SupervisorWait {
    handle: Option<JoinHandle<SupervisorResult>>,
    shutdown: Shutdown,
    runtime: tokio::runtime::Handle,
}

impl SupervisorWait {
    fn new(
        handle: JoinHandle<SupervisorResult>,
        shutdown: Shutdown,
        runtime: tokio::runtime::Handle,
    ) -> Self {
        Self {
            handle: Some(handle),
            shutdown,
            runtime,
        }
    }

    async fn wait(mut self) -> Result<ServeExit, ServeError> {
        let joined = self
            .handle
            .as_mut()
            .expect("supervisor handle is present while waiting")
            .await;
        drop(self.handle.take());
        match joined {
            Ok(result) => result,
            Err(error) => Err(join_error(error, Phase::Supervisor)),
        }
    }
}

impl Drop for SupervisorWait {
    fn drop(&mut self) {
        if let Some(handle) = self.handle.take() {
            self.shutdown.request();
            retain_supervisor(handle, &self.runtime);
        }
    }
}

fn retain_supervisor(handle: JoinHandle<SupervisorResult>, runtime: &tokio::runtime::Handle) {
    let reaper = runtime.spawn(async move {
        let _ = handle.await;
    });
    // Tokio retains spawned tasks independently of their join handles. The
    // reaper owns the supervisor until its fail-closed shutdown completes.
    drop(reaper);
}

async fn run_supervisor<Factory, Reader, Writer>(
    config: RuntimeConfig,
    factory: Factory,
    reader: Reader,
    writer: Writer,
    shutdown: Shutdown,
) -> Result<ServeExit, ServeError>
where
    Factory: HostFactory,
    Reader: AsyncRead + Send + 'static,
    Writer: AsyncWrite + Send + 'static,
{
    let authority = Authority::new(config.authority());
    let authority_tasks = TaskTracker::new();
    match elect(&authority, &authority_tasks, config.limits(), &shutdown).await? {
        Election::Shutdown => {
            finish_tracker(&authority_tasks).await;
            Ok(ServeExit::shutdown_requested(None))
        }
        Election::Follower(stream) => {
            finish_tracker(&authority_tasks).await;
            serve_follower(stream, reader, writer, shutdown).await
        }
        Election::Leader(lease) => {
            serve_leader(
                config,
                factory,
                lease,
                authority_tasks,
                reader,
                writer,
                shutdown,
            )
            .await
        }
    }
}

async fn finish_tracker(tracker: &TaskTracker) {
    tracker.close();
    tracker.wait().await;
}

enum Election {
    Shutdown,
    Follower(TcpStream),
    Leader(RuntimeLease),
}

async fn elect(
    authority: &Authority,
    authority_tasks: &TaskTracker,
    limits: &crate::RuntimeLimits,
    shutdown: &Shutdown,
) -> Result<Election, ServeError> {
    let deadline = deadline_from(Instant::now(), limits.election_timeout(), Phase::Election)?;
    loop {
        if shutdown.is_requested() {
            return Ok(Election::Shutdown);
        }
        if Instant::now() >= deadline {
            return Err(ServeError::message(
                ErrorKind::Unavailable,
                Phase::Election,
                "runtime election did not converge before its absolute deadline",
            ));
        }

        let inspected = authority.clone();
        let discovery = authority_tasks
            .spawn_blocking(move || inspected.read_discovery())
            .await
            .map_err(|error| join_error(error, Phase::Discovery))?
            .map_err(|error| error.into_serve(Phase::Discovery))?;
        if let DiscoveryState::Published(discovery) = discovery {
            let connection = tokio::select! {
                () = shutdown.token.cancelled() => return Ok(Election::Shutdown),
                connection = connect_follower(discovery, limits, deadline) => connection,
            }?;
            if let Some(stream) = connection {
                return Ok(Election::Follower(stream));
            }
        }

        let acquiring = authority.clone();
        match authority_tasks
            .spawn_blocking(move || acquiring.acquire())
            .await
            .map_err(|error| join_error(error, Phase::Election))?
            .map_err(|error| error.into_serve(Phase::Election))?
        {
            LeaseAcquisition::Acquired(lease) => return Ok(Election::Leader(lease)),
            LeaseAcquisition::Held => {}
        }

        let retry =
            deadline_from(Instant::now(), limits.retry_interval(), Phase::Election)?.min(deadline);
        tokio::select! {
            () = shutdown.token.cancelled() => return Ok(Election::Shutdown),
            () = sleep_until(retry) => {}
        }
    }
}

async fn connect_follower(
    discovery: Discovery,
    limits: &crate::RuntimeLimits,
    election_deadline: Instant,
) -> Result<Option<TcpStream>, ServeError> {
    let connect_deadline = deadline_from(Instant::now(), limits.connect_timeout(), Phase::Connect)?
        .min(election_deadline);
    let stream = timeout_at(connect_deadline, TcpStream::connect(discovery.endpoint()))
        .await
        .ok()
        .and_then(Result::ok);
    let Some(mut stream) = stream else {
        return Ok(None);
    };
    let authentication_deadline = deadline_from(
        Instant::now(),
        limits.authentication_timeout(),
        Phase::Authentication,
    )?
    .min(election_deadline);
    let generation = *discovery.generation();
    let result = timeout_at(authentication_deadline, async {
        stream
            .write_all(&protocol::encode_request(&generation))
            .await?;
        let mut acknowledgement = [0_u8; protocol::FRAME_LEN];
        tokio::io::AsyncReadExt::read_exact(&mut stream, &mut acknowledgement).await?;
        protocol::verify_acknowledgement(&acknowledgement, &generation).map_err(io::Error::other)
    })
    .await;
    match result {
        Ok(Ok(())) => Ok(Some(stream)),
        Ok(Err(_)) | Err(_) => Ok(None),
    }
}

fn deadline_from(
    start: Instant,
    duration: std::time::Duration,
    phase: Phase,
) -> Result<Instant, ServeError> {
    start.checked_add(duration).ok_or_else(|| {
        ServeError::message(
            ErrorKind::InvalidConfiguration,
            phase,
            "runtime deadline exceeds the platform monotonic clock range",
        )
    })
}

async fn serve_follower<Reader, Writer>(
    stream: TcpStream,
    reader: Reader,
    writer: Writer,
    shutdown: Shutdown,
) -> Result<ServeExit, ServeError>
where
    Reader: AsyncRead + Send + 'static,
    Writer: AsyncWrite + Send + 'static,
{
    tokio::select! {
        biased;
        () = shutdown.token.cancelled() => {
            Ok(ServeExit::shutdown_requested(Some(Role::Follower)))
        }
        result = proxy_follower(stream, reader, writer) => {
            result?;
            Ok(ServeExit::session_completed(Role::Follower))
        }
    }
}

async fn proxy_follower<Reader, Writer>(
    stream: TcpStream,
    reader: Reader,
    writer: Writer,
) -> Result<(), ServeError>
where
    Reader: AsyncRead + Send + 'static,
    Writer: AsyncWrite + Send + 'static,
{
    let (leader_read, leader_write) = stream.into_split();
    route_follower(leader_read, leader_write, reader, writer).await
}

async fn route_follower<LeaderReader, LeaderWriter, Reader, Writer>(
    leader_reader: LeaderReader,
    leader_writer: LeaderWriter,
    reader: Reader,
    writer: Writer,
) -> Result<(), ServeError>
where
    LeaderReader: AsyncRead + Send,
    LeaderWriter: AsyncWrite + Send,
    Reader: AsyncRead + Send,
    Writer: AsyncWrite + Send,
{
    let mut reader = Box::pin(reader);
    let mut writer = Box::pin(writer);
    let mut leader_reader = Box::pin(leader_reader);
    let mut leader_writer = Box::pin(leader_writer);
    let mut upstream = Box::pin(tokio::io::copy(&mut reader, &mut leader_writer));
    let mut downstream = Box::pin(async {
        tokio::io::copy(&mut leader_reader, &mut writer).await?;
        writer.flush().await?;
        Ok::<(), io::Error>(())
    });

    enum FirstCompletion {
        Input(io::Result<u64>),
        Output(io::Result<()>),
    }

    let first = tokio::select! {
        biased;
        result = &mut upstream => FirstCompletion::Input(result),
        result = &mut downstream => FirstCompletion::Output(result),
    };

    let result = match first {
        FirstCompletion::Input(Ok(_copied)) => {
            // `copy` returns success only after observing caller-input EOF.
            // Release its borrow before half-closing the leader connection.
            drop(upstream);
            match normalize_broken_pipe(leader_writer.shutdown().await) {
                Ok(()) => normalize_broken_pipe(downstream.await),
                Err(error) => Err(error),
            }
        }
        FirstCompletion::Input(Err(error)) => Err(error),
        FirstCompletion::Output(Ok(())) => Err(io::Error::new(
            io::ErrorKind::ConnectionAborted,
            "runtime leader closed before follower input completed",
        )),
        FirstCompletion::Output(Err(error)) => Err(error),
    };

    result.map_err(|error| {
        ServeError::with_source(
            ErrorKind::Transport,
            Phase::Session,
            "follower byte-stream routing failed",
            error,
        )
    })
}

fn normalize_broken_pipe(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        result => result,
    }
}

trait Retainable {
    fn prepare_for_retention(&mut self);
}

struct RetainOnDrop<T: Retainable> {
    value: Option<T>,
    armed: bool,
}

impl<T: Retainable> RetainOnDrop<T> {
    const fn new(value: T) -> Self {
        Self {
            value: Some(value),
            armed: true,
        }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl<T: Retainable> Deref for RetainOnDrop<T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        self.value.as_ref().expect("retained owner is present")
    }
}

impl<T: Retainable> DerefMut for RetainOnDrop<T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.value.as_mut().expect("retained owner is present")
    }
}

impl<T: Retainable> Drop for RetainOnDrop<T> {
    fn drop(&mut self) {
        if self.armed
            && let Some(mut value) = self.value.take()
        {
            value.prepare_for_retention();
            mem::forget(value);
        }
    }
}

type OpenResult<H, E> = Result<Result<H, E>, PanicFailure>;

struct PendingLeader<H, E> {
    lease: Option<RuntimeLease>,
    listener: Option<TcpListener>,
    cancellation: CancellationToken,
    open_task: Option<JoinHandle<OpenResult<H, E>>>,
}

struct PreparedLeader<H> {
    lease: Option<RuntimeLease>,
    listener: Option<TcpListener>,
    host: Option<H>,
    cancellation: CancellationToken,
}

struct LeaderOwner<H: Host> {
    lease: Option<RuntimeLease>,
    listener: Option<TcpListener>,
    host: Option<Arc<H>>,
    final_host: Option<H>,
    tasks: JoinSet<SessionTask<H::Error>>,
    tracker: TaskTracker,
    authority_tasks: TaskTracker,
    cancellation: CancellationToken,
    admission: Arc<Semaphore>,
}

#[derive(Debug)]
struct PanicFailure(&'static str);

impl fmt::Display for PanicFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.0)
    }
}

impl Error for PanicFailure {}

struct CatchUnwindFuture<F> {
    future: Pin<Box<F>>,
    panic_message: &'static str,
}

impl<F> CatchUnwindFuture<F> {
    fn new(future: F, panic_message: &'static str) -> Self {
        Self {
            future: Box::pin(future),
            panic_message,
        }
    }
}

impl<F: Future> Future for CatchUnwindFuture<F> {
    type Output = Result<F::Output, PanicFailure>;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        match catch_unwind(AssertUnwindSafe(|| this.future.as_mut().poll(context))) {
            Ok(Poll::Ready(output)) => Poll::Ready(Ok(output)),
            Ok(Poll::Pending) => Poll::Pending,
            Err(_) => Poll::Ready(Err(PanicFailure(this.panic_message))),
        }
    }
}

impl<H, E> Retainable for PendingLeader<H, E> {
    fn prepare_for_retention(&mut self) {
        self.cancellation.cancel();
        drop(self.listener.take());
    }
}

impl<H> Retainable for PreparedLeader<H> {
    fn prepare_for_retention(&mut self) {
        self.cancellation.cancel();
        drop(self.listener.take());
    }
}

impl<H: Host> Retainable for LeaderOwner<H> {
    fn prepare_for_retention(&mut self) {
        drop(self.listener.take());
        self.cancellation.cancel();
        self.tracker.close();
    }
}

enum SessionTask<E> {
    Direct(Result<(), E>),
    Peer(Result<(), E>),
    Rejected,
}

async fn serve_leader<Factory, Reader, Writer>(
    config: RuntimeConfig,
    factory: Factory,
    lease: RuntimeLease,
    authority_tasks: TaskTracker,
    reader: Reader,
    writer: Writer,
    shutdown: Shutdown,
) -> Result<ServeExit, ServeError>
where
    Factory: HostFactory,
    Reader: AsyncRead + Send + 'static,
    Writer: AsyncWrite + Send + 'static,
{
    let listener = match TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await {
        Ok(listener) => listener,
        Err(error) => {
            let primary = ServeError::with_source(
                ErrorKind::Transport,
                Phase::Publication,
                "leader loopback listener binding failed",
                error,
            );
            return Err(release_after_failure(
                lease,
                &authority_tasks,
                primary,
                "leader authority cleanup failed after listener binding failure",
            )
            .await);
        }
    };
    let leader_cancellation = CancellationToken::new();
    let context = LeaderContext::new(
        config.authority().clone(),
        Cancellation::new(leader_cancellation.clone()),
    );
    let mut pending = RetainOnDrop::new(PendingLeader {
        lease: Some(lease),
        listener: Some(listener),
        cancellation: leader_cancellation,
        open_task: None,
    });
    let open_future =
        catch_unwind(AssertUnwindSafe(move || factory.open(context))).map_err(|_| {
            ServeError::with_source(
                ErrorKind::Panic,
                Phase::HostOpen,
                "leader host factory panicked before returning its future",
                PanicFailure("leader host factory panicked before returning its future"),
            )
        })?;
    pending.open_task = Some(tokio::spawn(CatchUnwindFuture::new(
        open_future,
        "leader host factory future panicked",
    )));
    let (shutdown_during_open, opened) = tokio::select! {
        biased;
        () = shutdown.token.cancelled() => {
            pending.cancellation.cancel();
            let deadline = deadline_from(
                Instant::now(),
                config.limits().absolute_shutdown_timeout(),
                Phase::HostOpen,
            )?;
            let opened = timeout_at(
                deadline,
                pending.open_task.as_mut().expect("pending factory task"),
            )
            .await
            .map_err(|error| {
                ServeError::with_source(
                    ErrorKind::Timeout,
                    Phase::HostOpen,
                    "leader host factory did not stop before the absolute shutdown deadline",
                    error,
                )
            })?;
            (true, opened)
        }
        opened = pending.open_task.as_mut().expect("pending factory task") => (false, opened),
    };
    drop(pending.open_task.take());
    let host = match opened {
        Ok(Ok(Ok(host))) => host,
        Ok(Ok(Err(error))) => {
            let listener = pending.listener.take();
            let lease = pending.lease.take().expect("pending leader owns its lease");
            pending.disarm();
            drop(listener);
            if shutdown_during_open {
                release_lease(lease, &authority_tasks).await?;
                return Ok(ServeExit::shutdown_requested(Some(Role::Leader)));
            }
            let primary = ServeError::with_source(
                ErrorKind::Host,
                Phase::HostOpen,
                "leader host factory failed",
                error,
            );
            return Err(release_after_failure(
                lease,
                &authority_tasks,
                primary,
                "leader authority cleanup failed after host factory failure",
            )
            .await);
        }
        Ok(Err(error)) => {
            return Err(ServeError::with_source(
                ErrorKind::Panic,
                Phase::HostOpen,
                "leader host factory future panicked",
                error,
            ));
        }
        Err(error) => return Err(join_error(error, Phase::HostOpen)),
    };
    let mut prepared = RetainOnDrop::new(PreparedLeader {
        lease: pending.lease.take(),
        listener: pending.listener.take(),
        host: Some(host),
        cancellation: pending.cancellation.clone(),
    });
    pending.disarm();
    if shutdown_during_open {
        let mut primary = None;
        rollback_prepared(
            &mut prepared,
            &authority_tasks,
            config.limits(),
            ShutdownReason::Requested,
            &mut primary,
        )
        .await?;
        prepared.disarm();
        return Ok(ServeExit::shutdown_requested(Some(Role::Leader)));
    }
    let endpoint = match prepared
        .listener
        .as_ref()
        .expect("prepared leader owns its listener")
        .local_addr()
    {
        Ok(endpoint) => endpoint,
        Err(error) => {
            let mut primary = Some(ServeError::with_source(
                ErrorKind::Transport,
                Phase::Publication,
                "leader listener address inspection failed",
                error,
            ));
            rollback_prepared(
                &mut prepared,
                &authority_tasks,
                config.limits(),
                ShutdownReason::Failure,
                &mut primary,
            )
            .await?;
            prepared.disarm();
            return Err(primary.expect("listener failure remains available after rollback"));
        }
    };
    let lease = prepared
        .lease
        .take()
        .expect("prepared leader owns its lease");
    let (lease, publication) = authority_tasks
        .spawn_blocking(move || {
            let publication = lease.publish(endpoint);
            (lease, publication)
        })
        .await
        .map_err(|error| join_error(error, Phase::Publication))?;
    prepared.lease = Some(lease);
    let publication = publication.map_err(|error| error.into_serve(Phase::Publication));
    if let Err(error) = publication {
        let mut primary = Some(error);
        rollback_prepared(
            &mut prepared,
            &authority_tasks,
            config.limits(),
            ShutdownReason::Failure,
            &mut primary,
        )
        .await?;
        prepared.disarm();
        return Err(primary.expect("publication failure remains available after rollback"));
    }

    let host = prepared.host.take().expect("prepared leader owns its host");
    let owner = LeaderOwner {
        lease: prepared.lease.take(),
        listener: prepared.listener.take(),
        host: Some(Arc::new(host)),
        final_host: None,
        tasks: JoinSet::new(),
        tracker: TaskTracker::new(),
        authority_tasks,
        cancellation: prepared.cancellation.clone(),
        admission: Arc::new(Semaphore::new(config.limits().max_followers())),
    };
    let mut owner = RetainOnDrop::new(owner);
    prepared.disarm();
    spawn_direct(&mut owner, reader, writer);
    run_leader(owner, config, shutdown).await
}

async fn rollback_prepared<H: Host>(
    prepared: &mut RetainOnDrop<PreparedLeader<H>>,
    authority_tasks: &TaskTracker,
    limits: &crate::RuntimeLimits,
    reason: ShutdownReason,
    primary: &mut Option<ServeError>,
) -> Result<(), ServeError> {
    prepared.cancellation.cancel();
    drop(prepared.listener.take());
    let deadline = deadline_from(
        Instant::now(),
        limits.absolute_shutdown_timeout(),
        Phase::Shutdown,
    )?;
    let host = prepared.host.take().expect("prepared leader owns its host");
    let tracker = TaskTracker::new();
    let mut task = tracker.spawn(shutdown_host(host, reason));
    match timeout_at(deadline, &mut task).await {
        Ok(Ok((host, Ok(Ok(()))))) => prepared.host = Some(host),
        Ok(Ok((host, Ok(Err(error))))) => {
            prepared.host = Some(host);
            return Err(ServeError::with_secondary_source(
                primary.take(),
                ErrorKind::Host,
                Phase::Shutdown,
                "leader host rollback failed after publication failure",
                error,
            ));
        }
        Ok(Ok((host, Err(error)))) => {
            prepared.host = Some(host);
            return Err(ServeError::with_secondary_source(
                primary.take(),
                ErrorKind::Panic,
                Phase::Shutdown,
                "leader host rollback panicked after publication failure",
                error,
            ));
        }
        Ok(Err(error)) => {
            return Err(ServeError::with_secondary_source(
                primary.take(),
                ErrorKind::Panic,
                Phase::Shutdown,
                "owned host rollback task did not complete normally",
                error,
            ));
        }
        Err(error) => {
            mem::forget(task);
            mem::forget(tracker);
            return Err(ServeError::with_secondary_source(
                primary.take(),
                ErrorKind::Timeout,
                Phase::Shutdown,
                "leader host rollback exceeded its absolute deadline",
                error,
            ));
        }
    }
    finish_tracker(&tracker).await;
    drop(prepared.host.take());
    let lease = prepared
        .lease
        .take()
        .expect("prepared leader owns its lease");
    match release_lease(lease, authority_tasks).await {
        Ok(()) => Ok(()),
        Err(cleanup) => {
            let kind = cleanup.kind();
            Err(ServeError::with_secondary_source(
                primary.take(),
                kind,
                Phase::Cleanup,
                "leader authority cleanup failed after prepared-host rollback",
                cleanup,
            ))
        }
    }
}

async fn shutdown_host<H: Host>(
    mut host: H,
    reason: ShutdownReason,
) -> (H, Result<Result<(), H::Error>, PanicFailure>) {
    let future: Pin<Box<dyn Future<Output = Result<(), H::Error>> + Send + 'static>> =
        match catch_unwind(AssertUnwindSafe(|| {
            Box::pin(host.shutdown(reason))
                as Pin<Box<dyn Future<Output = Result<(), H::Error>> + Send + 'static>>
        })) {
            Ok(future) => future,
            Err(_) => {
                return (
                    host,
                    Err(PanicFailure(
                        "host shutdown panicked before returning its future",
                    )),
                );
            }
        };
    let result = CatchUnwindFuture::new(future, "host shutdown future panicked").await;
    (host, result)
}

async fn release_lease(
    lease: RuntimeLease,
    authority_tasks: &TaskTracker,
) -> Result<(), ServeError> {
    authority_tasks
        .spawn_blocking(move || lease.release())
        .await
        .map_err(|error| join_error(error, Phase::Cleanup))?
        .map_err(|error| error.into_serve(Phase::Cleanup))
}

async fn release_after_failure(
    lease: RuntimeLease,
    authority_tasks: &TaskTracker,
    primary: ServeError,
    message: &'static str,
) -> ServeError {
    match release_lease(lease, authority_tasks).await {
        Ok(()) => primary,
        Err(cleanup) => {
            let kind = cleanup.kind();
            ServeError::with_secondary_source(Some(primary), kind, Phase::Cleanup, message, cleanup)
        }
    }
}

fn spawn_direct<H, Reader, Writer>(owner: &mut LeaderOwner<H>, reader: Reader, writer: Writer)
where
    H: Host,
    Reader: AsyncRead + Send + 'static,
    Writer: AsyncWrite + Send + 'static,
{
    let host = Arc::clone(owner.host.as_ref().expect("leader host is available"));
    let cancellation = Cancellation::new(owner.cancellation.clone());
    let future = owner.tracker.track_future(async move {
        SessionTask::Direct(
            host.serve_session(Session::new(reader, writer, cancellation))
                .await,
        )
    });
    owner.tasks.spawn(future);
}

async fn run_leader<H: Host>(
    mut owner: RetainOnDrop<LeaderOwner<H>>,
    config: RuntimeConfig,
    shutdown: Shutdown,
) -> Result<ServeExit, ServeError> {
    let (reason, mut primary, mut unproven) = loop {
        enum Event<E> {
            Shutdown,
            Accepted(io::Result<(TcpStream, std::net::SocketAddr)>),
            Joined(Option<Result<SessionTask<E>, JoinError>>),
        }
        let event = {
            let state: &mut LeaderOwner<H> = &mut owner;
            let listener = state
                .listener
                .as_ref()
                .expect("leader admission listener is available");
            tokio::select! {
                biased;
                () = shutdown.token.cancelled() => Event::Shutdown,
                joined = state.tasks.join_next(), if !state.tasks.is_empty() => Event::Joined(joined),
                accepted = listener.accept() => Event::Accepted(accepted),
            }
        };
        match event {
            Event::Shutdown => {
                break (ShutdownReason::Requested, None, false);
            }
            Event::Accepted(accepted) => match accepted {
                Ok((stream, peer))
                    if peer.ip() == std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST) =>
                {
                    if let Ok(permit) = Arc::clone(&owner.admission).try_acquire_owned() {
                        spawn_peer(
                            &mut owner,
                            stream,
                            permit,
                            config.limits().authentication_timeout(),
                        );
                    }
                }
                Ok((stream, _)) => drop(stream),
                Err(error) => {
                    break (
                        ShutdownReason::Failure,
                        Some(ServeError::with_source(
                            ErrorKind::Transport,
                            Phase::Session,
                            "leader admission failed",
                            error,
                        )),
                        false,
                    );
                }
            },
            Event::Joined(joined) => match joined.expect("nonempty leader task set has a result") {
                Ok(SessionTask::Peer(Ok(())) | SessionTask::Rejected) => {}
                Ok(SessionTask::Peer(Err(error))) => {
                    if let Err(error) =
                        observe_peer_failure(owner.host.as_ref().expect("leader host"), error)
                    {
                        break (ShutdownReason::Failure, Some(error), true);
                    }
                }
                Ok(SessionTask::Direct(Ok(()))) => {
                    let reason = if shutdown.is_requested() {
                        ShutdownReason::Requested
                    } else {
                        ShutdownReason::DirectSessionCompleted
                    };
                    break (reason, None, false);
                }
                Ok(SessionTask::Direct(Err(error))) => {
                    break (
                        ShutdownReason::Failure,
                        Some(ServeError::with_source(
                            ErrorKind::Host,
                            Phase::Session,
                            "leader direct session failed",
                            error,
                        )),
                        false,
                    );
                }
                Err(error) => {
                    break (
                        ShutdownReason::Failure,
                        Some(join_error(error, Phase::Session)),
                        true,
                    );
                }
            },
        }
    };

    drop(owner.listener.take());
    owner.cancellation.cancel();
    owner.tracker.close();
    let started = Instant::now();
    let cooperative = deadline_from(
        started,
        config.limits().cooperative_shutdown_timeout(),
        Phase::Shutdown,
    )?;
    let absolute = deadline_from(
        started,
        config.limits().absolute_shutdown_timeout(),
        Phase::Shutdown,
    )?;

    while !owner.tasks.is_empty() && Instant::now() < cooperative {
        match timeout_at(cooperative, owner.tasks.join_next()).await {
            Ok(Some(joined)) => process_drained(joined, &owner.host, &mut primary, &mut unproven),
            Ok(None) => break,
            Err(_) => break,
        }
    }
    if !owner.tasks.is_empty() {
        owner.tasks.abort_all();
    }
    while !owner.tasks.is_empty() {
        match timeout_at(absolute, owner.tasks.join_next()).await {
            Ok(Some(joined)) => process_drained(joined, &owner.host, &mut primary, &mut unproven),
            Ok(None) => break,
            Err(error) => {
                return Err(ServeError::with_source(
                    ErrorKind::Timeout,
                    Phase::Shutdown,
                    "leader session reaping exceeded its absolute deadline",
                    error,
                ));
            }
        }
    }
    timeout_at(absolute, owner.tracker.wait())
        .await
        .map_err(|error| {
            ServeError::with_source(
                ErrorKind::Timeout,
                Phase::Shutdown,
                "leader task tracking did not become quiescent",
                error,
            )
        })?;

    let host = owner.host.take().expect("leader host is available");
    match Arc::try_unwrap(host) {
        Ok(host) => owner.final_host = Some(host),
        Err(host) => {
            owner.host = Some(host);
            return Err(ServeError::message(
                ErrorKind::Shutdown,
                Phase::Shutdown,
                "leader host ownership remained shared after all tasks joined",
            ));
        }
    }
    let host = owner
        .final_host
        .take()
        .expect("exclusive leader host is available");
    let mut shutdown_task = owner.tracker.spawn(shutdown_host(host, reason));
    let shutdown_result = timeout_at(absolute, &mut shutdown_task).await;
    match shutdown_result {
        Ok(Ok((host, Ok(Ok(()))))) => owner.final_host = Some(host),
        Ok(Ok((host, Ok(Err(error))))) => {
            owner.final_host = Some(host);
            return Err(ServeError::with_secondary_source(
                primary.take(),
                ErrorKind::Host,
                Phase::Shutdown,
                "leader host shutdown failed after an earlier runtime outcome",
                error,
            ));
        }
        Ok(Ok((host, Err(error)))) => {
            owner.final_host = Some(host);
            return Err(ServeError::with_secondary_source(
                primary.take(),
                ErrorKind::Panic,
                Phase::Shutdown,
                "leader host shutdown panicked after an earlier runtime outcome",
                error,
            ));
        }
        Ok(Err(error)) => {
            return Err(ServeError::with_secondary_source(
                primary.take(),
                ErrorKind::Panic,
                Phase::Shutdown,
                "owned host shutdown task did not complete normally",
                error,
            ));
        }
        Err(error) => {
            mem::forget(shutdown_task);
            return Err(ServeError::with_secondary_source(
                primary.take(),
                ErrorKind::Timeout,
                Phase::Shutdown,
                "leader host shutdown exceeded its absolute deadline",
                error,
            ));
        }
    }
    owner.tracker.wait().await;
    if unproven {
        return Err(primary.unwrap_or_else(|| {
            ServeError::message(
                ErrorKind::Panic,
                Phase::Shutdown,
                "a leader task ended without proven cleanup",
            )
        }));
    }

    drop(owner.final_host.take());
    let lease = owner.lease.take().expect("leader owner retains its lease");
    if let Err(cleanup) = release_lease(lease, &owner.authority_tasks).await {
        let kind = cleanup.kind();
        return Err(ServeError::with_secondary_source(
            primary.take(),
            kind,
            Phase::Cleanup,
            "leader authority cleanup failed after an earlier runtime outcome",
            cleanup,
        ));
    }
    finish_tracker(&owner.authority_tasks).await;
    owner.disarm();
    if let Some(error) = primary {
        return Err(error);
    }
    Ok(match reason {
        ShutdownReason::Requested => ServeExit::shutdown_requested(Some(Role::Leader)),
        ShutdownReason::DirectSessionCompleted => ServeExit::session_completed(Role::Leader),
        ShutdownReason::Failure => {
            return Err(ServeError::message(
                ErrorKind::Shutdown,
                Phase::Shutdown,
                "leader stopped after an unspecified failure",
            ));
        }
    })
}

fn spawn_peer<H: Host>(
    owner: &mut LeaderOwner<H>,
    stream: TcpStream,
    permit: OwnedSemaphorePermit,
    authentication_timeout: std::time::Duration,
) {
    let host = Arc::clone(owner.host.as_ref().expect("leader host is available"));
    let cancellation = Cancellation::new(owner.cancellation.clone());
    let generation = *owner
        .lease
        .as_ref()
        .expect("leader lease is available")
        .generation();
    let future = owner.tracker.track_future(async move {
        let _permit = permit;
        let stream = match authenticate_peer(stream, generation, authentication_timeout).await {
            Ok(stream) => stream,
            Err(()) => return SessionTask::Rejected,
        };
        let (reader, writer) = stream.into_split();
        SessionTask::Peer(
            host.serve_session(Session::new(reader, writer, cancellation))
                .await,
        )
    });
    owner.tasks.spawn(future);
}

async fn authenticate_peer(
    mut stream: TcpStream,
    generation: [u8; 32],
    authentication_timeout: std::time::Duration,
) -> Result<TcpStream, ()> {
    let Some(deadline) = Instant::now().checked_add(authentication_timeout) else {
        return Err(());
    };
    let result = timeout_at(deadline, async {
        let mut request = [0_u8; protocol::FRAME_LEN];
        tokio::io::AsyncReadExt::read_exact(&mut stream, &mut request).await?;
        protocol::verify_request(&request, &generation).map_err(io::Error::other)?;
        stream
            .write_all(&protocol::encode_acknowledgement(&generation))
            .await
    })
    .await;
    match result {
        Ok(Ok(())) => Ok(stream),
        Ok(Err(_)) | Err(_) => Err(()),
    }
}

fn process_drained<H: Host>(
    joined: Result<SessionTask<H::Error>, JoinError>,
    host: &Option<Arc<H>>,
    primary: &mut Option<ServeError>,
    unproven: &mut bool,
) {
    match joined {
        Ok(SessionTask::Peer(Ok(())) | SessionTask::Rejected | SessionTask::Direct(Ok(()))) => {}
        Ok(SessionTask::Peer(Err(error))) => {
            if let Err(error) = observe_peer_failure(
                host.as_ref()
                    .expect("leader host remains available while draining"),
                error,
            ) {
                *unproven = true;
                if primary.is_none() {
                    *primary = Some(error);
                }
            }
        }
        Ok(SessionTask::Direct(Err(error))) => {
            if primary.is_none() {
                *primary = Some(ServeError::with_source(
                    ErrorKind::Host,
                    Phase::Session,
                    "leader direct session failed during shutdown",
                    error,
                ));
            }
        }
        Err(error) if error.is_cancelled() => {}
        Err(error) => {
            *unproven = true;
            if primary.is_none() {
                *primary = Some(join_error(error, Phase::Session));
            }
        }
    }
}

fn observe_peer_failure<H: Host>(host: &Arc<H>, error: H::Error) -> Result<(), ServeError> {
    catch_unwind(AssertUnwindSafe(|| host.observe_peer_failure(error))).map_err(|_| {
        ServeError::with_source(
            ErrorKind::Panic,
            Phase::Session,
            "host peer-failure observer panicked",
            PanicFailure("host peer-failure observer panicked"),
        )
    })
}

fn join_error(error: JoinError, phase: Phase) -> ServeError {
    let kind = if error.is_panic() {
        ErrorKind::Panic
    } else {
        ErrorKind::Cancelled
    };
    ServeError::with_source(
        kind,
        phase,
        "owned runtime task did not complete normally",
        error,
    )
}

#[cfg(test)]
mod tests {
    use std::{
        error::Error,
        fmt, io,
        pin::Pin,
        sync::{
            Arc,
            atomic::{AtomicU8, AtomicUsize, Ordering},
        },
        task::{Context, Poll},
    };

    use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

    use super::{Runtime, Shutdown, route_follower};
    use crate::{
        AuthorityPath, ErrorKind, Host, HostFactory, LeaderContext, Phase, Role, RuntimeConfig,
        ServeError, Session, ShutdownReason,
        authority::{Authority, LeaseAcquisition},
    };

    #[derive(Debug)]
    struct FakeError;

    struct PendingReader;

    impl AsyncRead for PendingReader {
        fn poll_read(
            self: Pin<&mut Self>,
            _context: &mut Context<'_>,
            _buffer: &mut ReadBuf<'_>,
        ) -> Poll<io::Result<()>> {
            Poll::Pending
        }
    }

    struct BytesReader {
        bytes: &'static [u8],
        offset: usize,
    }

    impl BytesReader {
        const fn new(bytes: &'static [u8]) -> Self {
            Self { bytes, offset: 0 }
        }
    }

    impl AsyncRead for BytesReader {
        fn poll_read(
            mut self: Pin<&mut Self>,
            _context: &mut Context<'_>,
            buffer: &mut ReadBuf<'_>,
        ) -> Poll<io::Result<()>> {
            let count = buffer
                .remaining()
                .min(self.bytes.len().saturating_sub(self.offset));
            let end = self.offset + count;
            buffer.put_slice(&self.bytes[self.offset..end]);
            self.offset = end;
            Poll::Ready(Ok(()))
        }
    }

    struct FailingWriter(io::ErrorKind);

    impl AsyncWrite for FailingWriter {
        fn poll_write(
            self: Pin<&mut Self>,
            _context: &mut Context<'_>,
            _buffer: &[u8],
        ) -> Poll<io::Result<usize>> {
            Poll::Ready(Err(io::Error::new(self.0, "injected write failure")))
        }

        fn poll_flush(self: Pin<&mut Self>, _context: &mut Context<'_>) -> Poll<io::Result<()>> {
            Poll::Ready(Ok(()))
        }

        fn poll_shutdown(self: Pin<&mut Self>, _context: &mut Context<'_>) -> Poll<io::Result<()>> {
            Poll::Ready(Ok(()))
        }
    }

    struct ShutdownBrokenPipeWriter;

    impl AsyncWrite for ShutdownBrokenPipeWriter {
        fn poll_write(
            self: Pin<&mut Self>,
            _context: &mut Context<'_>,
            buffer: &[u8],
        ) -> Poll<io::Result<usize>> {
            Poll::Ready(Ok(buffer.len()))
        }

        fn poll_flush(self: Pin<&mut Self>, _context: &mut Context<'_>) -> Poll<io::Result<()>> {
            Poll::Ready(Ok(()))
        }

        fn poll_shutdown(self: Pin<&mut Self>, _context: &mut Context<'_>) -> Poll<io::Result<()>> {
            Poll::Ready(Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "injected shutdown failure",
            )))
        }
    }

    impl fmt::Display for FakeError {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("fake host error")
        }
    }

    impl Error for FakeError {}

    struct CountingFactory {
        opens: Arc<AtomicUsize>,
    }

    struct NoopHost;

    impl HostFactory for CountingFactory {
        type Host = NoopHost;
        type Error = FakeError;

        async fn open(self, _context: LeaderContext) -> Result<Self::Host, Self::Error> {
            self.opens.fetch_add(1, Ordering::SeqCst);
            Ok(NoopHost)
        }
    }

    impl Host for NoopHost {
        type Error = FakeError;

        async fn serve_session(&self, _session: Session) -> Result<(), Self::Error> {
            Ok(())
        }

        fn observe_peer_failure(&self, _error: Self::Error) {}

        fn shutdown(
            &mut self,
            _reason: ShutdownReason,
        ) -> impl Future<Output = Result<(), Self::Error>> + Send + 'static {
            std::future::ready(Ok(()))
        }
    }

    struct EchoFactory {
        opens: Arc<AtomicUsize>,
    }

    struct EchoHost;

    struct LifecycleFactory {
        state: Arc<LifecycleState>,
        fail_shutdown: bool,
    }

    struct LifecycleHost {
        state: Arc<LifecycleState>,
        fail_shutdown: bool,
    }

    #[derive(Default)]
    struct LifecycleState {
        opens: AtomicUsize,
        shutdowns: AtomicUsize,
        reason: AtomicU8,
    }

    impl HostFactory for EchoFactory {
        type Host = EchoHost;
        type Error = FakeError;

        async fn open(self, _context: LeaderContext) -> Result<Self::Host, Self::Error> {
            self.opens.fetch_add(1, Ordering::SeqCst);
            Ok(EchoHost)
        }
    }

    impl Host for EchoHost {
        type Error = FakeError;

        async fn serve_session(&self, session: Session) -> Result<(), Self::Error> {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};

            let (mut reader, mut writer, cancellation) = session.into_parts();
            let mut byte = [0_u8; 1];
            loop {
                tokio::select! {
                    () = cancellation.cancelled() => return Ok(()),
                    read = reader.read(&mut byte) => {
                        let count = read.map_err(|_| FakeError)?;
                        if count == 0 {
                            return Ok(());
                        }
                        writer.write_all(&byte[..count]).await.map_err(|_| FakeError)?;
                        writer.flush().await.map_err(|_| FakeError)?;
                    }
                }
            }
        }

        fn observe_peer_failure(&self, _error: Self::Error) {}

        fn shutdown(
            &mut self,
            _reason: ShutdownReason,
        ) -> impl Future<Output = Result<(), Self::Error>> + Send + 'static {
            std::future::ready(Ok(()))
        }
    }

    impl HostFactory for LifecycleFactory {
        type Host = LifecycleHost;
        type Error = FakeError;

        async fn open(self, _context: LeaderContext) -> Result<Self::Host, Self::Error> {
            self.state.opens.fetch_add(1, Ordering::SeqCst);
            Ok(LifecycleHost {
                state: self.state,
                fail_shutdown: self.fail_shutdown,
            })
        }
    }

    impl Host for LifecycleHost {
        type Error = FakeError;

        async fn serve_session(&self, session: Session) -> Result<(), Self::Error> {
            let (_, _, cancellation) = session.into_parts();
            cancellation.cancelled().await;
            Ok(())
        }

        fn observe_peer_failure(&self, _error: Self::Error) {}

        fn shutdown(
            &mut self,
            reason: ShutdownReason,
        ) -> impl Future<Output = Result<(), Self::Error>> + Send + 'static {
            let encoded = match reason {
                ShutdownReason::Requested => 1,
                ShutdownReason::DirectSessionCompleted => 2,
                ShutdownReason::Failure => 3,
            };
            self.state.reason.store(encoded, Ordering::SeqCst);
            self.state.shutdowns.fetch_add(1, Ordering::SeqCst);
            if self.fail_shutdown {
                std::future::ready(Err(FakeError))
            } else {
                std::future::ready(Ok(()))
            }
        }
    }

    async fn wait_for_counter(counter: &AtomicUsize, expected: usize) {
        use std::time::Duration;

        tokio::time::timeout(Duration::from_secs(2), async {
            while counter.load(Ordering::SeqCst) != expected {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("lifecycle counter deadline");
    }

    fn assert_send<T: Send>() {}

    fn assert_send_sync<T: Send + Sync>() {}

    fn assert_session_io_kind(error: &ServeError, expected: io::ErrorKind) {
        assert_eq!(error.kind(), ErrorKind::Transport);
        assert_eq!(error.phase(), Phase::Session);
        let source = error
            .source()
            .and_then(|source| source.downcast_ref::<io::Error>())
            .expect("session transport error retains its I/O source");
        assert_eq!(source.kind(), expected);
    }

    #[test]
    fn public_runtime_handles_have_owned_thread_safe_shapes() {
        assert_send_sync::<Shutdown>();
        assert_send_sync::<ServeError>();
        assert_send::<Runtime<CountingFactory>>();
        assert_send::<Session>();
    }

    #[tokio::test]
    async fn caller_eof_normalizes_leader_half_close_broken_pipe() {
        route_follower(
            tokio::io::empty(),
            ShutdownBrokenPipeWriter,
            tokio::io::empty(),
            tokio::io::sink(),
        )
        .await
        .expect("input EOF owns clean half-close completion");
    }

    #[tokio::test]
    async fn caller_eof_normalizes_output_broken_pipe() {
        route_follower(
            BytesReader::new(b"response"),
            tokio::io::sink(),
            tokio::io::empty(),
            FailingWriter(io::ErrorKind::BrokenPipe),
        )
        .await
        .expect("output BrokenPipe after input EOF is a clean close");
    }

    #[tokio::test]
    async fn broken_pipe_before_caller_eof_remains_a_transport_error() {
        let error = route_follower(
            BytesReader::new(b"response"),
            tokio::io::sink(),
            PendingReader,
            FailingWriter(io::ErrorKind::BrokenPipe),
        )
        .await
        .expect_err("output failure precedes caller EOF");

        assert_session_io_kind(&error, io::ErrorKind::BrokenPipe);
    }

    #[tokio::test]
    async fn upstream_broken_pipe_without_proven_eof_remains_a_transport_error() {
        let error = route_follower(
            tokio::io::empty(),
            FailingWriter(io::ErrorKind::BrokenPipe),
            BytesReader::new(b"request"),
            tokio::io::sink(),
        )
        .await
        .expect_err("failed upstream copy has not observed caller EOF");

        assert_session_io_kind(&error, io::ErrorKind::BrokenPipe);
    }

    #[tokio::test]
    async fn non_broken_output_failure_after_caller_eof_remains_an_error() {
        let error = route_follower(
            BytesReader::new(b"response"),
            tokio::io::sink(),
            tokio::io::empty(),
            FailingWriter(io::ErrorKind::ConnectionReset),
        )
        .await
        .expect_err("only BrokenPipe is a clean post-EOF close");

        assert_session_io_kind(&error, io::ErrorKind::ConnectionReset);
    }

    #[tokio::test]
    async fn leader_eof_before_caller_eof_remains_an_early_close_error() {
        let error = route_follower(
            tokio::io::empty(),
            tokio::io::sink(),
            PendingReader,
            tokio::io::sink(),
        )
        .await
        .expect_err("leader closed before caller input completed");

        assert_session_io_kind(&error, io::ErrorKind::ConnectionAborted);
    }

    #[test]
    fn shutdown_requested_before_election_never_opens_the_factory() {
        let tokio = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("test runtime");
        tokio.block_on(async {
            let root = tempfile::tempdir().expect("temporary authority root");
            let authority =
                AuthorityPath::new(root.path().join("runtime")).expect("test authority path");
            let opens = Arc::new(AtomicUsize::new(0));
            let runtime = Runtime::new(
                RuntimeConfig::new(authority),
                CountingFactory {
                    opens: Arc::clone(&opens),
                },
            );
            let shutdown = runtime.shutdown();
            shutdown.request();

            let exit = runtime
                .serve_io(tokio::io::empty(), tokio::io::sink())
                .await
                .expect("pre-requested shutdown");

            assert!(exit.is_shutdown_requested());
            assert_eq!(exit.role(), None);
            assert_eq!(opens.load(Ordering::SeqCst), 0);
            assert!(shutdown.is_requested());
            let _ = Role::Leader;
        });
    }

    #[test]
    fn dropping_the_caller_future_reaps_the_leader_and_releases_authority() {
        let tokio = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("test runtime");
        tokio.block_on(async {
            let root = tempfile::tempdir().expect("temporary authority root");
            let authority_path =
                AuthorityPath::new(root.path().join("runtime")).expect("test authority path");
            let state = Arc::new(LifecycleState::default());
            let runtime = Runtime::new(
                RuntimeConfig::new(authority_path.clone()),
                LifecycleFactory {
                    state: Arc::clone(&state),
                    fail_shutdown: false,
                },
            );
            let (application, _peer) = tokio::io::duplex(64);
            let (reader, writer) = tokio::io::split(application);
            let caller = tokio::spawn(runtime.serve_io(reader, writer));
            wait_for_counter(&state.opens, 1).await;

            caller.abort();
            assert!(
                caller
                    .await
                    .expect_err("caller task was cancelled")
                    .is_cancelled()
            );
            wait_for_counter(&state.shutdowns, 1).await;
            assert_eq!(state.reason.load(Ordering::SeqCst), 1);

            let authority = Authority::new(&authority_path);
            let lease = tokio::time::timeout(std::time::Duration::from_secs(2), async {
                loop {
                    match authority
                        .acquire()
                        .expect("authority remains valid while reaper finishes")
                    {
                        LeaseAcquisition::Acquired(lease) => break lease,
                        LeaseAcquisition::Held => tokio::task::yield_now().await,
                    }
                }
            })
            .await
            .expect("retained reaper releases authority");
            lease.release().expect("release test lease");
        });
    }

    #[test]
    fn shutdown_failure_is_typed_and_retains_the_authority_owner() {
        let tokio = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("test runtime");
        tokio.block_on(async {
            let root = tempfile::tempdir().expect("temporary authority root");
            let authority_path =
                AuthorityPath::new(root.path().join("runtime")).expect("test authority path");
            let state = Arc::new(LifecycleState::default());
            let runtime = Runtime::new(
                RuntimeConfig::new(authority_path.clone()),
                LifecycleFactory {
                    state: Arc::clone(&state),
                    fail_shutdown: true,
                },
            );
            let shutdown = runtime.shutdown();
            let (application, _peer) = tokio::io::duplex(64);
            let (reader, writer) = tokio::io::split(application);
            let serving = tokio::spawn(runtime.serve_io(reader, writer));
            wait_for_counter(&state.opens, 1).await;
            shutdown.request();

            let error = serving
                .await
                .expect("supervisor join")
                .expect_err("host shutdown failure");
            assert_eq!(error.kind(), ErrorKind::Host);
            assert_eq!(error.phase(), Phase::Shutdown);
            assert!(error.source().is_some());
            assert_eq!(state.shutdowns.load(Ordering::SeqCst), 1);
            assert!(matches!(
                Authority::new(&authority_path)
                    .acquire()
                    .expect("retained lease remains inspectable"),
                LeaseAcquisition::Held
            ));
        });
    }

    #[test]
    fn one_leader_factory_serves_direct_and_follower_streams() {
        use std::time::Duration;

        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let tokio = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("test runtime");
        tokio.block_on(async {
            let root = tempfile::tempdir().expect("temporary authority root");
            let authority =
                AuthorityPath::new(root.path().join("runtime")).expect("test authority path");
            let leader_opens = Arc::new(AtomicUsize::new(0));
            let follower_opens = Arc::new(AtomicUsize::new(0));
            let leader = Runtime::new(
                RuntimeConfig::new(authority.clone()),
                EchoFactory {
                    opens: Arc::clone(&leader_opens),
                },
            );
            let leader_shutdown = leader.shutdown();
            let (leader_io, mut leader_peer) = tokio::io::duplex(128);
            let (leader_read, leader_write) = tokio::io::split(leader_io);
            let leader_task = tokio::spawn(leader.serve_io(leader_read, leader_write));

            tokio::time::timeout(Duration::from_secs(2), async {
                while leader_opens.load(Ordering::SeqCst) == 0 {
                    tokio::task::yield_now().await;
                }
            })
            .await
            .expect("leader factory readiness");

            let follower = Runtime::new(
                RuntimeConfig::new(authority),
                EchoFactory {
                    opens: Arc::clone(&follower_opens),
                },
            );
            let follower_shutdown = follower.shutdown();
            let (follower_io, mut follower_peer) = tokio::io::duplex(128);
            let (follower_read, follower_write) = tokio::io::split(follower_io);
            let follower_task = tokio::spawn(follower.serve_io(follower_read, follower_write));

            leader_peer
                .write_all(b"L")
                .await
                .expect("leader direct write");
            let mut direct = [0_u8; 1];
            tokio::time::timeout(Duration::from_secs(2), leader_peer.read_exact(&mut direct))
                .await
                .expect("leader direct response deadline")
                .expect("leader direct response");
            assert_eq!(&direct, b"L");

            follower_peer.write_all(b"F").await.expect("follower write");
            let mut routed = [0_u8; 1];
            tokio::time::timeout(
                Duration::from_secs(2),
                follower_peer.read_exact(&mut routed),
            )
            .await
            .expect("follower response deadline")
            .expect("follower response");
            assert_eq!(&routed, b"F");
            assert_eq!(leader_opens.load(Ordering::SeqCst), 1);
            assert_eq!(follower_opens.load(Ordering::SeqCst), 0);

            follower_shutdown.request();
            let follower_exit = follower_task
                .await
                .expect("follower supervisor join")
                .expect("follower shutdown");
            assert_eq!(follower_exit.role(), Some(Role::Follower));
            assert!(follower_exit.is_shutdown_requested());

            leader_shutdown.request();
            let leader_exit = leader_task
                .await
                .expect("leader supervisor join")
                .expect("leader shutdown");
            assert_eq!(leader_exit.role(), Some(Role::Leader));
            assert!(leader_exit.is_shutdown_requested());
        });
    }
}
