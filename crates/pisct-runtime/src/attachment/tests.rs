use std::{fs, future::pending, sync::Arc, time::Duration};

use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::timeout,
};
use tokio_util::sync::CancellationToken;

use crate::{
    AuthorityPath, ErrorKind, Phase, RuntimeConfig, RuntimeLimits,
    authority::{Authority, LeaseAcquisition, RuntimeLease},
    connect_existing, protocol,
};

const DEADLINE: Duration = Duration::from_secs(3);

struct PublishedPeer {
    _root: tempfile::TempDir,
    config: RuntimeConfig,
    authority: Authority,
    lease: RuntimeLease,
    listener: Arc<TcpListener>,
}

impl PublishedPeer {
    async fn new() -> Self {
        let root = tempfile::tempdir().expect("temporary root");
        let path = AuthorityPath::new(root.path().join("state")).expect("authority path");
        let config = RuntimeConfig::new(path.clone()).with_limits(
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
        );
        let authority = Authority::new(&path);
        let LeaseAcquisition::Acquired(lease) = authority.acquire().expect("fixture lease") else {
            panic!("unique fixture authority must be available");
        };
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
            .await
            .expect("listener");
        lease
            .publish(listener.local_addr().expect("endpoint"))
            .expect("publish fixture");
        Self {
            _root: root,
            config,
            authority,
            lease,
            listener: Arc::new(listener),
        }
    }

    fn snapshot(&self) -> (Vec<u8>, Vec<u8>) {
        (
            fs::read(self.authority.paths().lease()).expect("lease bytes"),
            fs::read(self.authority.paths().record()).expect("record bytes"),
        )
    }

    async fn request(&self) -> TcpStream {
        timeout(DEADLINE, async {
            let (mut socket, _) = self.listener.accept().await.expect("accept attachment");
            let mut request = [0; protocol::FRAME_LEN];
            socket
                .read_exact(&mut request)
                .await
                .expect("authentication request");
            protocol::verify_request(&request, self.lease.generation()).expect("bound generation");
            socket
        })
        .await
        .expect("authentication request deadline")
    }

    fn release(self) {
        self.lease.release().expect("release fixture authority");
    }
}

async fn assert_closed(mut socket: TcpStream) {
    let mut byte = [0];
    assert_eq!(
        timeout(DEADLINE, socket.read(&mut byte))
            .await
            .expect("closed socket deadline")
            .expect("closed socket"),
        0,
    );
}

#[tokio::test]
async fn cancellation_during_authentication_closes_socket_without_mutating_authority() {
    let peer = PublishedPeer::new().await;
    let before = peer.snapshot();
    let token = CancellationToken::new();
    let cancelled = token.clone();
    let config = peer.config.clone();
    let attachment =
        tokio::spawn(async move { connect_existing(config, cancelled.cancelled()).await });
    let socket = peer.request().await;
    token.cancel();
    let error = timeout(DEADLINE, attachment)
        .await
        .expect("cancel deadline")
        .expect("attachment task")
        .expect_err("cancelled authentication");

    assert_eq!(error.kind(), ErrorKind::Cancelled);
    assert_closed(socket).await;
    assert_eq!(peer.snapshot(), before);
    peer.release();
}

#[tokio::test]
async fn dropping_attachment_during_authentication_closes_its_socket() {
    let peer = PublishedPeer::new().await;
    let before = peer.snapshot();
    let attachment = tokio::spawn(connect_existing(peer.config.clone(), pending()));
    let socket = peer.request().await;
    attachment.abort();
    let error = timeout(DEADLINE, attachment)
        .await
        .expect("abort deadline")
        .expect_err("aborted attachment task");

    assert!(error.is_cancelled());
    assert_closed(socket).await;
    assert_eq!(peer.snapshot(), before);
    peer.release();
}

