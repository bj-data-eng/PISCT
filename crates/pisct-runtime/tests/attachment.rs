use std::{
    future::{Future, pending, ready},
    io,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use pisct_runtime::{
    AuthorityPath, ErrorKind, Host, HostFactory, LeaderContext, Runtime, RuntimeConfig,
    RuntimeLimits, ServeError, ServeExit, Session, Shutdown, ShutdownReason, connect_existing,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, DuplexStream},
    task::JoinHandle,
    time::timeout,
};

const DEADLINE: Duration = Duration::from_secs(4);

struct EchoFactory(Arc<AtomicUsize>);

struct EchoHost;

impl HostFactory for EchoFactory {
    type Host = EchoHost;
    type Error = io::Error;

    fn open(self, _: LeaderContext) -> impl Future<Output = io::Result<EchoHost>> + Send {
        self.0.fetch_add(1, Ordering::SeqCst);
        ready(Ok(EchoHost))
    }
}

impl Host for EchoHost {
    type Error = io::Error;

    async fn serve_session(&self, session: Session) -> io::Result<()> {
        let (mut reader, mut writer, cancellation) = session.into_parts();
        let mut buffer = [0; 128];
        loop {
            let count = tokio::select! {
                () = cancellation.cancelled() => return Ok(()),
                read = reader.read(&mut buffer) => read?,
            };
            if count == 0 {
                return Ok(());
            }
            writer.write_all(&buffer[..count]).await?;
        }
    }

    fn observe_peer_failure(&self, _: io::Error) {}

    fn shutdown(
        &mut self,
        _: ShutdownReason,
    ) -> impl Future<Output = io::Result<()>> + Send + 'static {
        ready(Ok(()))
    }
}

fn config(root: &tempfile::TempDir) -> RuntimeConfig {
    RuntimeConfig::new(AuthorityPath::new(root.path().join("state")).expect("authority"))
        .with_limits(
            RuntimeLimits::new(
                Duration::from_millis(300),
                Duration::from_millis(10),
                Duration::from_millis(100),
                Duration::from_millis(100),
                Duration::from_millis(300),
                Duration::from_millis(500),
                4,
            )
            .expect("limits"),
        )
}

async fn exchange(stream: &mut (impl AsyncRead + AsyncWrite + Unpin), request: &[u8]) {
    timeout(DEADLINE, async {
        stream.write_all(request).await.expect("request write");
        let mut response = vec![0; request.len()];
        stream
            .read_exact(&mut response)
            .await
            .expect("response read");
        assert_eq!(response, request);
    })
    .await
    .expect("echo response deadline");
}

async fn leader(
    config: RuntimeConfig,
    opens: Arc<AtomicUsize>,
) -> (
    JoinHandle<Result<ServeExit, ServeError>>,
    DuplexStream,
    Shutdown,
) {
    let runtime = Runtime::new(config, EchoFactory(opens));
    let shutdown = runtime.shutdown();
    let (host, mut direct) = tokio::io::duplex(256);
    let (reader, writer) = tokio::io::split(host);
    let task = tokio::spawn(runtime.serve_io(reader, writer));
    exchange(&mut direct, b"ready").await;
    (task, direct, shutdown)
}

async fn finish(task: JoinHandle<Result<ServeExit, ServeError>>, shutdown: Shutdown) {
    shutdown.request();
    let exit = timeout(DEADLINE, task)
        .await
        .expect("leader cleanup deadline")
        .expect("leader task")
        .expect("leader shutdown");
    assert!(exit.is_shutdown_requested());
}

#[tokio::test]
async fn absent_leader_is_unavailable_without_creating_authority_files() {
    let root = tempfile::tempdir().expect("temporary root");
    let error = timeout(DEADLINE, connect_existing(config(&root), pending()))
        .await
        .expect("attachment deadline")
        .expect_err("no leader exists");

    assert_eq!(error.kind(), ErrorKind::Unavailable);
    assert_eq!(
        std::fs::read_dir(root.path())
            .expect("root entries")
            .count(),
        0
    );
}

#[tokio::test]
async fn existing_leader_is_duplex_and_client_eof_does_not_stop_it() {
    let root = tempfile::tempdir().expect("temporary root");
    let config = config(&root);
    let opens = Arc::new(AtomicUsize::new(0));
    let (task, mut direct, shutdown) = leader(config.clone(), Arc::clone(&opens)).await;
    let mut connection = connect_existing(config, pending())
        .await
        .expect("attach leader");

    exchange(&mut connection, b"follower request").await;
    connection.shutdown().await.expect("client input EOF");
    let mut drained = Vec::new();
    timeout(DEADLINE, connection.read_to_end(&mut drained))
        .await
        .expect("client output EOF deadline")
        .expect("client output EOF");
    assert!(drained.is_empty());
    exchange(&mut direct, b"leader still serves").await;
    assert_eq!(opens.load(Ordering::SeqCst), 1);
    finish(task, shutdown).await;
}

#[tokio::test]
async fn already_cancelled_attachment_returns_cancelled_without_authority_files() {
    let root = tempfile::tempdir().expect("temporary root");
    let error = connect_existing(config(&root), ready(()))
        .await
        .expect_err("cancelled attachment");

    assert_eq!(error.kind(), ErrorKind::Cancelled);
    assert_eq!(
        std::fs::read_dir(root.path())
            .expect("root entries")
            .count(),
        0
    );
}

#[tokio::test]
async fn leader_exit_ends_the_connection_and_replacement_requires_fresh_attachment() {
    let root = tempfile::tempdir().expect("temporary root");
    let config = config(&root);
    let opens = Arc::new(AtomicUsize::new(0));
    let (task, _direct, shutdown) = leader(config.clone(), Arc::clone(&opens)).await;
    let mut connection = connect_existing(config.clone(), pending())
        .await
        .expect("first attach");
    exchange(&mut connection, b"first leader").await;
    finish(task, shutdown).await;

    let mut byte = [0];
    assert_eq!(
        timeout(DEADLINE, connection.read(&mut byte))
            .await
            .expect("leader EOF deadline")
            .expect("leader EOF"),
        0,
    );
    assert_eq!(opens.load(Ordering::SeqCst), 1);
    let (task, _direct, shutdown) = leader(config.clone(), Arc::clone(&opens)).await;
    assert_eq!(
        connection
            .read(&mut byte)
            .await
            .expect("old connection stays closed"),
        0
    );
    let mut replacement = connect_existing(config, pending())
        .await
        .expect("fresh attach");
    exchange(&mut replacement, b"replacement leader").await;
    assert_eq!(opens.load(Ordering::SeqCst), 2);
    drop(replacement);
    finish(task, shutdown).await;
}
