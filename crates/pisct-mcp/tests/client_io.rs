#![cfg(feature = "client")]

use std::time::Duration;

use pisct_mcp::{
    Client, ClientConfig, ClientErrorKind, ClientLimits, ClientResult, ServeExit, Shutdown,
};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream, ReadHalf, WriteHalf};

type Peer = (BufReader<ReadHalf<DuplexStream>>, WriteHalf<DuplexStream>);

fn streams() -> (DuplexStream, Peer) {
    let (client, server) = tokio::io::duplex(64 * 1024);
    let (reader, writer) = tokio::io::split(server);
    (client, (BufReader::new(reader), writer))
}

async fn frame(peer: &mut Peer) -> Value {
    let mut line = String::new();
    tokio::time::timeout(Duration::from_secs(3), peer.0.read_line(&mut line))
        .await
        .expect("bounded peer progress")
        .expect("read frame");
    serde_json::from_str(&line).expect("valid raw JSON request")
}

async fn write(peer: &mut Peer, value: Value) {
    let mut bytes = serde_json::to_vec(&value).expect("encode independent fixture");
    bytes.push(b'\n');
    peer.1.write_all(&bytes).await.expect("write fixture");
    peer.1.flush().await.expect("flush fixture");
}

async fn discover(peer: &mut Peer) {
    let request = frame(peer).await;
    assert_eq!(request["method"], "server/discover");
    assert_eq!(
        request["params"]["_meta"]["io.modelcontextprotocol/protocolVersion"],
        "2026-07-28"
    );
    write(
        peer,
        json!({"jsonrpc":"2.0","id":request["id"],"result":{
        "resultType":"complete", "ttlMs":86400000,"cacheScope":"public",
        "supportedVersions":["2026-07-28"], "_meta":{"io.modelcontextprotocol/serverInfo":{"name":"raw-server","version":"1"}},
            "capabilities":{"tools":{"listChanged":false}}
        }}),
    )
    .await;
}

async fn connect(
    stream: DuplexStream,
    limits: ClientLimits,
) -> Result<Client, pisct_mcp::ClientError> {
    let (reader, writer) = tokio::io::split(stream);
    Client::connect_io(
        ClientConfig::new("fixture-client", "1")
            .unwrap()
            .with_limits(limits),
        reader,
        writer,
        Shutdown::new(),
    )
    .await
}

#[derive(Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
struct Success {
    answer: u64,
}

#[derive(Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
struct Failure {
    reason: String,
}

#[tokio::test]
async fn modern_discovery_and_typed_structured_success_and_failure() {
    let (stream, mut peer) = streams();
    let server = tokio::spawn(async move {
        discover(&mut peer).await;
        let request = frame(&mut peer).await;
        assert_eq!(request["method"], "tools/call");
        assert_eq!(request["params"]["name"], "inspect");
        assert_eq!(request["params"]["arguments"], json!({"op":"status"}));
        assert_eq!(
            request["params"]["_meta"]["io.modelcontextprotocol/protocolVersion"],
            "2026-07-28"
        );
        write(&mut peer, json!({"jsonrpc":"2.0","id":request["id"],"result":{"structuredContent":{"answer":42},"isError":false}})).await;
        let request = frame(&mut peer).await;
        write(&mut peer, json!({"jsonrpc":"2.0","id":request["id"],"result":{"structuredContent":{"reason":"missing"},"isError":true}})).await;
        let mut rest = String::new();
        peer.0.read_line(&mut rest).await.unwrap();
        assert!(rest.is_empty(), "shutdown sends no legacy notification");
    });
    let client = connect(stream, ClientLimits::default()).await.unwrap();
    assert_eq!(
        client
            .call_typed::<_, Success, Failure>("inspect", &json!({"op":"status"}), &Shutdown::new())
            .await
            .unwrap(),
        ClientResult::Success(Success { answer: 42 })
    );
    assert_eq!(
        client
            .call_typed::<_, Success, Failure>("inspect", &json!({}), &Shutdown::new())
            .await
            .unwrap(),
        ClientResult::Failure(Failure {
            reason: "missing".into()
        })
    );
    assert_eq!(
        client.shutdown().await.unwrap(),
        ServeExit::ShutdownRequested
    );
    server.await.unwrap();
}

