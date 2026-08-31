use std::{
    error::Error,
    fmt,
    future::Future,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU8, AtomicUsize, Ordering},
    },
    time::Duration,
};

use pisct_runtime::{
    AuthorityPath, ErrorKind, Host, HostFactory, LeaderContext, Phase, Role, Runtime,
    RuntimeConfig, RuntimeLimits, Session, ShutdownReason,
};
use serde_json::json;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const TEST_DEADLINE: Duration = Duration::from_secs(3);
const FRAME_LEN: usize = 42;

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

struct FailingFactory;

impl HostFactory for FailingFactory {
    type Host = CompleteHost;
    type Error = TestError;

    fn open(
        self,
        _context: LeaderContext,
    ) -> impl Future<Output = Result<Self::Host, Self::Error>> + Send + 'static {
        std::future::ready(Err(TestError("factory failed")))
    }
}

struct DirectFailureFactory {
    reason: Arc<AtomicU8>,
}

struct DirectFailureHost {
    reason: Arc<AtomicU8>,
}

impl HostFactory for DirectFailureFactory {
    type Host = DirectFailureHost;
    type Error = TestError;

    fn open(
        self,
        _context: LeaderContext,
    ) -> impl Future<Output = Result<Self::Host, Self::Error>> + Send + 'static {
        std::future::ready(Ok(DirectFailureHost {
            reason: self.reason,
        }))
    }
}

impl Host for DirectFailureHost {
    type Error = TestError;

    fn serve_session(
        &self,
        _session: Session,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send + '_ {
        std::future::ready(Err(TestError("direct session failed")))
    }

    fn observe_peer_failure(&self, _error: Self::Error) {}

    fn shutdown(
        &mut self,
        reason: ShutdownReason,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send + 'static {
        self.reason.store(shutdown_code(reason), Ordering::SeqCst);
        std::future::ready(Ok(()))
    }
}

struct CancellableFactory {
    started: tokio::sync::oneshot::Sender<()>,
}

impl HostFactory for CancellableFactory {
    type Host = CompleteHost;
    type Error = TestError;

    async fn open(self, context: LeaderContext) -> Result<Self::Host, Self::Error> {
        let _ = self.started.send(());
        context.cancellation().cancelled().await;
        Err(TestError("factory cancelled"))
    }
}

#[derive(Clone)]
struct HoldingFactory {
    opens: Arc<AtomicUsize>,
    active: Arc<AtomicUsize>,
    sessions: Arc<AtomicUsize>,
}

struct HoldingHost {
    active: Arc<AtomicUsize>,
    sessions: Arc<AtomicUsize>,
}

impl HostFactory for HoldingFactory {
    type Host = HoldingHost;
    type Error = TestError;

    fn open(
        self,
        _context: LeaderContext,
    ) -> impl Future<Output = Result<Self::Host, Self::Error>> + Send + 'static {
        self.opens.fetch_add(1, Ordering::SeqCst);
        std::future::ready(Ok(HoldingHost {
            active: self.active,
            sessions: self.sessions,
        }))
    }
}

impl Host for HoldingHost {
    type Error = TestError;

