mod authority;
mod leader;
#[cfg(test)]
mod tests;

use std::{
    fmt, io,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
    time::Duration,
};

pub(super) use authority::RuntimeLease;
#[cfg(not(windows))]
use authority::normalize_existing_database_path;
use authority::{
    CheckedLeaseOwner, LeaseAcquisition, RuntimeIdentity, RuntimePaths, RuntimeRecord,
    ValidatedRuntimeRecord, lease_generation, normalize_database_path, read_record,
};
#[cfg(windows)]
use authority::{normalize_database_candidate_path, validate_windows_user_local_database};
use leader::{LeaderRuntime, PeerShutdownDeadlines, PeerTaskSetExit};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt, ReadBuf},
    net::{TcpListener, TcpStream},
    sync::{Semaphore, oneshot, watch},
    task::JoinSet,
    time::{sleep, timeout, timeout_at},
};

use super::{
    database_family::{self, DatabaseFamilyDiagnostic},
    mcp::CoordinationService,
    runtime::CoordinationRuntimeConfig,
};

const RUNTIME_SCHEMA: u32 = 1;
const RUNTIME_PROTOCOL: &str = "SURGEIST-COORDINATION";
const MAX_HANDSHAKE_BYTES: usize = 512;
const MAX_MCP_MESSAGE_BYTES: usize = 2 * 1024 * 1024;
const MAX_RUNTIME_CONNECTIONS: usize = 32;
// The election window must cover the old generation's full five-second owned
// shutdown before declaring the shared runtime unavailable.
const DISCOVERY_ATTEMPTS: usize = 240;
const DISCOVERY_INTERVAL: Duration = Duration::from_millis(25);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);

pub(super) async fn serve(config: CoordinationRuntimeConfig) -> Result<(), SharedRuntimeError> {
    RuntimeRole::elect(config).await?.serve_stdio().await
}

#[cfg(test)]
pub(super) async fn elect_for_test(
    config: CoordinationRuntimeConfig,
) -> Result<(), SharedRuntimeError> {
    RuntimeRole::elect(config).await.map(drop)
}

#[derive(Debug)]
enum RuntimeRole {
    Leader(Box<LeaderRuntime>),
    Follower(FollowerRuntime),
}

impl RuntimeRole {
    async fn elect(config: CoordinationRuntimeConfig) -> Result<Self, SharedRuntimeError> {
        #[cfg(windows)]
        {
            let local_app_data = std::env::var_os("LOCALAPPDATA");
            Self::elect_windows(config, local_app_data.as_deref()).await
        }
        #[cfg(not(windows))]
        {
            Self::elect_unrestricted(config).await
        }
    }

    #[cfg(not(windows))]
    async fn elect_unrestricted(
        mut config: CoordinationRuntimeConfig,
    ) -> Result<Self, SharedRuntimeError> {
        if config.database_path == std::path::Path::new(":memory:") {
            return Err(SharedRuntimeError::InvalidConfiguration(
                "shared plugin runtime requires a file-backed database".into(),
            ));
        }
        let configured_database_path = config.database_path.clone();
        let classification = database_family::classify(&configured_database_path).await;
        let pending_diagnostic = classification.diagnostic(&configured_database_path);
        config.database_path = match pending_diagnostic {
            Some(_) => match normalize_existing_database_path(&configured_database_path) {
                Ok(path) => path,
                Err(_) => {
                    return Err(SharedRuntimeError::DatabaseFamily(Box::new(
                        pending_diagnostic.expect("rejected family has a diagnostic"),
                    )));
                }
            },
            None => normalize_database_path(&configured_database_path)?,
        };
        Self::elect_prepared(config, configured_database_path, pending_diagnostic).await
    }

    #[cfg(windows)]
    async fn elect_windows(
        mut config: CoordinationRuntimeConfig,
        local_app_data: Option<&std::ffi::OsStr>,
    ) -> Result<Self, SharedRuntimeError> {
        let configured_database_path = config.database_path.clone();
        let candidate = normalize_database_candidate_path(&configured_database_path)?;
        validate_windows_user_local_database(&candidate, local_app_data)?;
        config.database_path = normalize_database_path(&candidate)?;
        validate_windows_user_local_database(&config.database_path, local_app_data)?;
        let classification = database_family::classify(&config.database_path).await;
        let pending_diagnostic = classification.diagnostic(&configured_database_path);
        Self::elect_prepared(config, configured_database_path, pending_diagnostic).await
    }

    #[cfg(all(test, windows))]
    async fn elect_windows_for_test(
        config: CoordinationRuntimeConfig,
        local_app_data: Option<&std::ffi::OsStr>,
    ) -> Result<Self, SharedRuntimeError> {
        Self::elect_windows(config, local_app_data).await
    }