#[tokio::test]
async fn legacy_rejection_never_falls_back_to_initialize() {
    let (stream, mut peer) = streams();
    let server = tokio::spawn(async move {
        let request = frame(&mut peer).await;
        assert_eq!(request["method"], "server/discover");
        write(&mut peer, json!({"jsonrpc":"2.0","id":request["id"],"error":{"code":-32601,"message":"legacy only"}})).await;
        let mut rest = String::new();
        assert_eq!(peer.0.read_line(&mut rest).await.unwrap(), 0);
    });
    let error = connect(stream, ClientLimits::default())
        .await
        .err()
        .unwrap();
    assert_eq!(error.protocol_code(), Some(-32601));
    server.await.unwrap();
}

#[tokio::test]
async fn incompatible_discovery_version_is_rejected() {
    let (stream, mut peer) = streams();
    let server = tokio::spawn(async move {
        let request = frame(&mut peer).await;
        write(&mut peer, json!({"jsonrpc":"2.0","id":request["id"],"result":{"resultType":"complete","ttlMs":0,"cacheScope":"private","supportedVersions":["2025-11-25"],"capabilities":{"tools":{}}}})).await;
    });
    let error = connect(stream, ClientLimits::default())
        .await
        .err()
        .unwrap();
    assert_eq!(error.kind(), ClientErrorKind::UnsupportedProtocol);
    server.await.unwrap();
}

#[tokio::test]
async fn oversized_discovery_frame_fails_closed() {
    let (stream, mut peer) = streams();
    let server = tokio::spawn(async move {
        let _ = frame(&mut peer).await;
        peer.1.write_all(&[b' '; 513]).await.unwrap();
        peer.1.flush().await.unwrap();
    });
    let error = connect(stream, ClientLimits::new(512, 1).unwrap())
        .await
        .err()
        .unwrap();
    assert_eq!(error.kind(), ClientErrorKind::FrameLimit);
    server.await.unwrap();
}

#[tokio::test]
async fn malformed_tool_representations_do_not_decode_as_success() {
    let (stream, mut peer) = streams();
    let server = tokio::spawn(async move {
        discover(&mut peer).await;
        for result in [
            json!({"content":[{"type":"text","text":"not structured"}]}),
            json!({"structuredContent":{"answer":42},"content":[{"type":"text","text":"duplicate"}]}),
            json!({"structuredContent":{"answer":"wrong type"}}),
        ] {
            let request = frame(&mut peer).await;
            write(
                &mut peer,
                json!({"jsonrpc":"2.0","id":request["id"],"result":result}),
            )
            .await;
        }
        let mut rest = String::new();
        peer.0.read_line(&mut rest).await.unwrap();
    });
    let client = connect(stream, ClientLimits::default()).await.unwrap();
    for _ in 0..3 {
        let error = client
            .call_typed::<_, Success, Failure>("inspect", &json!({}), &Shutdown::new())
            .await
            .unwrap_err();
        assert_eq!(error.kind(), ClientErrorKind::Protocol);
    }
    client.shutdown().await.unwrap();
    server.await.unwrap();
}