    fn serve_session(
        &self,
        session: Session,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send + '_ {
        let active = Arc::clone(&self.active);
        let sessions = Arc::clone(&self.sessions);
        async move {
            struct Active(Arc<AtomicUsize>);

            impl Drop for Active {
                fn drop(&mut self) {
                    self.0.fetch_sub(1, Ordering::SeqCst);
                }
            }

            sessions.fetch_add(1, Ordering::SeqCst);
            active.fetch_add(1, Ordering::SeqCst);
            let _active = Active(active);
            let (mut reader, mut writer, cancellation) = session.into_parts();
            writer
                .write_all(b"S")
                .await
                .map_err(|_| TestError("session greeting write failed"))?;
            writer
                .flush()
                .await
                .map_err(|_| TestError("session greeting flush failed"))?;
            let mut discard = [0_u8; 64];
            loop {
                tokio::select! {
                    () = cancellation.cancelled() => return Ok(()),
                    read = reader.read(&mut discard) => match read {
                        Ok(0) => return Ok(()),
                        Ok(_) => {}
                        Err(_) => return Err(TestError("session read failed")),
                    },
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

struct PeerFailureFactory {
    starts: Arc<AtomicUsize>,
    observations: Arc<AtomicUsize>,
}

struct PeerFailureHost {
    starts: Arc<AtomicUsize>,
    observations: Arc<AtomicUsize>,
}

impl HostFactory for PeerFailureFactory {
    type Host = PeerFailureHost;
    type Error = TestError;

    fn open(
        self,
        _context: LeaderContext,
    ) -> impl Future<Output = Result<Self::Host, Self::Error>> + Send + 'static {
        std::future::ready(Ok(PeerFailureHost {
            starts: self.starts,
            observations: self.observations,
        }))
    }
}

impl Host for PeerFailureHost {
    type Error = TestError;

    fn serve_session(
        &self,
        session: Session,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send + '_ {
        let ordinal = self.starts.fetch_add(1, Ordering::SeqCst);
        async move {
            if ordinal != 0 {
                return Err(TestError("authenticated peer failed"));
            }
            let (_, _, cancellation) = session.into_parts();
            cancellation.cancelled().await;
            Ok(())
        }
    }

    fn observe_peer_failure(&self, _error: Self::Error) {
        self.observations.fetch_add(1, Ordering::SeqCst);
    }

    fn shutdown(
        &mut self,
        _reason: ShutdownReason,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send + 'static {
        std::future::ready(Ok(()))
    }
}

#[test]
fn configuration_rejects_limit_plus_one_boundaries() {
    let root = secure_tempdir();
    let oversized_name = "a".repeat(161);
    let error = AuthorityPath::new(root.path().join(oversized_name))
        .expect_err("161-byte final authority component");
    assert_eq!(error.kind(), ErrorKind::InvalidConfiguration);

    let error = RuntimeLimits::new(
        Duration::from_secs(1),
        Duration::from_millis(10),
        Duration::from_millis(100),
        Duration::from_millis(100),
        Duration::from_millis(100),
        Duration::from_millis(200),
        33,
    )
    .expect_err("33 followers exceed the hard bound");
    assert_eq!(error.kind(), ErrorKind::InvalidConfiguration);
}

#[test]
fn factory_cancellation_and_host_failures_have_typed_phases() {
    run_async(async {
        let root = secure_tempdir();
        let factory_authority = authority(root.path(), "factory-failure");
        let factory_record = sidecar(factory_authority.as_path(), ".runtime.json");
        let error = Runtime::new(RuntimeConfig::new(factory_authority), FailingFactory)
            .serve_io(tokio::io::empty(), tokio::io::sink())
            .await
            .expect_err("factory failure must fail serving");
        assert_eq!(error.kind(), ErrorKind::Host);
        assert_eq!(error.phase(), Phase::HostOpen);
        assert!(!factory_record.exists());

        let session_authority = authority(root.path(), "session-failure");
        let session_record = sidecar(session_authority.as_path(), ".runtime.json");
        let reason = Arc::new(AtomicU8::new(0));
        let error = Runtime::new(
            RuntimeConfig::new(session_authority),
            DirectFailureFactory {
                reason: Arc::clone(&reason),
            },
        )
        .serve_io(tokio::io::empty(), tokio::io::sink())
        .await
        .expect_err("direct host failure must fail serving");
        assert_eq!(error.kind(), ErrorKind::Host);
        assert_eq!(error.phase(), Phase::Session);
        assert_eq!(reason.load(Ordering::SeqCst), 3);
        assert!(!session_record.exists());

        let cancel_authority = authority(root.path(), "cancel-open");
        let cancel_record = sidecar(cancel_authority.as_path(), ".runtime.json");
        let (started_tx, started_rx) = tokio::sync::oneshot::channel();
        let runtime = Runtime::new(
            RuntimeConfig::new(cancel_authority),
            CancellableFactory {
                started: started_tx,
            },
        );
        let shutdown = runtime.shutdown();
        let serving = tokio::spawn(runtime.serve_io(tokio::io::empty(), tokio::io::sink()));
        timeout(started_rx)
            .await
            .expect("factory-start signal channel");
        shutdown.request();
        let exit = timeout(serving)
            .await
            .expect("supervisor task")
            .expect("cancelled factory returns a clean owned shutdown");
        assert!(exit.is_shutdown_requested());
        assert_eq!(exit.role(), Some(Role::Leader));
        assert!(!cancel_record.exists());
    });
}

#[test]
fn invalid_and_excess_peers_do_not_displace_the_leader() {
    run_async(async {
        let root = secure_tempdir();
        let authority = authority(root.path(), "admission");
        let record = sidecar(authority.as_path(), ".runtime.json");
        let limits = RuntimeLimits::new(
            Duration::from_secs(1),
            Duration::from_millis(5),
            Duration::from_millis(200),
            Duration::from_millis(200),
            Duration::from_millis(200),
            Duration::from_millis(500),
            1,
        )
        .expect("focused admission limits");
        let opens = Arc::new(AtomicUsize::new(0));
        let active = Arc::new(AtomicUsize::new(0));
        let sessions = Arc::new(AtomicUsize::new(0));
        let runtime = Runtime::new(
            RuntimeConfig::new(authority).with_limits(limits),
            HoldingFactory {
                opens: Arc::clone(&opens),
                active: Arc::clone(&active),
                sessions: Arc::clone(&sessions),
            },
        );
        let shutdown = runtime.shutdown();
        let (application, mut direct) = tokio::io::duplex(64);
        let (reader, writer) = tokio::io::split(application);
        let serving = tokio::spawn(runtime.serve_io(reader, writer));

        let mut greeting = [0_u8; 1];
        timeout(direct.read_exact(&mut greeting))
            .await
            .expect("direct session greeting");
        assert_eq!(&greeting, b"S");
        let published = read_record(&record).await;
        assert_eq!(opens.load(Ordering::SeqCst), 1);
        assert_eq!(active.load(Ordering::SeqCst), 1);

        let mut invalid = tokio::net::TcpStream::connect(published.endpoint)
            .await
            .expect("invalid peer connection");
        invalid
            .write_all(&[0_u8; FRAME_LEN])
            .await
            .expect("invalid authentication write");
        invalid.shutdown().await.expect("invalid peer half-close");
        let mut rejected = [0_u8; 1];
        let count = timeout(invalid.read(&mut rejected)).await.unwrap_or(0);
        assert_eq!(count, 0);
        assert_eq!(sessions.load(Ordering::SeqCst), 1);
        assert!(!serving.is_finished());

        let mut slow = tokio::net::TcpStream::connect(published.endpoint)
            .await
            .expect("slow peer connection");
        slow.write_all(b"P")
            .await
            .expect("partial authentication frame");
        let count = timeout(slow.read(&mut rejected)).await.unwrap_or(0);
        assert_eq!(count, 0, "slow peer survived authentication deadline");
        assert_eq!(sessions.load(Ordering::SeqCst), 1);
        assert!(!serving.is_finished());

        let first = authenticate(published.endpoint, &published.generation).await;
        wait_for_counter(&active, 2).await;
        assert_eq!(sessions.load(Ordering::SeqCst), 2);

        let mut excess = tokio::net::TcpStream::connect(published.endpoint)
            .await
            .expect("excess peer connection");
        excess
            .write_all(&request_frame(&published.generation))
            .await
            .expect("excess peer request");
        let mut acknowledgement = [0_u8; FRAME_LEN];
        let rejected = timeout(excess.read_exact(&mut acknowledgement)).await;
        assert!(rejected.is_err(), "excess peer was authenticated");
        assert_eq!(sessions.load(Ordering::SeqCst), 2);
        assert!(!serving.is_finished());

        drop(first);
        wait_for_counter(&active, 1).await;
        let replacement_peer = authenticate(published.endpoint, &published.generation).await;
        wait_for_counter(&active, 2).await;
        assert_eq!(sessions.load(Ordering::SeqCst), 3);
        drop(replacement_peer);

        shutdown.request();
        let exit = timeout(serving)
            .await
            .expect("leader supervisor task")
            .expect("leader shutdown after rejected peers");
        assert!(exit.is_shutdown_requested());
        assert_eq!(exit.role(), Some(Role::Leader));
        assert_eq!(active.load(Ordering::SeqCst), 0);
        assert!(!record.exists());
    });
}

#[test]
fn authenticated_peer_failure_is_observed_without_ending_the_leader() {
    run_async(async {
        let root = secure_tempdir();
        let authority = authority(root.path(), "peer-failure");
        let record = sidecar(authority.as_path(), ".runtime.json");
        let starts = Arc::new(AtomicUsize::new(0));
        let observations = Arc::new(AtomicUsize::new(0));
        let runtime = Runtime::new(
            RuntimeConfig::new(authority),
            PeerFailureFactory {
                starts: Arc::clone(&starts),
                observations: Arc::clone(&observations),
            },
        );
        let shutdown = runtime.shutdown();
        let (application, _direct) = tokio::io::duplex(64);
        let (reader, writer) = tokio::io::split(application);
        let serving = tokio::spawn(runtime.serve_io(reader, writer));
        wait_for_counter(&starts, 1).await;
        let published = read_record(&record).await;

        let mut peer = tokio::net::TcpStream::connect(published.endpoint)
            .await
            .expect("peer connection");
        peer.write_all(&request_frame(&published.generation))
            .await
            .expect("peer authentication request");
        let mut acknowledgement = [0_u8; FRAME_LEN];
        timeout(peer.read_exact(&mut acknowledgement))
            .await
            .expect("peer authentication acknowledgement");
        assert_eq!(&acknowledgement[..8], b"PISCTACK");
        let mut end = [0_u8; 1];
        let count = timeout(peer.read(&mut end)).await.unwrap_or(0);
        assert_eq!(count, 0);
        wait_for_counter(&observations, 1).await;
        assert_eq!(starts.load(Ordering::SeqCst), 2);
        assert!(!serving.is_finished());

        shutdown.request();
        let exit = timeout(serving)
            .await
            .expect("leader supervisor task")
            .expect("leader remains healthy after peer failure");
        assert!(exit.is_shutdown_requested());
        assert_eq!(exit.role(), Some(Role::Leader));
        assert!(!record.exists());
    });
}

#[test]
fn stale_and_copied_sidecars_are_handled_without_unrelated_mutation() {
    run_async(async {
        let root = secure_tempdir();
        let sentinel = root.path().join("sentinel");
        std::fs::write(&sentinel, b"preserve me").expect("write sentinel");

        let stale = authority(root.path(), "stale");
        let dead = unused_loopback_address();
        write_valid_sidecars(&stale, [0x11; 32], dead);
        let opens = Arc::new(AtomicUsize::new(0));
        let exit = Runtime::new(
            RuntimeConfig::new(stale.clone()),
            CompleteFactory {
                opens: Arc::clone(&opens),
            },
        )
        .serve_io(tokio::io::empty(), tokio::io::sink())
        .await
        .expect("unlocked stale authority is replaceable");
        assert!(exit.is_session_completed());
        assert_eq!(exit.role(), Some(Role::Leader));
        assert_eq!(opens.load(Ordering::SeqCst), 1);
        let released_lease = std::fs::read(sidecar(stale.as_path(), ".runtime.lock"))
            .expect("released lease descriptor remains reusable");
        assert_eq!(released_lease.len(), 64);
        assert!(released_lease.iter().all(u8::is_ascii_hexdigit));
        assert!(!sidecar(stale.as_path(), ".runtime.json").exists());

        let source = authority(root.path(), "copy-source");
        write_valid_sidecars(&source, [0x22; 32], dead);
        let copied = authority(root.path(), "copy-target");
        let source_lease = sidecar(source.as_path(), ".runtime.lock");
        let source_record = sidecar(source.as_path(), ".runtime.json");
        let copied_lease = sidecar(copied.as_path(), ".runtime.lock");
        let copied_record = sidecar(copied.as_path(), ".runtime.json");
        std::fs::copy(&source_lease, &copied_lease).expect("copy lease");
        std::fs::copy(&source_record, &copied_record).expect("copy record");
        owner_only(&copied_lease);
        owner_only(&copied_record);
        let before_lease = std::fs::read(&copied_lease).expect("copied lease");
        let before_record = std::fs::read(&copied_record).expect("copied record");
        let opens = Arc::new(AtomicUsize::new(0));
        let error = Runtime::new(
            RuntimeConfig::new(copied),
            CompleteFactory {
                opens: Arc::clone(&opens),
            },
        )
        .serve_io(tokio::io::empty(), tokio::io::sink())
        .await
        .expect_err("copied record binding must fail closed");
        assert_eq!(error.kind(), ErrorKind::Authority);
        assert_eq!(error.phase(), Phase::Discovery);
        assert_eq!(opens.load(Ordering::SeqCst), 0);
        assert_eq!(std::fs::read(&copied_lease).unwrap(), before_lease);
        assert_eq!(std::fs::read(&copied_record).unwrap(), before_record);
        assert_eq!(std::fs::read(&sentinel).unwrap(), b"preserve me");
    });
}

#[test]
fn malformed_sidecars_fail_closed_at_exact_size_boundaries() {
    run_async(async {
        let root = secure_tempdir();
        let cases = [
            ("short", "0".repeat(63)),
            ("long", "0".repeat(65)),
            ("uppercase", "A".repeat(64)),
            ("nonhex", "g".repeat(64)),
        ];
        for (name, bytes) in cases {
            let authority = authority(root.path(), name);
            let lease = sidecar(authority.as_path(), ".runtime.lock");
            write_owner_only(&lease, bytes.as_bytes());
            let before = std::fs::read(&lease).expect("malformed lease before serving");
            let opens = Arc::new(AtomicUsize::new(0));
            let error = Runtime::new(
                RuntimeConfig::new(authority),
                CompleteFactory {
                    opens: Arc::clone(&opens),
                },
            )
            .serve_io(tokio::io::empty(), tokio::io::sink())
            .await
            .expect_err("malformed lease must fail closed");
            assert_eq!(error.kind(), ErrorKind::Authority, "case {name}");
            assert_eq!(error.phase(), Phase::Election, "case {name}");
            assert_eq!(opens.load(Ordering::SeqCst), 0, "case {name}");
            assert_eq!(std::fs::read(&lease).unwrap(), before, "case {name}");
        }

        let authority = authority(root.path(), "oversized-record");
        let lease = sidecar(authority.as_path(), ".runtime.lock");
        let record = sidecar(authority.as_path(), ".runtime.json");
        write_owner_only(&lease, "0".repeat(64).as_bytes());
        write_owner_only(&record, &vec![b'x'; 4_097]);
        let before = std::fs::read(&record).expect("oversized record");
        let opens = Arc::new(AtomicUsize::new(0));
        let error = Runtime::new(
            RuntimeConfig::new(authority),
            CompleteFactory {
                opens: Arc::clone(&opens),
            },
        )
        .serve_io(tokio::io::empty(), tokio::io::sink())
        .await
        .expect_err("record at maximum plus one must fail closed");
        assert_eq!(error.kind(), ErrorKind::Authority);
        assert_eq!(error.phase(), Phase::Discovery);
        assert_eq!(opens.load(Ordering::SeqCst), 0);
        assert_eq!(std::fs::read(&record).unwrap(), before);
    });
}

#[cfg(unix)]
#[test]
fn link_and_permission_attacks_are_rejected_without_touching_targets() {
    use std::os::unix::fs::{PermissionsExt, symlink};

    run_async(async {
        let root = secure_tempdir();
        let external = root.path().join("external");
        write_owner_only(&external, "0".repeat(64).as_bytes());
        let original = std::fs::read(&external).expect("external content");

        let symlinked = authority(root.path(), "symlinked");
        symlink(&external, sidecar(symlinked.as_path(), ".runtime.lock"))
            .expect("symlink attack fixture");
        assert_authority_rejection(symlinked).await;
        assert_eq!(std::fs::read(&external).unwrap(), original);

        let hardlinked = authority(root.path(), "hardlinked");
        std::fs::hard_link(&external, sidecar(hardlinked.as_path(), ".runtime.lock"))
            .expect("hard-link attack fixture");
        assert_authority_rejection(hardlinked).await;
        assert_eq!(std::fs::read(&external).unwrap(), original);

        let permissive = authority(root.path(), "permissive");
        let permissive_lease = sidecar(permissive.as_path(), ".runtime.lock");
        write_owner_only(&permissive_lease, "0".repeat(64).as_bytes());
        std::fs::set_permissions(&permissive_lease, std::fs::Permissions::from_mode(0o644))
            .expect("make lease permissive");
        let before = std::fs::read(&permissive_lease).unwrap();
        assert_authority_rejection(permissive).await;
        assert_eq!(std::fs::read(&permissive_lease).unwrap(), before);
        assert_eq!(
            std::fs::metadata(&permissive_lease)
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o644
        );
    });
}

async fn assert_authority_rejection(authority: AuthorityPath) {
    let opens = Arc::new(AtomicUsize::new(0));
    let error = Runtime::new(
        RuntimeConfig::new(authority),
        CompleteFactory {
            opens: Arc::clone(&opens),
        },
    )
    .serve_io(tokio::io::empty(), tokio::io::sink())
    .await
    .expect_err("insecure authority must fail closed");
    assert_eq!(error.kind(), ErrorKind::Authority);
    assert_eq!(error.phase(), Phase::Election);
    assert_eq!(opens.load(Ordering::SeqCst), 0);
}

fn shutdown_code(reason: ShutdownReason) -> u8 {
    match reason {
        ShutdownReason::Requested => 1,
        ShutdownReason::DirectSessionCompleted => 2,
        ShutdownReason::Failure => 3,
        _ => 255,
    }
}

fn run_async(future: impl Future<Output = ()>) {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("test Tokio runtime")
        .block_on(future);
}

async fn timeout<T>(future: impl Future<Output = T>) -> T {
    tokio::time::timeout(TEST_DEADLINE, future)
        .await
        .expect("focused runtime test deadline")
}

async fn wait_for_counter(counter: &AtomicUsize, expected: usize) {
    timeout(async {
        while counter.load(Ordering::SeqCst) != expected {
            tokio::task::yield_now().await;
        }
    })
    .await;
}

struct PublishedRecord {
    endpoint: std::net::SocketAddr,
    generation: [u8; 32],
}

async fn read_record(path: &Path) -> PublishedRecord {
    timeout(async {
        loop {
            match std::fs::read(path) {
                Ok(bytes) => {
                    let value: serde_json::Value =
                        serde_json::from_slice(&bytes).expect("published record JSON");
                    let endpoint = value["endpoint"]
                        .as_str()
                        .expect("record endpoint")
                        .parse()
                        .expect("canonical record endpoint");
                    let generation =
                        decode_generation(value["generation"].as_str().expect("record generation"));
                    return PublishedRecord {
                        endpoint,
                        generation,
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
}

async fn authenticate(
    endpoint: std::net::SocketAddr,
    generation: &[u8; 32],
) -> tokio::net::TcpStream {
    let mut stream = tokio::net::TcpStream::connect(endpoint)
        .await
        .expect("authenticated peer connection");
    stream
        .write_all(&request_frame(generation))
        .await
        .expect("authentication request");
    let mut acknowledgement = [0_u8; FRAME_LEN];
    timeout(stream.read_exact(&mut acknowledgement))
        .await
        .expect("authentication acknowledgement");
    assert_eq!(&acknowledgement[..8], b"PISCTACK");
    assert_eq!(&acknowledgement[8..10], &1_u16.to_be_bytes());
    assert_eq!(&acknowledgement[10..], generation);
    let mut greeting = [0_u8; 1];
    timeout(stream.read_exact(&mut greeting))
        .await
        .expect("authenticated session greeting");
    assert_eq!(&greeting, b"S");
    stream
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
        let text = std::str::from_utf8(pair).expect("hex pair");
        bytes[index] = u8::from_str_radix(text, 16).expect("lowercase generation hex");
    }
    bytes
}

fn write_valid_sidecars(
    authority: &AuthorityPath,
    generation: [u8; 32],
    endpoint: std::net::SocketAddr,
) {
    let generation = encode_hex(generation);
    let identity =
        encode_hex(Sha256::digest(authority.as_path().as_os_str().as_encoded_bytes()).into());
    write_owner_only(
        &sidecar(authority.as_path(), ".runtime.lock"),
        generation.as_bytes(),
    );
    let record = serde_json::to_vec(&json!({
        "schema": 1,
        "authority": identity,
        "generation": generation,
        "endpoint": endpoint,
    }))
    .expect("valid discovery record JSON");
    write_owner_only(&sidecar(authority.as_path(), ".runtime.json"), &record);
}

fn encode_hex(bytes: [u8; 32]) -> String {
    let mut text = String::with_capacity(64);
    for byte in bytes {
        use fmt::Write as _;
        write!(&mut text, "{byte:02x}").expect("format generation byte");
    }
    text
}

fn unused_loopback_address() -> std::net::SocketAddr {
    let listener = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .expect("temporary loopback listener");
    let address = listener.local_addr().expect("temporary loopback address");
    drop(listener);
    address
}

fn authority(root: &Path, name: &str) -> AuthorityPath {
    AuthorityPath::new(root.join(name)).expect("test authority")
}

fn sidecar(base: &Path, suffix: &str) -> PathBuf {
    let mut value = base.as_os_str().to_os_string();
    value.push(suffix);
    PathBuf::from(value)
}

fn write_owner_only(path: &Path, bytes: &[u8]) {
    std::fs::write(path, bytes).expect("write authority fixture");
    owner_only(path);
}

#[cfg(unix)]
fn owner_only(path: &Path) {
    use std::os::unix::fs::PermissionsExt;

    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
        .expect("owner-only authority fixture");
}

#[cfg(windows)]
fn owner_only(_path: &Path) {}

#[cfg(not(windows))]
fn secure_tempdir() -> tempfile::TempDir {
    tempfile::tempdir().expect("secure temporary authority directory")
}

#[cfg(windows)]
fn secure_tempdir() -> tempfile::TempDir {
    let root = std::env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA for authority test");
    tempfile::Builder::new()
        .prefix("pisct-runtime-adversarial-")
        .tempdir_in(root)
        .expect("user-local temporary authority directory")
}