    async fn elect_prepared(
        config: CoordinationRuntimeConfig,
        configured_database_path: std::path::PathBuf,
        pending_diagnostic: Option<DatabaseFamilyDiagnostic>,
    ) -> Result<Self, SharedRuntimeError> {
        let paths = RuntimePaths::for_database(&config.database_path);
        let identity = RuntimeIdentity::for_database(&config.database_path);

        for attempt in 0..DISCOVERY_ATTEMPTS {
            match connect_to_published_leader(&paths, &identity).await {
                Ok(Some(follower)) => return Ok(Self::Follower(follower)),
                Ok(None) => {}
                Err(error) => return Err(error),
            }

            let lease = match pending_diagnostic.as_ref() {
                Some(diagnostic) => match CheckedLeaseOwner::acquire_existing(&paths)? {
                    LeaseAcquisition::Absent => {
                        return Err(SharedRuntimeError::DatabaseFamily(Box::new(
                            diagnostic.clone(),
                        )));
                    }
                    LeaseAcquisition::Held => None,
                    LeaseAcquisition::Acquired(owner) => {
                        let classification = database_family::classify(&config.database_path).await;
                        if let Some(diagnostic) =
                            classification.diagnostic(&configured_database_path)
                        {
                            return Err(SharedRuntimeError::DatabaseFamily(Box::new(diagnostic)));
                        }
                        Some(owner.claim()?)
                    }
                },
                None => RuntimeLease::acquire(&paths)?,
            };
            match lease {
                Some(lease) => {
                    return LeaderRuntime::open(config, identity, lease)
                        .await
                        .map(Box::new)
                        .map(Self::Leader);
                }
                None if attempt + 1 < DISCOVERY_ATTEMPTS => {
                    sleep(DISCOVERY_INTERVAL).await;
                }
                None => {}
            }
        }

        Err(SharedRuntimeError::Unavailable(
            "runtime election did not converge".into(),
        ))
    }

    async fn serve_stdio(self) -> Result<(), SharedRuntimeError> {
        match self {
            Self::Leader(leader) => leader.serve_stdio().await,
            Self::Follower(follower) => follower.serve_stdio().await,
        }
    }

    #[cfg(test)]
    const fn is_leader(&self) -> bool {
        matches!(self, Self::Leader(_))
    }
}
#[derive(Debug)]
struct FollowerRuntime {
    stream: TcpStream,
}

impl FollowerRuntime {
    async fn serve_stdio(mut self) -> Result<(), SharedRuntimeError> {
        let (mut leader_read, mut leader_write) = self.stream.split();
        let mut stdin = tokio::io::stdin();
        let mut stdout = tokio::io::stdout();
        let upstream = async {
            tokio::io::copy(&mut stdin, &mut leader_write).await?;
            leader_write.shutdown().await
        };
        let downstream = async {
            tokio::io::copy(&mut leader_read, &mut stdout).await?;
            stdout.flush().await?;
            Err(io::Error::new(
                io::ErrorKind::ConnectionAborted,
                "shared runtime leader closed the MCP connection",
            ))
        };
        tokio::select! {
            result = upstream => result?,
            result = downstream => result?,
        }
        Ok(())
    }
}
async fn connect_to_published_leader(
    paths: &RuntimePaths,
    identity: &RuntimeIdentity,
) -> Result<Option<FollowerRuntime>, SharedRuntimeError> {
    let Some(active_generation) = lease_generation(&paths.lease) else {
        return Ok(None);
    };
    let record = match read_record(&paths.record) {
        Ok(Some(record)) => record,
        Ok(None) => return Ok(None),
        Err(SharedRuntimeError::InvalidRecord(_)) => return Ok(None),
        Err(error) => return Err(error),
    };
    let validated = match record.validate(identity, active_generation) {
        Ok(validated) => validated,
        Err(_) => return Ok(None),
    };
    let stream = match timeout(
        CONNECT_TIMEOUT,
        TcpStream::connect(validated.endpoint.address()),
    )
    .await
    {
        Ok(Ok(stream)) => stream,
        Ok(Err(_)) | Err(_) => return Ok(None),
    };
    match authenticate_follower(stream, &validated).await {
        Ok(stream) => Ok(Some(FollowerRuntime::from(stream))),
        Err(_) => Ok(None),
    }
}

impl From<TcpStream> for FollowerRuntime {
    fn from(stream: TcpStream) -> Self {
        Self { stream }
    }
}