#[tokio::test]
async fn malformed_json_and_response_envelopes_fail_without_waiting_for_peer_eof() {
    for malformed in [
        b"{not-json}\n".as_slice(),
        b"{\"jsonrpc\":\"2.0\",\"id\":1}\n",
        b"{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{}}\n",
        b"\xff\n",
    ] {
        let (stream, mut peer) = streams();
        let server = tokio::spawn(async move {
            discover(&mut peer).await;
            let _request = frame(&mut peer).await;
            peer.1.write_all(malformed).await.unwrap();
            peer.1.flush().await.unwrap();
            let mut remainder = String::new();
            let closed =
                tokio::time::timeout(Duration::from_secs(3), peer.0.read_line(&mut remainder))
                    .await;
            assert_eq!(
                closed.unwrap().unwrap(),
                0,
                "bad responses close client transport without replying or awaiting server EOF"
            );
        });
        let client = connect(stream, ClientLimits::default()).await.unwrap();
        let call = tokio::time::timeout(
            Duration::from_secs(2),
            client.call_typed::<_, Success, Failure>("inspect", &json!({}), &Shutdown::new()),
        )
        .await;
        let shutdown = client.shutdown().await;
        server.await.unwrap();
        assert_eq!(
            call.expect("malformed response must fail promptly")
                .unwrap_err()
                .kind(),
            ClientErrorKind::Protocol
        );
        assert_eq!(
            shutdown.unwrap_err().kind(),
            ClientErrorKind::Protocol,
            "original error survives owned drain"
        );
        assert_eq!(
            client
                .call_typed::<_, Success, Failure>("inspect", &json!({}), &Shutdown::new())
                .await
                .unwrap_err()
                .kind(),
            ClientErrorKind::Protocol,
            "later inspection retains the original failure, not generic closed state"
        );
    }
}

#[tokio::test]
async fn malformed_discovery_is_a_protocol_error_not_a_discovery_timeout() {
    let (stream, mut peer) = streams();
    let server = tokio::spawn(async move {
        let _request = frame(&mut peer).await;
        peer.1.write_all(b"{malformed}\n").await.unwrap();
        peer.1.flush().await.unwrap();
        let mut remaining = String::new();
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(3), peer.0.read_line(&mut remaining))
                .await
                .unwrap()
                .unwrap(),
            0
        );
    });
    let result = tokio::time::timeout(
        Duration::from_secs(2),
        connect(stream, ClientLimits::default()),
    )
    .await;
    server.await.unwrap();
    assert_eq!(
        result
            .expect("malformed discovery promptly rejected")
            .err()
            .unwrap()
            .kind(),
        ClientErrorKind::Protocol
    );
}

#[tokio::test]
async fn cancellation_sends_exact_request_notification_and_connection_recovers() {
    let (stream, mut peer) = streams();
    let cancel = Shutdown::new();
    let server_cancel = cancel.clone();
    let server = tokio::spawn(async move {
        discover(&mut peer).await;
        let request = frame(&mut peer).await;
        server_cancel.cancel();
        let cancellation = frame(&mut peer).await;
        assert_eq!(cancellation["method"], "notifications/cancelled");
        assert_eq!(cancellation["params"]["requestId"], request["id"]);
        // A late response must never satisfy the next request.
        write(&mut peer, json!({"jsonrpc":"2.0","id":request["id"],"result":{"structuredContent":{"answer":999}}})).await;
        let request = frame(&mut peer).await;
        write(
            &mut peer,
            json!({"jsonrpc":"2.0","id":request["id"],"result":{"structuredContent":{"answer":7}}}),
        )
        .await;
        let mut rest = String::new();
        peer.0.read_line(&mut rest).await.unwrap();
    });
    let client = connect(stream, ClientLimits::default()).await.unwrap();
    assert_eq!(
        client
            .call_typed::<_, Success, Failure>("inspect", &json!({}), &cancel)
            .await
            .unwrap_err()
            .kind(),
        ClientErrorKind::Cancelled
    );
    assert_eq!(
        client
            .call_typed::<_, Success, Failure>("inspect", &json!({}), &Shutdown::new())
            .await
            .unwrap(),
        ClientResult::Success(Success { answer: 7 })
    );
    client.shutdown().await.unwrap();
    server.await.unwrap();
}

