use std::{
    fmt,
    fs::{self, TryLockError},
    io::{self, Write},
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
    time::Duration,
};

use rmcp::ServiceExt;
use serde::{Deserialize, Serialize};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt, ReadBuf},
    net::{TcpListener, TcpStream},
    sync::Semaphore,
    task::JoinHandle,
    time::{sleep, timeout},
};
use uuid::Uuid;

use super::{
    database_family::{self, DatabaseFamilyDiagnostic},
    mcp::CoordinationService,
    runtime::{CoordinationRuntime, CoordinationRuntimeConfig},
    sha256,
};

const RUNTIME_SCHEMA: u32 = 1;
const RUNTIME_PROTOCOL: &str = "SURGEIST-COORDINATION";
const MAX_HANDSHAKE_BYTES: usize = 512;
const MAX_MCP_MESSAGE_BYTES: usize = 2 * 1024 * 1024;
const MAX_RUNTIME_CONNECTIONS: usize = 32;
const MAX_RECORD_BYTES: u64 = 4096;
const DISCOVERY_ATTEMPTS: usize = 100;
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
    async fn elect(mut config: CoordinationRuntimeConfig) -> Result<Self, SharedRuntimeError> {
        if config.database_path == Path::new(":memory:") {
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
        let paths = RuntimePaths::for_database(&config.database_path);
        let identity = RuntimeIdentity::for_database(&config.database_path);

        for attempt in 0..DISCOVERY_ATTEMPTS {
            match connect_to_published_leader(&paths, &identity).await {
                Ok(Some(follower)) => return Ok(Self::Follower(follower)),
                Ok(None) => {}
                Err(error) => return Err(error),
            }

            let lease = match pending_diagnostic.as_ref() {
                Some(diagnostic) => match ExistingRuntimeLease::acquire(&paths)? {
                    ExistingRuntimeLease::Absent => {
                        return Err(SharedRuntimeError::DatabaseFamily(Box::new(
                            diagnostic.clone(),
                        )));
                    }
                    ExistingRuntimeLease::Held => None,
                    ExistingRuntimeLease::Acquired(file) => {
                        let classification = database_family::classify(&config.database_path).await;
                        if let Some(diagnostic) =
                            classification.diagnostic(&configured_database_path)
                        {
                            return Err(SharedRuntimeError::DatabaseFamily(Box::new(diagnostic)));
                        }
                        Some(RuntimeLease::claim_locked(&paths, file)?)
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

#[derive(Debug, Clone, PartialEq, Eq)]
struct RuntimeIdentity(String);

impl RuntimeIdentity {
    fn for_database(database: &Path) -> Self {
        Self(sha256::digest_hex(database.as_os_str().as_encoded_bytes()))
    }

    fn parse(value: String) -> Result<Self, SharedRuntimeError> {
        let Some(digest) = value.strip_prefix("sha256:") else {
            return Err(SharedRuntimeError::InvalidRecord(
                "runtime identity is not canonical".into(),
            ));
        };
        if digest.len() != 64 || !digest.bytes().all(is_lower_hex) {
            return Err(SharedRuntimeError::InvalidRecord(
                "runtime identity is not canonical".into(),
            ));
        }
        Ok(Self(value))
    }

    fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RuntimeGeneration(Uuid);

impl RuntimeGeneration {
    fn new() -> Self {
        Self(Uuid::now_v7())
    }

    fn parse(value: &str) -> Result<Self, SharedRuntimeError> {
        let generation = Uuid::parse_str(value).map_err(|_| {
            SharedRuntimeError::InvalidRecord("runtime generation is not a UUID".into())
        })?;
        if generation.hyphenated().to_string() != value {
            return Err(SharedRuntimeError::InvalidRecord(
                "runtime generation is not canonical".into(),
            ));
        }
        if generation.get_version_num() != 7 {
            return Err(SharedRuntimeError::InvalidRecord(
                "runtime generation UUID version is unsupported".into(),
            ));
        }
        Ok(Self(generation))
    }

    fn to_text(self) -> String {
        self.0.hyphenated().to_string()
    }
}

#[derive(Clone, PartialEq, Eq)]
struct RuntimeSecret(String);

impl RuntimeSecret {
    fn generate() -> Self {
        Self(format!(
            "{}{}",
            Uuid::now_v7().simple(),
            Uuid::now_v7().simple()
        ))
    }

    fn parse(value: String) -> Result<Self, SharedRuntimeError> {
        if value.len() != 64 || !value.bytes().all(is_lower_hex) {
            return Err(SharedRuntimeError::InvalidRecord(
                "runtime token is not canonical".into(),
            ));
        }
        Ok(Self(value))
    }

    fn as_str(&self) -> &str {
        &self.0
    }

    fn into_text(self) -> String {
        self.0
    }
}

impl fmt::Debug for RuntimeSecret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("RuntimeSecret(REDACTED)")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LoopbackEndpoint(SocketAddr);

impl LoopbackEndpoint {
    fn from_bound(address: SocketAddr) -> Result<Self, SharedRuntimeError> {
        if !address.ip().is_loopback() || address.port() == 0 {
            return Err(SharedRuntimeError::InvalidRecord(
                "runtime endpoint is not a bound loopback address".into(),
            ));
        }
        Ok(Self(address))
    }

    fn parse(value: &str) -> Result<Self, SharedRuntimeError> {
        let endpoint = value
            .parse::<SocketAddr>()
            .map_err(|_| SharedRuntimeError::InvalidRecord("runtime endpoint is invalid".into()))?;
        let endpoint = Self::from_bound(endpoint)?;
        if endpoint.to_text() != value {
            return Err(SharedRuntimeError::InvalidRecord(
                "runtime endpoint is not canonical".into(),
            ));
        }
        Ok(endpoint)
    }

    fn address(self) -> SocketAddr {
        self.0
    }

    fn to_text(self) -> String {
        self.0.to_string()
    }
}

const fn is_lower_hex(byte: u8) -> bool {
    byte.is_ascii_digit() || matches!(byte, b'a'..=b'f')
}

#[derive(Debug)]
struct LeaderRuntime {
    runtime: CoordinationRuntime,
    _lease: RuntimeLease,
    accept_task: JoinHandle<()>,
}

impl LeaderRuntime {
    async fn open(
        config: CoordinationRuntimeConfig,
        identity: RuntimeIdentity,
        lease: RuntimeLease,
    ) -> Result<Self, SharedRuntimeError> {
        if !config.dashboard_address.ip().is_loopback() {
            return Err(SharedRuntimeError::InvalidConfiguration(format!(
                "dashboard address '{}' is not loopback",
                config.dashboard_address
            )));
        }

        let runtime = CoordinationRuntime::open(config, &lease)
            .await
            .map_err(|error| SharedRuntimeError::Unavailable(error.to_string()))?;
        remove_if_exists(&lease.paths.record)?;
        let listener =
            TcpListener::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)).await?;
        let endpoint = LoopbackEndpoint::from_bound(listener.local_addr()?)?;
        let record = RuntimeRecord::new(&identity, lease.generation, endpoint);
        record.publish(&lease.paths)?;

        let service = runtime.service().clone();
        let accept_record = record.clone();
        let accept_task = tokio::spawn(async move {
            accept_connections(listener, service, accept_record).await;
        });
        Ok(Self {
            runtime,
            _lease: lease,
            accept_task,
        })
    }

    async fn serve_stdio(self) -> Result<(), SharedRuntimeError> {
        let service = self.runtime.service().clone();
        let result = service
            .serve(rmcp::transport::stdio())
            .await
            .map_err(|error| SharedRuntimeError::Mcp(error.to_string()))?
            .waiting()
            .await
            .map(|_| ())
            .map_err(|error| SharedRuntimeError::Mcp(error.to_string()));
        self.accept_task.abort();
        result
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

#[derive(Debug, Clone)]
struct RuntimePaths {
    lease: PathBuf,
    record: PathBuf,
}

impl RuntimePaths {
    fn for_database(database: &Path) -> Self {
        Self {
            lease: sidecar(database, ".runtime.lock"),
            record: sidecar(database, ".runtime.json"),
        }
    }
}

fn sidecar(database: &Path, suffix: &str) -> PathBuf {
    let mut value = database.as_os_str().to_os_string();
    value.push(suffix);
    PathBuf::from(value)
}

#[derive(Debug)]
pub(super) struct RuntimeLease {
    paths: RuntimePaths,
    generation: RuntimeGeneration,
    _file: fs::File,
}

#[derive(Debug)]
enum ExistingRuntimeLease {
    Absent,
    Held,
    Acquired(fs::File),
}

impl ExistingRuntimeLease {
    fn acquire(paths: &RuntimePaths) -> Result<Self, SharedRuntimeError> {
        let mut options = fs::OpenOptions::new();
        options.read(true).write(true);
        let file = match options.open(&paths.lease) {
            Ok(file) => file,
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                ) =>
            {
                return Ok(Self::Absent);
            }
            Err(error) => return Err(error.into()),
        };
        validate_owner_only_file(&file.metadata()?, "runtime lease")?;
        match file.try_lock() {
            Ok(()) => Ok(Self::Acquired(file)),
            Err(TryLockError::WouldBlock) => Ok(Self::Held),
            Err(TryLockError::Error(error)) => Err(error.into()),
        }
    }
}

impl RuntimeLease {
    fn acquire(paths: &RuntimePaths) -> Result<Option<Self>, SharedRuntimeError> {
        let mut options = fs::OpenOptions::new();
        options.create(true).read(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options.open(&paths.lease)?;
        validate_owner_only_file(&file.metadata()?, "runtime lease")?;
        match file.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Ok(None),
            Err(TryLockError::Error(error)) => return Err(error.into()),
        }

        Self::claim_locked(paths, file).map(Some)
    }

    fn claim_locked(paths: &RuntimePaths, mut file: fs::File) -> Result<Self, SharedRuntimeError> {
        let generation = RuntimeGeneration::new();
        file.set_len(0)?;
        file.write_all(generation.to_text().as_bytes())?;
        file.sync_all()?;
        Ok(Self {
            paths: paths.clone(),
            generation,
            _file: file,
        })
    }
}

impl Drop for RuntimeLease {
    fn drop(&mut self) {
        let owns_lease = lease_generation(&self.paths.lease) == Some(self.generation);
        let owns_record = read_record(&self.paths.record)
            .ok()
            .flatten()
            .and_then(|record| RuntimeGeneration::parse(&record.generation).ok())
            == Some(self.generation);
        if owns_lease && owns_record {
            let _ = fs::remove_file(&self.paths.record);
        }
        let _ = self._file.unlock();
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RuntimeRecord {
    schema: u32,
    identity: String,
    generation: String,
    endpoint: String,
    token: String,
    process_id: u32,
}

impl RuntimeRecord {
    fn new(
        identity: &RuntimeIdentity,
        generation: RuntimeGeneration,
        endpoint: LoopbackEndpoint,
    ) -> Self {
        Self {
            schema: RUNTIME_SCHEMA,
            identity: identity.as_str().to_owned(),
            generation: generation.to_text(),
            endpoint: endpoint.to_text(),
            token: RuntimeSecret::generate().into_text(),
            process_id: std::process::id(),
        }
    }

    fn validate(
        &self,
        expected_identity: &RuntimeIdentity,
        active_generation: RuntimeGeneration,
    ) -> Result<ValidatedRuntimeRecord, SharedRuntimeError> {
        if self.schema != RUNTIME_SCHEMA {
            return Err(SharedRuntimeError::InvalidRecord(
                "runtime schema is unsupported".into(),
            ));
        }
        let identity = RuntimeIdentity::parse(self.identity.clone())?;
        if identity != *expected_identity {
            return Err(SharedRuntimeError::InvalidRecord(
                "runtime identity does not match the selected database".into(),
            ));
        }
        let generation = RuntimeGeneration::parse(&self.generation)?;
        if generation != active_generation {
            return Err(SharedRuntimeError::InvalidRecord(
                "runtime generation is stale".into(),
            ));
        }
        let token = RuntimeSecret::parse(self.token.clone())?;
        if self.process_id == 0 {
            return Err(SharedRuntimeError::InvalidRecord(
                "runtime process id is invalid".into(),
            ));
        }
        let endpoint = LoopbackEndpoint::parse(&self.endpoint)?;
        Ok(ValidatedRuntimeRecord {
            generation,
            endpoint,
            token,
        })
    }

    fn publish(&self, paths: &RuntimePaths) -> Result<(), SharedRuntimeError> {
        let temporary = sidecar(&paths.record, &format!(".{}.tmp", self.generation));
        let result = (|| {
            let mut file = secure_create_new(&temporary)?;
            serde_json::to_writer(&mut file, self)?;
            file.write_all(b"\n")?;
            file.sync_all()?;
            fs::rename(&temporary, &paths.record)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result
    }
}

#[derive(Debug)]
struct ValidatedRuntimeRecord {
    generation: RuntimeGeneration,
    endpoint: LoopbackEndpoint,
    token: RuntimeSecret,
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
) {
    let permits = Arc::new(Semaphore::new(MAX_RUNTIME_CONNECTIONS));
    loop {
        let accepted = listener.accept().await;
        let Ok((stream, peer)) = accepted else {
            return;
        };
        if !peer.ip().is_loopback() {
            continue;
        }
        let Ok(permit) = permits.clone().try_acquire_owned() else {
            continue;
        };
        let service = service.clone();
        let record = record.clone();
        tokio::spawn(async move {
            let _permit = permit;
            if let Err(error) = serve_authenticated_peer(stream, service, &record).await {
                eprintln!("surgeist-agent: rejected shared runtime connection: {error}");
            }
        });
    }
}

async fn serve_authenticated_peer(
    mut stream: TcpStream,
    service: CoordinationService,
    record: &RuntimeRecord,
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
    let (read, write) = stream.into_split();
    let read = BoundedLineReader::new(read, MAX_MCP_MESSAGE_BYTES);
    service
        .serve((read, write))
        .await
        .map_err(|error| SharedRuntimeError::Mcp(error.to_string()))?
        .waiting()
        .await
        .map(|_| ())
        .map_err(|error| SharedRuntimeError::Mcp(error.to_string()))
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

fn normalize_database_path(path: &Path) -> Result<PathBuf, SharedRuntimeError> {
    if path == Path::new(":memory:") {
        return Err(SharedRuntimeError::InvalidConfiguration(
            "shared plugin runtime requires a file-backed database".into(),
        ));
    }
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    match fs::symlink_metadata(&absolute) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() {
                return Err(SharedRuntimeError::InvalidConfiguration(
                    "database path must not be a symbolic link".into(),
                ));
            }
            if !metadata.is_file() {
                return Err(SharedRuntimeError::InvalidConfiguration(
                    "database path must identify a regular file".into(),
                ));
            }
            require_single_database_link(&absolute, &metadata)?;
            return absolute.canonicalize().map_err(Into::into);
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let parent = absolute.parent().ok_or_else(|| {
        SharedRuntimeError::InvalidConfiguration("database path has no parent directory".into())
    })?;
    fs::create_dir_all(parent)?;
    let canonical_parent = parent.canonicalize()?;
    let file_name = absolute.file_name().ok_or_else(|| {
        SharedRuntimeError::InvalidConfiguration("database path has no file name".into())
    })?;
    Ok(canonical_parent.join(file_name))
}

fn normalize_existing_database_path(path: &Path) -> Result<PathBuf, SharedRuntimeError> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    let parent = absolute.parent().ok_or_else(|| {
        SharedRuntimeError::InvalidConfiguration("database path has no parent directory".into())
    })?;
    let canonical_parent = parent.canonicalize()?;
    let file_name = absolute.file_name().ok_or_else(|| {
        SharedRuntimeError::InvalidConfiguration("database path has no file name".into())
    })?;
    Ok(canonical_parent.join(file_name))
}

#[cfg(unix)]
fn require_single_database_link(
    _path: &Path,
    metadata: &fs::Metadata,
) -> Result<(), SharedRuntimeError> {
    use std::os::unix::fs::MetadataExt;

    if metadata.nlink() != 1 {
        return Err(SharedRuntimeError::InvalidConfiguration(
            "database file must not have hard-link aliases".into(),
        ));
    }
    Ok(())
}

#[cfg(windows)]
fn require_single_database_link(
    path: &Path,
    _metadata: &fs::Metadata,
) -> Result<(), SharedRuntimeError> {
    let file = fs::File::open(path)?;
    let information = winapi_util::file::information(&file)?;
    if information.number_of_links() != 1 {
        return Err(SharedRuntimeError::InvalidConfiguration(
            "database file must not have hard-link aliases".into(),
        ));
    }
    Ok(())
}

#[cfg(not(any(unix, windows)))]
fn require_single_database_link(
    _path: &Path,
    _metadata: &fs::Metadata,
) -> Result<(), SharedRuntimeError> {
    Err(SharedRuntimeError::InvalidConfiguration(
        "database file alias validation is unsupported on this platform".into(),
    ))
}

fn read_record(path: &Path) -> Result<Option<RuntimeRecord>, SharedRuntimeError> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    if metadata.len() > MAX_RECORD_BYTES {
        return Err(SharedRuntimeError::InvalidRecord(
            "runtime record is not a bounded regular file".into(),
        ));
    }
    validate_owner_only_file(&metadata, "runtime record")?;
    let bytes = fs::read(path)?;
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|error| SharedRuntimeError::InvalidRecord(error.to_string()))
}

fn validate_owner_only_file(
    metadata: &fs::Metadata,
    label: &str,
) -> Result<(), SharedRuntimeError> {
    if !metadata.is_file() {
        return Err(SharedRuntimeError::InvalidRecord(format!(
            "{label} is not a regular file"
        )));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err(SharedRuntimeError::InvalidRecord(format!(
                "{label} is not owner-only"
            )));
        }
    }
    Ok(())
}

fn lease_generation(path: &Path) -> Option<RuntimeGeneration> {
    let value = fs::read_to_string(path).ok()?;
    RuntimeGeneration::parse(&value).ok()
}

fn remove_if_exists(path: &Path) -> Result<(), io::Error> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn secure_create_new(path: &Path) -> Result<fs::File, io::Error> {
    let mut options = fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

#[derive(Debug)]
pub(super) enum SharedRuntimeError {
    InvalidConfiguration(String),
    InvalidRecord(String),
    DatabaseFamily(Box<DatabaseFamilyDiagnostic>),
    Unavailable(String),
    Handshake(String),
    Mcp(String),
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

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use tokio::io::{AsyncBufReadExt, BufReader, duplex};

    fn test_config(root: &Path) -> CoordinationRuntimeConfig {
        CoordinationRuntimeConfig {
            database_path: root.join("coordination.db"),
            dashboard_address: SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
        }
    }

    fn temporary_root(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!("surgeist-{label}-{}", Uuid::now_v7()))
    }

    #[tokio::test]
    async fn seventeen_concurrent_starts_elect_one_database_owner() {
        let root = temporary_root("shared-runtime-race");
        fs::create_dir(&root).expect("runtime root");
        let config = test_config(&root);
        let mut starts = Vec::new();
        for _ in 0..17 {
            starts.push(tokio::spawn(RuntimeRole::elect(config.clone())));
        }
        let mut runtimes = Vec::new();
        for start in starts {
            runtimes.push(
                start
                    .await
                    .expect("startup join")
                    .expect("shared runtime startup"),
            );
        }
        assert_eq!(
            runtimes
                .iter()
                .filter(|runtime| runtime.is_leader())
                .count(),
            1
        );
        drop(runtimes);
        fs::remove_dir_all(root).expect("runtime cleanup");
    }

    #[tokio::test]
    async fn p04_c01_t02_live_initialization_defers_transient_family_but_unowned_zero_length_rejects()
     {
        let live_root = temporary_root("p04-t02-live-initialization");
        fs::create_dir(&live_root).expect("live initialization root");
        let live_config = test_config(&live_root);
        let live_database =
            normalize_database_path(&live_config.database_path).expect("live database path");
        let live_paths = RuntimePaths::for_database(&live_database);
        let lease = RuntimeLease::acquire(&live_paths)
            .expect("live runtime lease")
            .expect("uncontended live runtime lease");
        fs::write(&live_database, []).expect("leader-owned transient primary");
        assert_eq!(
            lease_generation(&live_paths.lease),
            Some(lease.generation),
            "transient primary must have an observable live owner"
        );
        assert!(
            read_record(&live_paths.record)
                .expect("transient runtime record read")
                .is_none(),
            "leader must not publish before initialization completes"
        );

        let election = RuntimeRole::elect(live_config.clone());
        let observed = timeout(DISCOVERY_INTERVAL.saturating_mul(2), election).await;
        assert!(
            observed.is_err(),
            "live initialization returned from a transient family snapshot: {observed:?}"
        );
        assert_eq!(
            lease_generation(&live_paths.lease),
            Some(lease.generation),
            "follower displaced the live initializer"
        );
        assert_eq!(
            fs::metadata(&live_database)
                .expect("transient primary metadata")
                .len(),
            0
        );
        drop(lease);
        let unlocked_lease = fs::read(&live_paths.lease).expect("unlocked lease bytes");
        let error = RuntimeRole::elect(live_config)
            .await
            .expect_err("unowned zero-length family must be rejected");
        assert!(
            matches!(error, SharedRuntimeError::DatabaseFamily(_)),
            "unexpected unowned zero-length error: {error}"
        );
        assert!(
            error
                .to_string()
                .contains(r#""database_state":"zero_length""#),
            "unowned zero-length diagnostic changed: {error}"
        );
        assert_eq!(
            fs::read(&live_paths.lease).expect("preserved unlocked lease bytes"),
            unlocked_lease,
            "authoritative rejection rewrote the unlocked lease"
        );
        assert!(!live_paths.record.exists());
        assert_eq!(
            fs::metadata(&live_database)
                .expect("unowned transient primary metadata")
                .len(),
            0
        );
        fs::remove_dir_all(live_root).expect("live initialization cleanup");
    }

    #[tokio::test]
    async fn stale_generation_is_replaced_by_one_new_leader() {
        let root = temporary_root("shared-runtime-stale");
        fs::create_dir(&root).expect("runtime root");
        let config = test_config(&root);
        let database = normalize_database_path(&config.database_path).expect("database path");
        let paths = RuntimePaths::for_database(&database);
        let generation = RuntimeGeneration::new();
        let mut lease = secure_create_new(&paths.lease).expect("stale lease");
        lease
            .write_all(generation.to_text().as_bytes())
            .expect("stale lease generation");
        drop(lease);
        let identity = RuntimeIdentity::for_database(&database);
        let stale = RuntimeRecord::new(
            &identity,
            generation,
            LoopbackEndpoint::from_bound(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 9))
                .expect("stale endpoint"),
        );
        fs::write(
            &paths.record,
            serde_json::to_vec(&stale).expect("stale record"),
        )
        .expect("stale record write");

        let runtime = RuntimeRole::elect(config)
            .await
            .expect("replacement runtime");
        assert!(runtime.is_leader());
        drop(runtime);
        fs::remove_dir_all(root).expect("runtime cleanup");
    }

    #[test]
    fn lease_cleanup_preserves_a_record_owned_by_another_generation() {
        let root = temporary_root("shared-runtime-owned-cleanup");
        fs::create_dir(&root).expect("runtime root");
        let config = test_config(&root);
        let database = normalize_database_path(&config.database_path).expect("database path");
        let paths = RuntimePaths::for_database(&database);
        let lease = RuntimeLease::acquire(&paths)
            .expect("runtime lease")
            .expect("uncontended runtime lease");
        let identity = RuntimeIdentity::for_database(&database);
        let replacement = RuntimeRecord::new(
            &identity,
            RuntimeGeneration::new(),
            LoopbackEndpoint::from_bound(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 4321))
                .expect("replacement endpoint"),
        );
        replacement.publish(&paths).expect("replacement record");

        drop(lease);

        let preserved = read_record(&paths.record)
            .expect("runtime record read")
            .expect("preserved replacement record");
        assert_eq!(preserved.generation, replacement.generation);
        fs::remove_dir_all(root).expect("runtime cleanup");
    }

    #[tokio::test]
    async fn p04_c01_t02_failed_leader_initialization_releases_its_owned_record_and_lease_before_returning()
     {
        let root = temporary_root("shared-runtime-rollback");
        fs::create_dir(&root).expect("runtime root");
        let database = root.join("database-is-a-directory");
        fs::create_dir(&database).expect("invalid database directory");
        let paths = RuntimePaths::for_database(&database);
        let lease = RuntimeLease::acquire(&paths)
            .expect("runtime lease")
            .expect("uncontended runtime lease");
        let retained_descriptor = lease
            ._file
            .try_clone()
            .expect("retained runtime lease descriptor");
        let identity = RuntimeIdentity::for_database(&database);
        let config = CoordinationRuntimeConfig {
            database_path: database,
            dashboard_address: SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
        };

        LeaderRuntime::open(config, identity, lease)
            .await
            .expect_err("invalid database must roll back leader initialization");

        assert!(
            read_record(&paths.record)
                .expect("runtime record read")
                .is_none()
        );
        let replacement = RuntimeLease::acquire(&paths)
            .expect("replacement runtime lease")
            .expect("released runtime lease");
        drop(replacement);
        drop(retained_descriptor);
        fs::remove_dir_all(root).expect("runtime cleanup");
    }

    #[tokio::test]
    async fn failed_authentication_cannot_displace_a_live_leader() {
        let root = temporary_root("shared-runtime-live-lock");
        fs::create_dir(&root).expect("runtime root");
        let config = test_config(&root);
        let database = normalize_database_path(&config.database_path).expect("database path");
        let paths = RuntimePaths::for_database(&database);
        let runtime = RuntimeRole::elect(config)
            .await
            .expect("shared runtime leader");
        assert!(runtime.is_leader());

        let mut record = read_record(&paths.record)
            .expect("runtime record read")
            .expect("runtime record");
        let generation = record.generation.clone();
        record.token = "0".repeat(64);
        fs::write(
            &paths.record,
            serde_json::to_vec(&record).expect("invalid runtime record"),
        )
        .expect("invalid runtime record write");

        assert!(
            connect_to_published_leader(&paths, &RuntimeIdentity::for_database(&database))
                .await
                .expect("failed authentication")
                .is_none()
        );
        assert!(
            RuntimeLease::acquire(&paths)
                .expect("contended lease")
                .is_none()
        );
        assert_eq!(
            lease_generation(&paths.lease),
            RuntimeGeneration::parse(&generation).ok()
        );

        drop(runtime);
        fs::remove_dir_all(root).expect("runtime cleanup");
    }

    #[tokio::test]
    async fn invalid_and_oversized_handshakes_close_before_rmcp() {
        let root = temporary_root("shared-runtime-handshake");
        fs::create_dir(&root).expect("runtime root");
        let config = test_config(&root);
        let database = normalize_database_path(&config.database_path).expect("database path");
        let paths = RuntimePaths::for_database(&database);
        let runtime = RuntimeRole::elect(config)
            .await
            .expect("shared runtime leader");
        assert!(runtime.is_leader());
        let record = read_record(&paths.record)
            .expect("runtime record read")
            .expect("runtime record");
        let validated = record
            .validate(
                &RuntimeIdentity::for_database(&database),
                lease_generation(&paths.lease).expect("active generation"),
            )
            .expect("validated runtime record");

        let wrong_generation = Uuid::now_v7();
        let requests = [
            b"not-the-runtime-protocol\n".to_vec(),
            format!(
                "{RUNTIME_PROTOCOL} {} {wrong_generation} {}\n",
                RUNTIME_SCHEMA, record.token
            )
            .into_bytes(),
            format!(
                "{RUNTIME_PROTOCOL} {} {} {}\n",
                RUNTIME_SCHEMA,
                record.generation,
                "0".repeat(64)
            )
            .into_bytes(),
            vec![b'x'; MAX_HANDSHAKE_BYTES + 1],
        ];
        for request in requests {
            let mut stream = TcpStream::connect(validated.endpoint.address())
                .await
                .expect("rejected connection");
            stream
                .write_all(&request)
                .await
                .expect("rejected handshake write");
            let mut byte = [0_u8; 1];
            let read = timeout(HANDSHAKE_TIMEOUT, stream.read(&mut byte))
                .await
                .expect("rejected connection close");
            match read {
                Ok(0) => {}
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::ConnectionAborted | io::ErrorKind::ConnectionReset
                    ) => {}
                Ok(count) => panic!("rejected handshake returned {count} bytes"),
                Err(error) => panic!("rejected handshake returned unexpected error: {error}"),
            }
        }

        drop(runtime);
        fs::remove_dir_all(root).expect("runtime cleanup");
    }

    #[tokio::test]
    async fn admitted_session_survives_an_overflow_connection() {
        let root = temporary_root("shared-runtime-admission");
        fs::create_dir(&root).expect("runtime root");
        let config = test_config(&root);
        let database = normalize_database_path(&config.database_path).expect("database path");
        let paths = RuntimePaths::for_database(&database);
        let runtime = RuntimeRole::elect(config)
            .await
            .expect("shared runtime leader");
        let record = read_record(&paths.record)
            .expect("runtime record read")
            .expect("runtime record");
        let validated = record
            .validate(
                &RuntimeIdentity::for_database(&database),
                lease_generation(&paths.lease).expect("active generation"),
            )
            .expect("validated runtime record");
        let endpoint = validated.endpoint.address();
        let admitted = TcpStream::connect(endpoint)
            .await
            .expect("admitted connection");
        let admitted = authenticate_follower(admitted, &validated)
            .await
            .expect("admitted authentication");

        let mut held = Vec::with_capacity(MAX_RUNTIME_CONNECTIONS - 1);
        for _ in 1..MAX_RUNTIME_CONNECTIONS {
            held.push(
                TcpStream::connect(endpoint)
                    .await
                    .expect("held unauthenticated connection"),
            );
        }
        sleep(Duration::from_millis(100)).await;

        let mut overflow = TcpStream::connect(endpoint)
            .await
            .expect("overflow connection");
        let _ = overflow.write_all(b"x").await;
        let mut byte = [0_u8; 1];
        let closed = timeout(Duration::from_secs(1), overflow.read(&mut byte))
            .await
            .expect("overflow connection decision");
        assert!(
            matches!(closed, Ok(0))
                || matches!(
                    closed,
                    Err(ref error)
                        if matches!(
                            error.kind(),
                            io::ErrorKind::ConnectionAborted
                                | io::ErrorKind::ConnectionReset
                                | io::ErrorKind::BrokenPipe
                        )
                ),
            "overflow connection was not rejected: {closed:?}"
        );

        let (read, mut write) = admitted.into_split();
        write
            .write_all(
                br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"admission-test","version":"1.0.0"}}}
"#,
            )
            .await
            .expect("initialize admitted session");
        let mut response = String::new();
        let mut reader = BufReader::new(read);
        timeout(Duration::from_secs(1), reader.read_line(&mut response))
            .await
            .expect("admitted session response deadline")
            .expect("admitted session response");
        let response: serde_json::Value =
            serde_json::from_str(&response).expect("admitted JSON-RPC response");
        assert_eq!(
            response
                .pointer("/result/protocolVersion")
                .and_then(serde_json::Value::as_str),
            Some("2025-06-18")
        );

        drop(held);
        drop(runtime);
        fs::remove_dir_all(root).expect("runtime cleanup");
    }

    #[tokio::test]
    async fn authenticated_mcp_input_is_line_bounded() {
        let (mut writer, reader) = duplex(64);
        writer
            .write_all(b"12345")
            .await
            .expect("oversized input write");
        writer.shutdown().await.expect("oversized input shutdown");

        let mut bounded = BoundedLineReader::new(reader, 4);
        let mut received = Vec::new();
        let error = bounded
            .read_to_end(&mut received)
            .await
            .expect_err("oversized MCP line");

        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(received.is_empty());
    }

    #[tokio::test]
    async fn authenticated_mcp_input_resets_its_bound_per_line() {
        let (mut writer, reader) = duplex(64);
        writer
            .write_all(b"1234\n5678\n")
            .await
            .expect("bounded input write");
        writer.shutdown().await.expect("bounded input shutdown");

        let mut bounded = BoundedLineReader::new(reader, 4);
        let mut received = Vec::new();
        bounded
            .read_to_end(&mut received)
            .await
            .expect("bounded MCP lines");

        assert_eq!(received, b"1234\n5678\n");
    }

    #[test]
    fn hard_link_database_aliases_are_rejected_before_election() {
        let root = temporary_root("shared-runtime-alias");
        fs::create_dir(&root).expect("runtime root");
        let database = root.join("coordination.db");
        fs::write(&database, []).expect("database file");
        let hard_alias = root.join("hard.db");
        fs::hard_link(&database, &hard_alias).expect("hard alias");
        assert!(matches!(
            normalize_database_path(&database),
            Err(SharedRuntimeError::InvalidConfiguration(message))
                if message.contains("hard-link aliases")
        ));
        assert!(matches!(
            normalize_database_path(&hard_alias),
            Err(SharedRuntimeError::InvalidConfiguration(message))
                if message.contains("hard-link aliases")
        ));

        fs::remove_dir_all(root).expect("runtime cleanup");
    }

    #[cfg(unix)]
    #[test]
    fn symbolic_database_alias_is_rejected_before_election() {
        use std::os::unix::fs::symlink;

        let root = temporary_root("shared-runtime-symbolic-alias");
        fs::create_dir(&root).expect("runtime root");
        let database = root.join("coordination.db");
        fs::write(&database, []).expect("database file");
        let alias = root.join("symbolic.db");
        symlink(&database, &alias).expect("symbolic alias");

        assert!(matches!(
            normalize_database_path(&alias),
            Err(SharedRuntimeError::InvalidConfiguration(message))
                if message.contains("symbolic link")
        ));

        fs::remove_dir_all(root).expect("runtime cleanup");
    }

    #[test]
    fn runtime_record_rejects_untrusted_fields_and_stale_generations() {
        let identity = RuntimeIdentity::for_database(Path::new("/canonical/database"));
        let generation = RuntimeGeneration::new();
        let mut record = RuntimeRecord::new(
            &identity,
            generation,
            LoopbackEndpoint::from_bound("127.0.0.1:4321".parse().expect("endpoint"))
                .expect("loopback endpoint"),
        );
        assert!(record.validate(&identity, generation).is_ok());

        record.schema += 1;
        assert!(record.validate(&identity, generation).is_err());
        record.schema = RUNTIME_SCHEMA;
        record.identity = "0".repeat(64);
        assert!(record.validate(&identity, generation).is_err());
        record.identity = identity.as_str().to_owned();
        record.generation = "not-a-generation".into();
        assert!(record.validate(&identity, generation).is_err());
        let unsupported_generation = RuntimeGeneration(Uuid::nil());
        record.generation = unsupported_generation.to_text();
        assert!(record.validate(&identity, unsupported_generation).is_err());
        record.generation = generation.to_text();
        assert!(
            record
                .validate(&identity, RuntimeGeneration::new())
                .is_err()
        );
        record.endpoint = "0.0.0.0:4321".into();
        assert!(record.validate(&identity, generation).is_err());
        record.endpoint = "127.0.0.1:4321".into();
        record.token = "short".into();
        assert!(record.validate(&identity, generation).is_err());
        record.token = "A".repeat(64);
        assert!(record.validate(&identity, generation).is_err());
        record.token = "0".repeat(64);
        record.process_id = 0;
        assert!(record.validate(&identity, generation).is_err());
        record.process_id = 1;
        let mut value = serde_json::to_value(record).expect("runtime record JSON");
        value
            .as_object_mut()
            .expect("runtime record object")
            .insert("unknown".into(), serde_json::json!(true));
        assert!(serde_json::from_value::<RuntimeRecord>(value).is_err());
    }
}