async fn authenticate_follower(
    mut stream: TcpStream,
    record: &ValidatedRuntimeRecord,
) -> Result<TcpStream, SharedRuntimeError> {
    let request = format!(
        "{RUNTIME_PROTOCOL} {} {} {}\n",
        RUNTIME_SCHEMA,
        record.generation.to_text(),
        record.token.as_str()
    );
    timeout(HANDSHAKE_TIMEOUT, stream.write_all(request.as_bytes()))
        .await
        .map_err(|_| SharedRuntimeError::Handshake("leader handshake write timed out".into()))??;
    let response = timeout(HANDSHAKE_TIMEOUT, read_bounded_line(&mut stream))
        .await
        .map_err(|_| {
            SharedRuntimeError::Handshake("leader handshake response timed out".into())
        })??;
    let expected = format!("{RUNTIME_PROTOCOL} OK {}\n", record.generation.to_text());
    if response != expected.as_bytes() {
        return Err(SharedRuntimeError::Handshake(
            "leader rejected the runtime handshake".into(),
        ));
    }
    Ok(stream)
}
async fn accept_connections(
    listener: TcpListener,
    service: CoordinationService,
    record: RuntimeRecord,
    mut shutdown_request: oneshot::Receiver<PeerShutdownDeadlines>,
    #[cfg(test)] peer_control: leader::PeerTaskTestControl,
) -> PeerTaskSetExit {
    let permits = Arc::new(Semaphore::new(MAX_RUNTIME_CONNECTIONS));
    let (peer_shutdown, _) = watch::channel(false);
    let mut peers = JoinSet::new();
    let deadlines = loop {
        tokio::select! {
            biased;
            requested = &mut shutdown_request => {
                break requested.unwrap_or_else(|_| PeerShutdownDeadlines::from_now());
            }
            completed = peers.join_next(), if !peers.is_empty() => {
                observe_peer_completion(completed);
            }
            accepted = listener.accept() => {
                let Ok((stream, peer)) = accepted else {
                    break PeerShutdownDeadlines::from_now();
                };
                if !peer.ip().is_loopback() {
                    continue;
                }
                let Ok(permit) = permits.clone().try_acquire_owned() else {
                    continue;
                };
                let service = service.clone();
                let record = record.clone();
                let shutdown = peer_shutdown.subscribe();
                #[cfg(test)]
                let peer_control = peer_control.clone();
                peers.spawn(async move {
                    let _permit = permit;
                    serve_authenticated_peer(
                        stream,
                        service,
                        &record,
                        shutdown,
                        #[cfg(test)]
                        peer_control,
                    )
                    .await
                });
            }
        }
    };

    drop(listener);
    let _ = peer_shutdown.send(true);
    while !peers.is_empty() {
        match timeout_at(deadlines.cooperative, peers.join_next()).await {
            Ok(completed) => observe_peer_completion(completed),
            Err(_) => break,
        }
    }
    if peers.is_empty() {
        return PeerTaskSetExit::Complete;
    }

    peers.abort_all();
    while !peers.is_empty() {
        match timeout_at(deadlines.absolute, peers.join_next()).await {
            Ok(completed) => observe_peer_completion(completed),
            Err(_) => return PeerTaskSetExit::Incomplete(peers),
        }
    }
    PeerTaskSetExit::Complete
}

fn observe_peer_completion(
    completed: Option<Result<Result<(), SharedRuntimeError>, tokio::task::JoinError>>,
) {
    if let Some(Ok(Err(error))) = completed {
        eprintln!("surgeist-agent: rejected shared runtime connection: {error}");
    }
}

async fn serve_authenticated_peer(
    mut stream: TcpStream,
    service: CoordinationService,
    record: &RuntimeRecord,
    mut shutdown: watch::Receiver<bool>,
    #[cfg(test)] peer_control: leader::PeerTaskTestControl,
) -> Result<(), SharedRuntimeError> {
    let request = timeout(HANDSHAKE_TIMEOUT, read_bounded_line(&mut stream))
        .await
        .map_err(|_| SharedRuntimeError::Handshake("runtime handshake timed out".into()))??;
    let expected = format!(
        "{RUNTIME_PROTOCOL} {} {} {}\n",
        RUNTIME_SCHEMA, record.generation, record.token
    );
    if request != expected.as_bytes() {
        return Err(SharedRuntimeError::Handshake(
            "runtime handshake is invalid".into(),
        ));
    }
    let response = format!("{RUNTIME_PROTOCOL} OK {}\n", record.generation);
    stream.write_all(response.as_bytes()).await?;
    #[cfg(test)]
    peer_control.pause_after_authentication().await;
    let (read, write) = stream.into_split();
    let read = BoundedLineReader::new(read, MAX_MCP_MESSAGE_BYTES);
    let running = service
        .serve((read, write))
        .await
        .map_err(|error| SharedRuntimeError::Mcp(error.to_string()))?;
    let cancellation = running.cancellation_token();
    let waiting = running.waiting();
    tokio::pin!(waiting);
    tokio::select! {
        result = &mut waiting => result
            .map(|_| ())
            .map_err(|error| SharedRuntimeError::Mcp(error.to_string())),
        requested = shutdown.changed() => {
            if requested.is_ok() {
                cancellation.cancel();
            }
            waiting
                .await
                .map(|_| ())
                .map_err(|error| SharedRuntimeError::Mcp(error.to_string()))
        }
    }
}

