use std::{
    env,
    error::Error,
    fmt,
    future::{Future, pending},
    io::{BufRead, BufReader, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use pisct_runtime::{
    AuthorityPath, ErrorKind, Host, HostFactory, LeaderContext, Phase, Role, Runtime,
    RuntimeConfig, RuntimeLimits, ServeError, ServeExit, Session, ShutdownReason,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const HELPER_GUARD: &str = "PISCT_RUNTIME_FAILURE_HELPER";
const CONTROL_ADDRESS: &str = "PISCT_RUNTIME_FAILURE_CONTROL";
const AUTHORITY_PATH: &str = "PISCT_RUNTIME_FAILURE_AUTHORITY";
const FAILURE_MODE: &str = "PISCT_RUNTIME_FAILURE_MODE";
const FRAME_LEN: usize = 42;
const CONTROL_DEADLINE: Duration = Duration::from_secs(5);

#[test]
fn retained_failure_ownership_is_process_scoped() {
    if env::var_os(HELPER_GUARD).is_some() {
        return;
    }

    for mode in FailureMode::ALL {
        prove_retained_failure(mode);
    }
}

#[test]
#[ignore = "spawned by retained_failure_ownership_is_process_scoped"]
fn failure_process_helper() {
    if env::var_os(HELPER_GUARD).is_none() {
        return;
    }
    if let Err(error) = helper_main() {
        panic!("failure-ownership helper failed: {error}");
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FailureMode {
    FactoryConstructionPanic,
    FactoryPollPanic,
    FactoryCancellationTimeout,
    DirectSessionPanic,
    PeerObserverPanic,
    ShutdownError,
    ShutdownConstructionPanic,
    ShutdownPollPanic,
    ShutdownTimeout,
}

impl FailureMode {
    const ALL: [Self; 9] = [
        Self::FactoryConstructionPanic,
        Self::FactoryPollPanic,
        Self::FactoryCancellationTimeout,
        Self::DirectSessionPanic,
        Self::PeerObserverPanic,
        Self::ShutdownError,
        Self::ShutdownConstructionPanic,
        Self::ShutdownPollPanic,
        Self::ShutdownTimeout,
    ];

    const fn name(self) -> &'static str {
        match self {
            Self::FactoryConstructionPanic => "factory-construction-panic",
            Self::FactoryPollPanic => "factory-poll-panic",
            Self::FactoryCancellationTimeout => "factory-cancellation-timeout",
            Self::DirectSessionPanic => "direct-session-panic",
            Self::PeerObserverPanic => "peer-observer-panic",
            Self::ShutdownError => "shutdown-error",
            Self::ShutdownConstructionPanic => "shutdown-construction-panic",
            Self::ShutdownPollPanic => "shutdown-poll-panic",
            Self::ShutdownTimeout => "shutdown-timeout",
        }
    }

    const fn expected(self) -> (ErrorKind, Phase) {
        match self {
            Self::FactoryConstructionPanic | Self::FactoryPollPanic => {
                (ErrorKind::Panic, Phase::HostOpen)
            }
            Self::FactoryCancellationTimeout => (ErrorKind::Timeout, Phase::HostOpen),
            Self::DirectSessionPanic | Self::PeerObserverPanic => {
                (ErrorKind::Panic, Phase::Session)
            }
            Self::ShutdownError => (ErrorKind::Host, Phase::Shutdown),
            Self::ShutdownConstructionPanic | Self::ShutdownPollPanic => {
                (ErrorKind::Panic, Phase::Shutdown)
            }
            Self::ShutdownTimeout => (ErrorKind::Timeout, Phase::Shutdown),
        }
    }

    fn parse(value: &str) -> Result<Self, Box<dyn Error>> {
        Self::ALL
            .into_iter()
            .find(|mode| mode.name() == value)
            .ok_or_else(|| format!("unknown failure mode {value:?}").into())
    }
}

fn prove_retained_failure(mode: FailureMode) {
    let root = secure_tempdir();
    let authority_path = root.path().join(mode.name());
    let authority = AuthorityPath::new(&authority_path).expect("failure authority");
    let mut child = FailureChild::spawn(mode, &authority_path);
    child.expect_event("READY", mode, None);
    child.expect_event("RETAINED", mode, Some(mode.expected()));
    assert!(
        child.is_running(),
        "{} helper exited after failure",
        mode.name()
    );

    run_async(assert_contender_is_blocked(authority.clone()));
    assert!(
        child.is_running(),
        "{} helper exited while its retained authority was contested",
        mode.name()
    );

    let status = child.kill_and_wait();
    assert!(
        !status.success(),
        "{} helper was not terminated abruptly",
        mode.name()
    );
    run_async(assert_fresh_replacement(authority));
}

struct FailureChild {
    child: Option<Child>,
    control: Option<BufReader<TcpStream>>,
}

impl FailureChild {
    fn spawn(mode: FailureMode, authority: &Path) -> Self {
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
            .expect("failure helper control listener");
        let address = listener.local_addr().expect("control listener address");
        let executable = env::current_exe().expect("integration-test executable");
        let child = Command::new(executable)
            .args([
                "--ignored",
                "--exact",
                "failure_process_helper",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(HELPER_GUARD, "1")
            .env(CONTROL_ADDRESS, address.to_string())
            .env(AUTHORITY_PATH, authority.as_os_str())
            .env(FAILURE_MODE, mode.name())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn failure helper");
        let (control, peer) = listener
            .accept()
            .expect("failure helper control connection");
        assert!(peer.ip().is_loopback(), "control peer must be loopback");
        control
            .set_read_timeout(Some(CONTROL_DEADLINE))
            .expect("control read deadline");
        Self {
            child: Some(child),
            control: Some(BufReader::new(control)),
        }
    }

    fn expect_event(
        &mut self,
        expected_kind: &str,
        mode: FailureMode,
        expected_error: Option<(ErrorKind, Phase)>,
    ) {
        let mut line = String::new();
        let bytes = self
            .control
            .as_mut()
            .expect("live helper control")
            .read_line(&mut line)
            .unwrap_or_else(|error| {
                panic!(
                    "{} helper did not report {expected_kind}: {error}",
                    mode.name()
                )
            });
        assert_ne!(
            bytes,
            0,
            "{} helper closed before {expected_kind}",
            mode.name()
        );
        let mut fields = line.split_ascii_whitespace();
        assert_eq!(fields.next(), Some(expected_kind));
        assert_eq!(fields.next(), Some(mode.name()));
        if let Some((kind, phase)) = expected_error {
            assert_eq!(fields.next(), Some(error_kind_name(kind)));
            assert_eq!(fields.next(), Some(phase_name(phase)));
        }
        assert!(fields.next().is_none(), "unexpected helper event: {line:?}");
    }

    fn is_running(&mut self) -> bool {
        self.child
            .as_mut()
            .expect("helper child handle")
            .try_wait()
            .expect("inspect failure helper")
            .is_none()
    }

    fn kill_and_wait(&mut self) -> ExitStatus {
        let child = self.child.as_mut().expect("helper child handle");
        if child
            .try_wait()
            .expect("inspect helper before kill")
            .is_none()
        {
            child.kill().expect("kill retained failure helper");
        }
        let status = self
            .child
            .take()
            .expect("helper child handle")
            .wait()
            .expect("reap retained failure helper");
        drop(self.control.take());
        status
    }
}

impl Drop for FailureChild {
    fn drop(&mut self) {
        if let Some(child) = self.child.as_mut() {
            if child.try_wait().ok().flatten().is_none() {
                let _ = child.kill();
            }
            let _ = child.wait();
        }
        self.child = None;
        drop(self.control.take());
    }
}

async fn assert_contender_is_blocked(authority: AuthorityPath) {
    let opens = Arc::new(AtomicUsize::new(0));
    let error = Runtime::new(
        RuntimeConfig::new(authority).with_limits(contender_limits()),
        CompleteFactory {
            opens: Arc::clone(&opens),
        },
    )
    .serve_io(tokio::io::empty(), tokio::io::sink())
    .await
    .expect_err("retained authority must block a contender");
    assert_eq!(error.kind(), ErrorKind::Unavailable);
    assert_eq!(error.phase(), Phase::Election);
    assert_eq!(opens.load(Ordering::SeqCst), 0);
}

async fn assert_fresh_replacement(authority: AuthorityPath) {
    let record = sidecar(authority.as_path(), ".runtime.json");
    let opens = Arc::new(AtomicUsize::new(0));
    let exit = Runtime::new(
        RuntimeConfig::new(authority).with_limits(replacement_limits()),
        CompleteFactory {
            opens: Arc::clone(&opens),
        },
    )
    .serve_io(tokio::io::empty(), tokio::io::sink())
    .await
    .expect("fresh process replaces an abruptly lost owner");
    assert!(exit.is_session_completed());
    assert_eq!(exit.role(), Some(Role::Leader));
    assert_eq!(opens.load(Ordering::SeqCst), 1);
    assert!(!record.exists(), "replacement left a discovery record");
}

fn helper_main() -> Result<(), Box<dyn Error>> {
    let control: SocketAddr = required_env(CONTROL_ADDRESS)?.parse()?;
    let authority = PathBuf::from(env::var_os(AUTHORITY_PATH).ok_or("missing authority path")?);
    let mode = FailureMode::parse(&required_env(FAILURE_MODE)?)?;
    let mut control = TcpStream::connect(control)?;
    control.set_nodelay(true)?;
    writeln!(control, "READY {}", mode.name())?;
    control.flush()?;

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let result = runtime.block_on(run_failure(mode, authority));
    let error = result.expect_err("failure mode unexpectedly completed successfully");
    writeln!(
        control,
        "RETAINED {} {} {}",
        mode.name(),
        error_kind_name(error.kind()),
        phase_name(error.phase())
    )?;
    control.flush()?;
    loop {
        std::thread::park();
    }
}

async fn run_failure(mode: FailureMode, authority: PathBuf) -> Result<ServeExit, ServeError> {
    let authority = AuthorityPath::new(authority).expect("helper authority");
    let started = Arc::new(AtomicUsize::new(0));
    let sessions = Arc::new(AtomicUsize::new(0));
    let runtime = Runtime::new(
        RuntimeConfig::new(authority.clone()).with_limits(failure_limits()),
        FailureFactory {
            mode,
            started: Arc::clone(&started),
            sessions: Arc::clone(&sessions),
        },
    );

    match mode {
        FailureMode::FactoryCancellationTimeout => {
            let shutdown = runtime.shutdown();
            let serving = tokio::spawn(runtime.serve_io(tokio::io::empty(), tokio::io::sink()));
            wait_for_counter(&started, 1).await;
            shutdown.request();
            serving.await.expect("failure helper supervisor task")
        }
        FailureMode::PeerObserverPanic => {
            let record = sidecar(authority.as_path(), ".runtime.json");
            let (application, _direct_peer) = tokio::io::duplex(64);
            let (reader, writer) = tokio::io::split(application);
            let serving = tokio::spawn(runtime.serve_io(reader, writer));
            wait_for_counter(&sessions, 1).await;
            let published = read_record(&record).await;
            let mut peer = tokio::net::TcpStream::connect(published.endpoint)
                .await
                .expect("observer-panic peer connection");
            peer.write_all(&request_frame(&published.generation))
                .await
                .expect("observer-panic authentication request");
            let mut acknowledgement = [0_u8; FRAME_LEN];
            tokio::time::timeout(CONTROL_DEADLINE, peer.read_exact(&mut acknowledgement))
                .await
                .expect("observer-panic authentication deadline")
                .expect("observer-panic authentication acknowledgement");
            assert_eq!(&acknowledgement[..8], b"PISCTACK");
            serving.await.expect("failure helper supervisor task")
        }
        _ => {
            runtime
                .serve_io(tokio::io::empty(), tokio::io::sink())
                .await
        }
    }
}

struct FailureFactory {
    mode: FailureMode,
    started: Arc<AtomicUsize>,
    sessions: Arc<AtomicUsize>,
}

struct FailureHost {
    mode: FailureMode,
    sessions: Arc<AtomicUsize>,
}

impl HostFactory for FailureFactory {
    type Host = FailureHost;
    type Error = TestError;

    fn open(
        self,
        _context: LeaderContext,
    ) -> impl Future<Output = Result<Self::Host, Self::Error>> + Send + 'static {
        assert_ne!(
            self.mode,
            FailureMode::FactoryConstructionPanic,
            "factory construction panic"
        );
        async move {
            self.started.fetch_add(1, Ordering::SeqCst);
            match self.mode {
                FailureMode::FactoryPollPanic => panic!("factory poll panic"),
                FailureMode::FactoryCancellationTimeout => pending().await,
                _ => Ok(FailureHost {
                    mode: self.mode,
                    sessions: self.sessions,
                }),
            }
        }
    }
}

impl Host for FailureHost {
    type Error = TestError;

    fn serve_session(
        &self,
        session: Session,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send + '_ {
        let mode = self.mode;
        let ordinal = self.sessions.fetch_add(1, Ordering::SeqCst);
        async move {
            match mode {
                FailureMode::DirectSessionPanic => panic!("direct session panic"),
                FailureMode::PeerObserverPanic if ordinal == 0 => {
                    let (_, _, cancellation) = session.into_parts();
                    cancellation.cancelled().await;
                    Ok(())
                }
                FailureMode::PeerObserverPanic => Err(TestError("peer session failed")),
                _ => Ok(()),
            }
        }
    }

    fn observe_peer_failure(&self, _error: Self::Error) {
        if self.mode == FailureMode::PeerObserverPanic {
            panic!("peer failure observer panic");
        }
    }

    fn shutdown(
        &mut self,
        _reason: ShutdownReason,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send + 'static {
        assert_ne!(
            self.mode,
            FailureMode::ShutdownConstructionPanic,
            "shutdown construction panic"
        );
        let mode = self.mode;
        async move {
            match mode {
                FailureMode::ShutdownError => Err(TestError("shutdown failed")),
                FailureMode::ShutdownPollPanic => panic!("shutdown poll panic"),
                FailureMode::ShutdownTimeout => pending().await,
                _ => Ok(()),
            }
        }
    }
}

#[derive(Debug)]
struct TestError(&'static str);

impl fmt::Display for TestError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.0)
    }
}

impl Error for TestError {}

struct CompleteFactory {
    opens: Arc<AtomicUsize>,
}

struct CompleteHost;

impl HostFactory for CompleteFactory {
    type Host = CompleteHost;
    type Error = TestError;

    fn open(
        self,
        _context: LeaderContext,
    ) -> impl Future<Output = Result<Self::Host, Self::Error>> + Send + 'static {
        self.opens.fetch_add(1, Ordering::SeqCst);
        std::future::ready(Ok(CompleteHost))
    }
}

impl Host for CompleteHost {
    type Error = TestError;

    fn serve_session(
        &self,
        _session: Session,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send + '_ {
        std::future::ready(Ok(()))
    }

    fn observe_peer_failure(&self, _error: Self::Error) {}

    fn shutdown(
        &mut self,
        _reason: ShutdownReason,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send + 'static {
        std::future::ready(Ok(()))
    }
}

struct PublishedRecord {
    endpoint: SocketAddr,
    generation: [u8; 32],
}

async fn read_record(path: &Path) -> PublishedRecord {
    tokio::time::timeout(CONTROL_DEADLINE, async {
        loop {
            match std::fs::read(path) {
                Ok(bytes) => {
                    let value: serde_json::Value =
                        serde_json::from_slice(&bytes).expect("published record JSON");
                    return PublishedRecord {
                        endpoint: value["endpoint"]
                            .as_str()
                            .expect("published endpoint")
                            .parse()
                            .expect("canonical endpoint"),
                        generation: decode_generation(
                            value["generation"].as_str().expect("published generation"),
                        ),
                    };
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    tokio::task::yield_now().await;
                }
                Err(error) => panic!("read published record: {error}"),
            }
        }
    })
    .await
    .expect("published record deadline")
}

fn request_frame(generation: &[u8; 32]) -> [u8; FRAME_LEN] {
    let mut frame = [0_u8; FRAME_LEN];
    frame[..8].copy_from_slice(b"PISCTREQ");
    frame[8..10].copy_from_slice(&1_u16.to_be_bytes());
    frame[10..].copy_from_slice(generation);
    frame
}

fn decode_generation(value: &str) -> [u8; 32] {
    assert_eq!(value.len(), 64, "generation text length");
    let mut bytes = [0_u8; 32];
    for (index, pair) in value.as_bytes().chunks_exact(2).enumerate() {
        bytes[index] =
            u8::from_str_radix(std::str::from_utf8(pair).expect("generation hex pair"), 16)
                .expect("generation lowercase hex");
    }
    bytes
}

async fn wait_for_counter(counter: &AtomicUsize, expected: usize) {
    tokio::time::timeout(CONTROL_DEADLINE, async {
        while counter.load(Ordering::SeqCst) != expected {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("failure helper state deadline");
}

fn failure_limits() -> RuntimeLimits {
    RuntimeLimits::new(
        Duration::from_millis(500),
        Duration::from_millis(5),
        Duration::from_millis(50),
        Duration::from_millis(50),
        Duration::from_millis(30),
        Duration::from_millis(80),
        2,
    )
    .expect("failure-mode runtime limits")
}

fn contender_limits() -> RuntimeLimits {
    RuntimeLimits::new(
        Duration::from_millis(120),
        Duration::from_millis(5),
        Duration::from_millis(20),
        Duration::from_millis(20),
        Duration::from_millis(20),
        Duration::from_millis(50),
        1,
    )
    .expect("contender runtime limits")
}

fn replacement_limits() -> RuntimeLimits {
    RuntimeLimits::new(
        Duration::from_millis(500),
        Duration::from_millis(5),
        Duration::from_millis(50),
        Duration::from_millis(50),
        Duration::from_millis(20),
        Duration::from_millis(50),
        1,
    )
    .expect("replacement runtime limits")
}

fn run_async(future: impl Future<Output = ()>) {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("parent test Tokio runtime")
        .block_on(future);
}

fn required_env(name: &str) -> Result<String, Box<dyn Error>> {
    env::var(name).map_err(|error| format!("missing {name}: {error}").into())
}

fn error_kind_name(kind: ErrorKind) -> &'static str {
    match kind {
        ErrorKind::InvalidConfiguration => "InvalidConfiguration",
        ErrorKind::Authority => "Authority",
        ErrorKind::Unavailable => "Unavailable",
        ErrorKind::Transport => "Transport",
        ErrorKind::Authentication => "Authentication",
        ErrorKind::Host => "Host",
        ErrorKind::Cancelled => "Cancelled",
        ErrorKind::Timeout => "Timeout",
        ErrorKind::Shutdown => "Shutdown",
        ErrorKind::Panic => "Panic",
        _ => "Unknown",
    }
}

fn phase_name(phase: Phase) -> &'static str {
    match phase {
        Phase::Discovery => "Discovery",
        Phase::Election => "Election",
        Phase::Connect => "Connect",
        Phase::Authentication => "Authentication",
        Phase::HostOpen => "HostOpen",
        Phase::Publication => "Publication",
        Phase::Session => "Session",
        Phase::Shutdown => "Shutdown",
        Phase::Cleanup => "Cleanup",
        _ => "Unknown",
    }
}

fn sidecar(base: &Path, suffix: &str) -> PathBuf {
    let mut value = base.as_os_str().to_os_string();
    value.push(suffix);
    PathBuf::from(value)
}

#[cfg(not(windows))]
fn secure_tempdir() -> tempfile::TempDir {
    tempfile::tempdir().expect("secure failure authority directory")
}

#[cfg(windows)]
fn secure_tempdir() -> tempfile::TempDir {
    let root = env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA for authority test");
    tempfile::Builder::new()
        .prefix("pisct-runtime-failure-")
        .tempdir_in(root)
        .expect("user-local failure authority directory")
}