#[tokio::test]
async fn wrong_generation_acknowledgement_never_exposes_a_connection() {
    let peer = PublishedPeer::new().await;
    let before = peer.snapshot();
    let mut wrong_generation = *peer.lease.generation();
    wrong_generation[0] ^= 1;
    let listener = Arc::clone(&peer.listener);
    let stop = CancellationToken::new();
    let stopped = stop.clone();
    let replies = tokio::spawn(async move {
        let mut count = 0;
        loop {
            let (mut socket, _) = tokio::select! {
                () = stopped.cancelled() => return count,
                accepted = listener.accept() => accepted.expect("accept wrong-generation peer"),
            };
            let mut request = [0; protocol::FRAME_LEN];
            socket.read_exact(&mut request).await.expect("request");
            socket
                .write_all(&protocol::encode_acknowledgement(&wrong_generation))
                .await
                .expect("wrong-generation acknowledgement");
            count += 1;
        }
    });
    let error = timeout(DEADLINE, connect_existing(peer.config.clone(), pending()))
        .await
        .expect("attachment deadline")
        .expect_err("wrong generation cannot authenticate");
    stop.cancel();
    let count = timeout(DEADLINE, replies)
        .await
        .expect("peer cleanup deadline")
        .expect("peer task");

    assert_eq!(error.kind(), ErrorKind::Authentication);
    assert_eq!(error.phase(), Phase::Authentication);
    assert!(count > 0, "wrong-generation authentication was exercised");
    assert_eq!(peer.snapshot(), before);
    peer.release();
}

#[tokio::test]
async fn authentication_eof_has_a_typed_authentication_failure() {
    let peer = PublishedPeer::new().await;
    let before = peer.snapshot();
    let attachment = tokio::spawn(connect_existing(peer.config.clone(), pending()));
    let mut socket = peer.request().await;
    socket.shutdown().await.expect("authentication EOF");
    let error = timeout(DEADLINE, attachment)
        .await
        .expect("authentication failure deadline")
        .expect("attachment task")
        .expect_err("authentication EOF must fail");

    assert_eq!(error.kind(), ErrorKind::Authentication);
    assert_eq!(error.phase(), Phase::Authentication);
    assert_closed(socket).await;
    assert_eq!(peer.snapshot(), before);
    peer.release();
}

#[tokio::test]
async fn authentication_timeout_has_a_typed_authentication_phase() {
    let peer = PublishedPeer::new().await;
    let before = peer.snapshot();
    let attachment = tokio::spawn(connect_existing(peer.config.clone(), pending()));
    let socket = peer.request().await;
    let error = timeout(DEADLINE, attachment)
        .await
        .expect("authentication timeout deadline")
        .expect("attachment task")
        .expect_err("unanswered authentication must expire");

    assert_eq!(error.kind(), ErrorKind::Timeout);
    assert_eq!(error.phase(), Phase::Authentication);
    assert_closed(socket).await;
    assert_eq!(peer.snapshot(), before);
    peer.release();
}

#[tokio::test]
async fn stale_record_generation_is_not_contacted_or_repaired() {
    let peer = PublishedPeer::new().await;
    let original = peer.snapshot();
    let mut record: serde_json::Value = serde_json::from_slice(&original.1).expect("record");
    let mut generation = record["generation"]
        .as_str()
        .expect("generation")
        .as_bytes()
        .to_vec();
    generation[0] = if generation[0] == b'0' { b'1' } else { b'0' };
    record["generation"] = String::from_utf8(generation)
        .expect("generation text")
        .into();
    fs::write(
        peer.authority.paths().record(),
        serde_json::to_vec(&record).expect("stale record"),
    )
    .expect("replace fixture generation");
    let stale = peer.snapshot();
    let error = timeout(DEADLINE, async {
        tokio::select! {
            result = connect_existing(peer.config.clone(), pending()) => result.expect_err("stale discovery"),
            _ = peer.listener.accept() => panic!("stale descriptor must not be contacted"),
        }
    }).await.expect("stale discovery deadline");

    assert_eq!(error.kind(), ErrorKind::Unavailable);
    assert_eq!(peer.snapshot(), stale);
    fs::write(peer.authority.paths().record(), &original.1).expect("restore fixture record");
    peer.release();
}

#[tokio::test]
async fn malformed_record_fails_closed_without_repair() {
    let peer = PublishedPeer::new().await;
    let original = peer.snapshot();
    fs::write(peer.authority.paths().record(), b"not valid JSON")
        .expect("malformed fixture record");
    let malformed = peer.snapshot();
    let error = connect_existing(peer.config.clone(), pending())
        .await
        .expect_err("malformed discovery");

    assert_eq!(error.kind(), ErrorKind::Authority);
    assert_eq!(error.phase(), Phase::Discovery);
    assert_eq!(peer.snapshot(), malformed);
    fs::write(peer.authority.paths().record(), &original.1).expect("restore fixture record");
    peer.release();
}