#[tokio::test]
async fn request_drop_cancels_and_saturated_admission_does_not_queue() {
    let (stream, mut peer) = streams();
    let (seen_tx, seen_rx) = tokio::sync::oneshot::channel();
    let (cancelled_tx, cancelled_rx) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
        discover(&mut peer).await;
        let request = frame(&mut peer).await;
        seen_tx.send(()).unwrap();
        let cancellation = frame(&mut peer).await;
        assert_eq!(cancellation["method"], "notifications/cancelled");
        assert_eq!(cancellation["params"]["requestId"], request["id"]);
        cancelled_tx.send(()).unwrap();
        let mut rest = String::new();
        peer.0.read_line(&mut rest).await.unwrap();
        assert!(rest.is_empty());
    });
    let client = connect(stream, ClientLimits::new(4096, 1).unwrap())
        .await
        .unwrap();
    let input = json!({});
    let cancellation = Shutdown::new();
    let mut first =
        Box::pin(client.call_typed::<_, Success, Failure>("inspect", &input, &cancellation));
    tokio::select! {
        _ = seen_rx => {},
        result = &mut first => panic!("first call unexpectedly finished: {result:?}"),
    }
    assert_eq!(
        client
            .call_typed::<_, Success, Failure>("inspect", &input, &Shutdown::new())
            .await
            .unwrap_err()
            .kind(),
        ClientErrorKind::Busy
    );
    drop(first);
    tokio::time::timeout(Duration::from_secs(3), cancelled_rx)
        .await
        .unwrap()
        .unwrap();
    client.shutdown().await.unwrap();
    server.await.unwrap();
}

#[tokio::test]
async fn shutdown_cancels_pending_calls_and_is_idempotently_drained() {
    let (stream, mut peer) = streams();
    let (seen_tx, seen_rx) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
        discover(&mut peer).await;
        let _ = frame(&mut peer).await;
        seen_tx.send(()).unwrap();
        let mut rest = String::new();
        while peer.0.read_line(&mut rest).await.unwrap() != 0 {
            rest.clear();
        }
    });
    let client = connect(stream, ClientLimits::default()).await.unwrap();
    let input = json!({});
    let cancel = Shutdown::new();
    let mut call = Box::pin(client.call_typed::<_, Success, Failure>("inspect", &input, &cancel));
    tokio::select! { _ = seen_rx => {}, result = &mut call => panic!("unexpected call completion: {result:?}") }
    assert_eq!(
        client.shutdown().await.unwrap(),
        ServeExit::ShutdownRequested
    );
    assert_eq!(call.await.unwrap_err().kind(), ClientErrorKind::Cancelled);
    assert_eq!(
        client.shutdown().await.unwrap(),
        ServeExit::ShutdownRequested
    );
    assert_eq!(
        client
            .call_typed::<_, Success, Failure>("inspect", &input, &cancel)
            .await
            .unwrap_err()
            .kind(),
        ClientErrorKind::Closed
    );
    server.await.unwrap();
}

#[test]
fn validates_client_configuration() {
    let maximum = tokio::sync::Semaphore::MAX_PERMITS;

    assert!(ClientConfig::new(" ", "1").is_err());
    assert!(ClientConfig::new("client", "\n").is_err());
    assert!(ClientLimits::new(0, 1).is_err());
    assert!(ClientLimits::new(1, 0).is_err());
    assert!(ClientLimits::new(1, maximum).is_ok());
    assert!(ClientLimits::new(1, maximum + 1).is_err());
    assert!(ClientLimits::new(1, usize::MAX).is_err());
    assert_eq!(ClientLimits::new(17, 3).unwrap().max_frame_bytes(), 17);
}

#[tokio::test]
async fn protocol_error_code_survives_and_later_calls_recover() {
    let (stream, mut peer) = streams();
    let server = tokio::spawn(async move {
        discover(&mut peer).await;
        let request = frame(&mut peer).await;
        write(&mut peer, json!({"jsonrpc":"2.0","id":request["id"],"error":{"code":-32000,"message":"server busy","data":{"kind":"server_busy","retryable":true,"limit":1}}})).await;
        let request = frame(&mut peer).await;
        write(
            &mut peer,
            json!({"jsonrpc":"2.0","id":request["id"],"result":{"structuredContent":{"answer":2}}}),
        )
        .await;
        let mut rest = String::new();
        peer.0.read_line(&mut rest).await.unwrap();
    });
    let client = connect(stream, ClientLimits::default()).await.unwrap();
    let error = client
        .call_typed::<_, Success, Failure>("inspect", &json!({}), &Shutdown::new())
        .await
        .unwrap_err();
    assert_eq!(error.protocol_code(), Some(-32000));
    assert!(std::error::Error::source(&error).is_some());
    assert_eq!(
        client
            .call_typed::<_, Success, Failure>("inspect", &json!({}), &Shutdown::new())
            .await
            .unwrap(),
        ClientResult::Success(Success { answer: 2 })
    );
    client.shutdown().await.unwrap();
    server.await.unwrap();
}