#[derive(Debug)]
struct BoundedLineReader<R> {
    inner: R,
    bytes_since_newline: usize,
    max_line_bytes: usize,
}

impl<R> BoundedLineReader<R> {
    const fn new(inner: R, max_line_bytes: usize) -> Self {
        Self {
            inner,
            bytes_since_newline: 0,
            max_line_bytes,
        }
    }
}

impl<R: AsyncRead + Unpin> AsyncRead for BoundedLineReader<R> {
    fn poll_read(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        output: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        if output.remaining() == 0 {
            return Poll::Ready(Ok(()));
        }
        let mut scratch = [0_u8; 8192];
        let writable = output.remaining().min(scratch.len());
        let mut scratch_buffer = ReadBuf::new(&mut scratch[..writable]);
        match Pin::new(&mut this.inner).poll_read(context, &mut scratch_buffer) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(Err(error)) => Poll::Ready(Err(error)),
            Poll::Ready(Ok(())) => {
                for byte in scratch_buffer.filled() {
                    if *byte == b'\n' {
                        this.bytes_since_newline = 0;
                    } else {
                        this.bytes_since_newline = this.bytes_since_newline.saturating_add(1);
                        if this.bytes_since_newline > this.max_line_bytes {
                            return Poll::Ready(Err(io::Error::new(
                                io::ErrorKind::InvalidData,
                                "shared MCP message exceeds its byte bound",
                            )));
                        }
                    }
                }
                output.put_slice(scratch_buffer.filled());
                Poll::Ready(Ok(()))
            }
        }
    }
}

async fn read_bounded_line(stream: &mut TcpStream) -> Result<Vec<u8>, SharedRuntimeError> {
    let mut line = Vec::with_capacity(128);
    for _ in 0..MAX_HANDSHAKE_BYTES {
        let byte = stream.read_u8().await?;
        line.push(byte);
        if byte == b'\n' {
            return Ok(line);
        }
    }
    Err(SharedRuntimeError::Handshake(
        "runtime handshake exceeds its bound".into(),
    ))
}

#[derive(Debug)]
pub(super) enum SharedRuntimeError {
    InvalidConfiguration(String),
    InvalidRecord(String),
    DatabaseFamily(Box<DatabaseFamilyDiagnostic>),
    Unavailable(String),
    Handshake(String),
    Mcp(String),
    IncompleteShutdown { pending_peers: Option<usize> },
    Io(io::Error),
    Json(serde_json::Error),
}

impl fmt::Display for SharedRuntimeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidConfiguration(message) => {
                write!(formatter, "invalid shared runtime configuration: {message}")
            }
            Self::InvalidRecord(message) => write!(formatter, "invalid runtime record: {message}"),
            Self::DatabaseFamily(diagnostic) => diagnostic.fmt(formatter),
            Self::Unavailable(message) => {
                write!(formatter, "shared runtime unavailable: {message}")
            }
            Self::Handshake(message) => {
                write!(formatter, "shared runtime handshake failed: {message}")
            }
            Self::Mcp(message) => write!(formatter, "shared MCP session failed: {message}"),
            Self::IncompleteShutdown { pending_peers } => match pending_peers {
                Some(pending_peers) => write!(
                    formatter,
                    "shared runtime shutdown reached its absolute deadline with {pending_peers} peer task(s) still unresolved; runtime ownership was retained fail-closed"
                ),
                None => formatter.write_str(
                    "shared runtime shutdown task completion could not be confirmed; runtime ownership was retained fail-closed",
                ),
            },
            Self::Io(error) => write!(formatter, "shared runtime I/O failed: {error}"),
            Self::Json(error) => write!(formatter, "shared runtime JSON failed: {error}"),
        }
    }
}

impl std::error::Error for SharedRuntimeError {}

impl From<io::Error> for SharedRuntimeError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<serde_json::Error> for SharedRuntimeError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}