#[tokio::test]
async fn concurrent_responses_are_correlated_without_order_assumptions() {
    let (stream, mut peer) = streams();
    let server = tokio::spawn(async move {
        discover(&mut peer).await;
        let first = frame(&mut peer).await;
        let second = frame(&mut peer).await;
        assert_ne!(first["id"], second["id"]);
        for request in [second, first] {
            write(&mut peer, json!({"jsonrpc":"2.0","id":request["id"],"result":{"structuredContent":{"answer":request["params"]["arguments"]["number"]}}})).await;
        }
        let mut rest = String::new();
        peer.0.read_line(&mut rest).await.unwrap();
    });
    let client = connect(stream, ClientLimits::default()).await.unwrap();
    let one = json!({"number":1});
    let two = json!({"number":2});
    let cancel = Shutdown::new();
    let (one, two) = tokio::join!(
        client.call_typed::<_, Success, Failure>("inspect", &one, &cancel),
        client.call_typed::<_, Success, Failure>("inspect", &two, &cancel)
    );
    assert_eq!(one.unwrap(), ClientResult::Success(Success { answer: 1 }));
    assert_eq!(two.unwrap(), ClientResult::Success(Success { answer: 2 }));
    client.shutdown().await.unwrap();
    server.await.unwrap();
}

#[tokio::test]
async fn arguments_are_validated_before_any_call_is_sent() {
    let (stream, mut peer) = streams();
    let server = tokio::spawn(async move {
        discover(&mut peer).await;
        let mut rest = String::new();
        assert_eq!(peer.0.read_line(&mut rest).await.unwrap(), 0);
    });
    let client = connect(stream, ClientLimits::default()).await.unwrap();
    for (name, input) in [("inspect", json!([1, 2])), ("bad tool name", json!({}))] {
        assert_eq!(
            client
                .call_typed::<_, Success, Failure>(name, &input, &Shutdown::new())
                .await
                .unwrap_err()
                .kind(),
            ClientErrorKind::InvalidInput
        );
    }
    let cancelled = Shutdown::new();
    cancelled.cancel();
    assert_eq!(
        client
            .call_typed::<_, Success, Failure>("inspect", &json!({}), &cancelled)
            .await
            .unwrap_err()
            .kind(),
        ClientErrorKind::Cancelled
    );
    client.shutdown().await.unwrap();
    server.await.unwrap();
}

#[tokio::test]
async fn response_frame_limit_is_exact_and_overflow_survives_shutdown() {
    for extra in [0, 1] {
        let (stream, mut peer) = streams();
        let response =
            json!({"jsonrpc":"2.0","id":1,"result":{"structuredContent":{"text":"x".repeat(600)}}});
        let limit = serde_json::to_vec(&response).unwrap().len();
        let server = tokio::spawn(async move {
            discover(&mut peer).await;
            let request = frame(&mut peer).await;
            // Numeric IDs are not public client input. The fake server echoes
            // exactly the observed ID and measures the actual frame below.
            let response = json!({"jsonrpc":"2.0","id":request["id"],"result":{"structuredContent":{"text":"x".repeat(600 + extra)}}});
            assert_eq!(serde_json::to_vec(&response).unwrap().len(), limit + extra);
            write(&mut peer, response).await;
            let mut rest = String::new();
            peer.0.read_line(&mut rest).await.unwrap();
        });
        let client = connect(stream, ClientLimits::new(limit, 1).unwrap())
            .await
            .unwrap();
        let result = client
            .call_typed::<_, Value, Failure>("inspect", &json!({}), &Shutdown::new())
            .await;
        if extra == 0 {
            assert_eq!(
                result.unwrap(),
                ClientResult::Success(json!({"text":"x".repeat(600)}))
            );
            client.shutdown().await.unwrap();
        } else {
            assert_eq!(result.unwrap_err().kind(), ClientErrorKind::FrameLimit);
            assert_eq!(
                client.shutdown().await.unwrap_err().kind(),
                ClientErrorKind::FrameLimit
            );
        }
        server.await.unwrap();
    }
}

#[tokio::test]
async fn caller_cancels_discovery_without_an_initialize_or_owned_transport_leak() {
    let (stream, mut peer) = streams();
    let cancellation = Shutdown::new();
    let trigger = cancellation.clone();
    let server = tokio::spawn(async move {
        let request = frame(&mut peer).await;
        assert_eq!(request["method"], "server/discover");
        trigger.cancel();
        let mut rest = String::new();
        assert_eq!(peer.0.read_line(&mut rest).await.unwrap(), 0);
    });
    let (reader, writer) = tokio::io::split(stream);
    let error = Client::connect_io(
        ClientConfig::new("fixture", "1").unwrap(),
        reader,
        writer,
        cancellation,
    )
    .await
    .err()
    .unwrap();
    assert_eq!(error.kind(), ClientErrorKind::Cancelled);
    server.await.unwrap();
}

struct StalledWriter {
    inner: WriteHalf<DuplexStream>,
    stall: std::sync::Arc<std::sync::atomic::AtomicBool>,
    entered: std::sync::Arc<tokio::sync::Notify>,
    released: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl tokio::io::AsyncWrite for StalledWriter {
    fn poll_write(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        bytes: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        if self.stall.load(std::sync::atomic::Ordering::SeqCst) {
            self.entered.notify_one();
            std::task::Poll::Pending
        } else {
            std::pin::Pin::new(&mut self.inner).poll_write(cx, bytes)
        }
    }
    fn poll_flush(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.inner).poll_flush(cx)
    }
    fn poll_shutdown(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

impl Drop for StalledWriter {
    fn drop(&mut self) {
        self.released
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

#[tokio::test]
async fn interrupted_shutdown_wait_still_drains_a_stalled_transport_writer() {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    let (stream, mut peer) = streams();
    let (reader, writer) = tokio::io::split(stream);
    let stall = Arc::new(AtomicBool::new(false));
    let entered = Arc::new(tokio::sync::Notify::new());
    let released = Arc::new(AtomicBool::new(false));
    let writer = StalledWriter {
        inner: writer,
        stall: Arc::clone(&stall),
        entered: Arc::clone(&entered),
        released: Arc::clone(&released),
    };
    let server = tokio::spawn(async move {
        discover(&mut peer).await;
        let mut rest = String::new();
        assert_eq!(peer.0.read_line(&mut rest).await.unwrap(), 0);
    });
    let client = Client::connect_io(
        ClientConfig::new("fixture", "1").unwrap(),
        reader,
        writer,
        Shutdown::new(),
    )
    .await
    .unwrap();
    stall.store(true, Ordering::SeqCst);
    let input = json!({});
    let cancellation = Shutdown::new();
    let mut call =
        Box::pin(client.call_typed::<_, Success, Failure>("inspect", &input, &cancellation));
    tokio::select! { _ = entered.notified() => {}, result = &mut call => panic!("unexpected completion: {result:?}") }
    let mut first_wait = Box::pin(client.shutdown());
    assert!(
        std::future::poll_fn(|cx| std::task::Poll::Ready(first_wait.as_mut().poll(cx)))
            .await
            .is_pending()
    );
    drop(first_wait);
    tokio::time::timeout(Duration::from_secs(3), client.shutdown())
        .await
        .expect("shutdown must release a stalled writer without remote progress")
        .unwrap();
    assert!(
        released.load(Ordering::SeqCst),
        "shutdown returned while a cancelled send task still owned the writer"
    );
    assert_eq!(call.await.unwrap_err().kind(), ClientErrorKind::Cancelled);
    server.await.unwrap();
}
