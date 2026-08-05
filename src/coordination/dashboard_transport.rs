use std::{fmt, future::Future, net::SocketAddr, sync::Arc, time::Duration};

use serde::Serialize;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::Semaphore,
    task::{JoinHandle, JoinSet},
    time::timeout,
};

const MAX_CONNECTION_WORKERS: usize = 32;
const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_BODY_BYTES: usize = 64 * 1024;
const MAX_OUTPUT_BYTES: usize = 1024 * 1024;
const READ_TIMEOUT: Duration = Duration::from_secs(2);
const RESPONSE_WRITE_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug)]
pub(super) struct DashboardTransport {
    local_address: SocketAddr,
    #[cfg(test)]
    permits: Arc<Semaphore>,
    supervisor: Option<JoinHandle<()>>,
}

impl DashboardTransport {
    pub(super) async fn bind<F, Fut>(
        address: SocketAddr,
        route: F,
    ) -> Result<Self, DashboardServerError>
    where
        F: Fn(HttpRequest) -> Fut + Clone + Send + Sync + 'static,
        Fut: Future<Output = HttpResponse> + Send + 'static,
    {
        if !address.ip().is_loopback() {
            return Err(DashboardServerError::NonLoopback(address));
        }
        let listener = TcpListener::bind(address)
            .await
            .map_err(|source| DashboardServerError::Bind { address, source })?;
        let local_address = listener
            .local_addr()
            .map_err(DashboardServerError::LocalAddress)?;
        let permits = Arc::new(Semaphore::new(MAX_CONNECTION_WORKERS));
        let supervisor_permits = permits.clone();
        let supervisor = tokio::spawn(async move {
            supervise_connections(listener, route, supervisor_permits).await;
        });
        Ok(Self {
            local_address,
            #[cfg(test)]
            permits,
            supervisor: Some(supervisor),
        })
    }

    pub(super) const fn local_address(&self) -> SocketAddr {
        self.local_address
    }

    #[cfg(test)]
    pub(super) async fn shutdown(mut self) -> usize {
        if let Some(supervisor) = self.supervisor.take() {
            supervisor.abort();
            let _ = supervisor.await;
        }
        self.permits.available_permits()
    }
}

impl Drop for DashboardTransport {
    fn drop(&mut self) {
        if let Some(supervisor) = self.supervisor.take() {
            supervisor.abort();
        }
    }
}

async fn supervise_connections<F, Fut>(listener: TcpListener, route: F, permits: Arc<Semaphore>)
where
    F: Fn(HttpRequest) -> Fut + Clone + Send + Sync + 'static,
    Fut: Future<Output = HttpResponse> + Send + 'static,
{
    let mut workers = JoinSet::new();
    loop {
        tokio::select! {
            completed = workers.join_next(), if !workers.is_empty() => {
                let _ = completed;
            }
            accepted = listener.accept() => {
                let Ok((mut stream, peer)) = accepted else {
                    break;
                };
                if !peer.ip().is_loopback() {
                    continue;
                }
                let Ok(permit) = permits.clone().try_acquire_owned() else {
                    let _ = write_overload(&mut stream).await;
                    continue;
                };
                let route = route.clone();
                workers.spawn(async move {
                    let _permit = permit;
                    let _ = serve_connection(stream, route).await;
                });
            }
        }
    }
    workers.shutdown().await;
}

async fn serve_connection<F, Fut>(mut stream: TcpStream, route: F) -> Result<(), std::io::Error>
where
    F: Fn(HttpRequest) -> Fut,
    Fut: Future<Output = HttpResponse>,
{
    let request = match read_request(&mut stream).await {
        Ok(request) => request,
        Err(failure) => return write_failure(&mut stream, failure).await,
    };
    let is_head = request.method == "HEAD";
    let response = route(request).await;
    write_response(&mut stream, response, is_head).await
}

#[derive(Debug)]
pub(super) struct HttpRequest {
    pub(super) method: String,
    pub(super) path: String,
    pub(super) query: Vec<(String, String)>,
    pub(super) content_type: Option<String>,
    pub(super) body: Vec<u8>,
}

#[derive(Debug)]
pub(super) struct HttpResponse {
    status: u16,
    reason: &'static str,
    content_type: &'static str,
    body: Vec<u8>,
}

impl HttpResponse {
    pub(super) fn text(
        status: u16,
        reason: &'static str,
        content_type: &'static str,
        body: &str,
    ) -> Self {
        Self {
            status,
            reason,
            content_type,
            body: body.as_bytes().to_vec(),
        }
    }

    pub(super) fn json<T: Serialize>(status: u16, reason: &'static str, value: &T) -> Self {
        let body = serde_json::to_vec(value)
            .unwrap_or_else(|_| br#"{"code":"serialization_error","message":"response serialization failed","retryable":false}"#.to_vec());
        if body.len() > MAX_OUTPUT_BYTES {
            return Self {
                status: 507,
                reason: "Insufficient Storage",
                content_type: "application/json; charset=utf-8",
                body: br#"{"code":"output_limit","message":"response exceeds the dashboard output limit","retryable":false}"#.to_vec(),
            };
        }
        Self {
            status,
            reason,
            content_type: "application/json; charset=utf-8",
            body,
        }
    }
}

#[derive(Debug)]
struct RequestFailure {
    status: u16,
    reason: &'static str,
    code: &'static str,
    message: String,
}

async fn read_request(stream: &mut TcpStream) -> Result<HttpRequest, RequestFailure> {
    let (mut bytes, header_end) = read_headers(stream).await?;
    let parsed = parse_headers(&bytes[..header_end])?;
    read_body(stream, &mut bytes, header_end, parsed.content_length).await?;
    let (path, raw_query) = parsed
        .target
        .split_once('?')
        .map_or((parsed.target.as_str(), ""), |(path, query)| (path, query));
    Ok(HttpRequest {
        method: parsed.method,
        path: path.to_owned(),
        query: parse_query(raw_query)?,
        content_type: parsed.content_type,
        body: bytes[header_end..].to_vec(),
    })
}

async fn read_headers(stream: &mut TcpStream) -> Result<(Vec<u8>, usize), RequestFailure> {
    let mut bytes = Vec::new();
    let mut chunk = [0_u8; 4096];
    loop {
        if bytes.len() > MAX_HEADER_BYTES {
            return Err(request_failure(
                431,
                "Request Header Fields Too Large",
                "header_limit",
                "request headers exceed the dashboard limit",
            ));
        }
        let read = timeout(READ_TIMEOUT, stream.read(&mut chunk))
            .await
            .map_err(|_| request_failure(408, "Request Timeout", "timeout", "request timed out"))?
            .map_err(|_| {
                request_failure(
                    400,
                    "Bad Request",
                    "read_error",
                    "request could not be read",
                )
            })?;
        if read == 0 {
            return Err(request_failure(
                400,
                "Bad Request",
                "incomplete_request",
                "request headers are incomplete",
            ));
        }
        bytes.extend_from_slice(&chunk[..read]);
        if let Some(position) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
            return Ok((bytes, position + 4));
        }
    }
}

#[derive(Debug)]
struct ParsedHeaders {
    method: String,
    target: String,
    content_length: usize,
    content_type: Option<String>,
}

fn parse_headers(bytes: &[u8]) -> Result<ParsedHeaders, RequestFailure> {
    let header = std::str::from_utf8(bytes)
        .map_err(|_| {
            request_failure(
                400,
                "Bad Request",
                "invalid_headers",
                "request headers must be UTF-8",
            )
        })?
        .to_owned();
    let mut lines = header[..header.len() - 4].split("\r\n");
    let mut request_line = lines.next().unwrap_or_default().split_whitespace();
    let method = request_line.next().unwrap_or_default().to_owned();
    let target = request_line.next().unwrap_or_default().to_owned();
    let version = request_line.next().unwrap_or_default();
    if request_line.next().is_some()
        || method.is_empty()
        || target.is_empty()
        || version != "HTTP/1.1"
    {
        return Err(request_failure(
            400,
            "Bad Request",
            "invalid_request_line",
            "request line is invalid",
        ));
    }
    validate_target(&target)?;

    let mut content_length = None;
    let mut content_type = None;
    for line in lines {
        let (name, value) = line.split_once(':').ok_or_else(|| {
            request_failure(
                400,
                "Bad Request",
                "invalid_header",
                "request header is invalid",
            )
        })?;
        let name = name.trim().to_ascii_lowercase();
        let value = value.trim();
        match name.as_str() {
            "content-length" => {
                if content_length.is_some() {
                    return Err(request_failure(
                        400,
                        "Bad Request",
                        "duplicate_content_length",
                        "content-length must appear at most once",
                    ));
                }
                content_length = Some(value.parse::<usize>().map_err(|_| {
                    request_failure(
                        400,
                        "Bad Request",
                        "invalid_content_length",
                        "content-length is invalid",
                    )
                })?);
            }
            "content-type" => content_type = Some(value.to_owned()),
            "transfer-encoding" => {
                return Err(request_failure(
                    400,
                    "Bad Request",
                    "unsupported_transfer_encoding",
                    "transfer encoding is not supported",
                ));
            }
            _ => {}
        }
    }
    let content_length = content_length.unwrap_or(0);
    if content_length > MAX_BODY_BYTES {
        return Err(request_failure(
            413,
            "Content Too Large",
            "body_limit",
            "request body exceeds the dashboard limit",
        ));
    }
    Ok(ParsedHeaders {
        method,
        target,
        content_length,
        content_type,
    })
}

fn validate_target(target: &str) -> Result<(), RequestFailure> {
    if target.len() > 4096 || !target.starts_with('/') {
        return Err(request_failure(
            414,
            "URI Too Long",
            "target_limit",
            "request target is invalid or too long",
        ));
    }
    let raw_path = target.split('?').next().unwrap_or_default();
    let lower_path = raw_path.to_ascii_lowercase();
    if raw_path.contains("..")
        || raw_path.contains('\\')
        || lower_path.contains("%2f")
        || lower_path.contains("%5c")
        || raw_path.contains('%')
    {
        return Err(request_failure(
            400,
            "Bad Request",
            "invalid_path",
            "request path is not canonical",
        ));
    }
    Ok(())
}

async fn read_body(
    stream: &mut TcpStream,
    bytes: &mut Vec<u8>,
    header_end: usize,
    content_length: usize,
) -> Result<(), RequestFailure> {
    let mut chunk = [0_u8; 4096];
    while bytes.len() - header_end < content_length {
        let read = timeout(READ_TIMEOUT, stream.read(&mut chunk))
            .await
            .map_err(|_| request_failure(408, "Request Timeout", "timeout", "request timed out"))?
            .map_err(|_| {
                request_failure(
                    400,
                    "Bad Request",
                    "read_error",
                    "request could not be read",
                )
            })?;
        if read == 0 {
            return Err(request_failure(
                400,
                "Bad Request",
                "incomplete_body",
                "request body is incomplete",
            ));
        }
        bytes.extend_from_slice(&chunk[..read]);
    }
    if bytes.len() - header_end != content_length {
        return Err(request_failure(
            400,
            "Bad Request",
            "body_length_mismatch",
            "request body length does not match content-length",
        ));
    }
    Ok(())
}

fn parse_query(query: &str) -> Result<Vec<(String, String)>, RequestFailure> {
    if query.len() > 4096 {
        return Err(request_failure(
            414,
            "URI Too Long",
            "query_limit",
            "query string exceeds the dashboard limit",
        ));
    }
    if query.is_empty() {
        return Ok(Vec::new());
    }
    query
        .split('&')
        .map(|part| {
            let (name, value) = part.split_once('=').unwrap_or((part, ""));
            Ok((percent_decode(name)?, percent_decode(value)?))
        })
        .collect()
}

fn percent_decode(value: &str) -> Result<String, RequestFailure> {
    let mut output = Vec::with_capacity(value.len());
    let bytes = value.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' if index + 2 < bytes.len() => {
                let high = hex(bytes[index + 1]).ok_or_else(invalid_percent)?;
                let low = hex(bytes[index + 2]).ok_or_else(invalid_percent)?;
                output.push((high << 4) | low);
                index += 3;
            }
            b'%' => return Err(invalid_percent()),
            b'+' => {
                output.push(b' ');
                index += 1;
            }
            byte => {
                output.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(output).map_err(|_| invalid_percent())
}

const fn hex(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        b'A'..=b'F' => Some(value - b'A' + 10),
        _ => None,
    }
}

fn invalid_percent() -> RequestFailure {
    request_failure(
        400,
        "Bad Request",
        "invalid_encoding",
        "query string encoding is invalid",
    )
}

fn request_failure(
    status: u16,
    reason: &'static str,
    code: &'static str,
    message: &str,
) -> RequestFailure {
    RequestFailure {
        status,
        reason,
        code,
        message: message.to_owned(),
    }
}

#[derive(Serialize)]
struct FailureBody<'a> {
    code: &'static str,
    message: &'a str,
    retryable: bool,
}

async fn write_failure(
    stream: &mut TcpStream,
    request_error: RequestFailure,
) -> Result<(), std::io::Error> {
    write_response(
        stream,
        HttpResponse::json(
            request_error.status,
            request_error.reason,
            &FailureBody {
                code: request_error.code,
                message: &request_error.message,
                retryable: false,
            },
        ),
        false,
    )
    .await
}

async fn write_overload(stream: &mut TcpStream) -> Result<(), std::io::Error> {
    let response = HttpResponse::json(
        503,
        "Service Unavailable",
        &FailureBody {
            code: "connection_limit",
            message: "dashboard connection capacity is exhausted",
            retryable: true,
        },
    );
    timeout(
        RESPONSE_WRITE_TIMEOUT,
        write_response(stream, response, false),
    )
    .await
    .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "response write timed out"))?
}

async fn write_response(
    stream: &mut TcpStream,
    response: HttpResponse,
    is_head: bool,
) -> Result<(), std::io::Error> {
    let headers = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store, max-age=0\r\nContent-Security-Policy: default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; connect-src 'self'; img-src 'self' data:; base-uri 'none'; form-action 'self'; frame-ancestors 'none'; object-src 'none'\r\nCross-Origin-Opener-Policy: same-origin\r\nCross-Origin-Resource-Policy: same-origin\r\nPermissions-Policy: camera=(), microphone=(), geolocation=(), payment=(), usb=()\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nAllow: GET, HEAD, POST\r\nConnection: close\r\n\r\n",
        response.status,
        response.reason,
        response.content_type,
        response.body.len()
    );
    stream.write_all(headers.as_bytes()).await?;
    if !is_head {
        stream.write_all(&response.body).await?;
    }
    stream.shutdown().await
}

#[derive(Debug)]
pub(super) enum DashboardServerError {
    NonLoopback(SocketAddr),
    Bind {
        address: SocketAddr,
        source: std::io::Error,
    },
    LocalAddress(std::io::Error),
}

impl fmt::Display for DashboardServerError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonLoopback(address) => {
                write!(
                    formatter,
                    "coordination dashboard address {address} is not loopback"
                )
            }
            Self::Bind { address, source } => {
                write!(
                    formatter,
                    "failed to bind coordination dashboard at {address}: {source}"
                )
            }
            Self::LocalAddress(source) => {
                write!(
                    formatter,
                    "failed to inspect coordination dashboard address: {source}"
                )
            }
        }
    }
}

impl std::error::Error for DashboardServerError {}

#[cfg(test)]
mod tests {
    use std::{
        net::{IpAddr, Ipv4Addr, SocketAddr},
        time::Duration,
    };

    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpStream,
        time::timeout,
    };

    use super::{
        super::{dashboard::DashboardServer, store::CoordinationStore},
        MAX_CONNECTION_WORKERS,
    };

    const TEST_WATCHDOG: Duration = Duration::from_secs(5);

    async fn connect_partial(address: SocketAddr) -> TcpStream {
        let mut stream = TcpStream::connect(address)
            .await
            .expect("partial connection");
        stream
            .write_all(b"GET /healthz HTTP/1.1\r\n")
            .await
            .expect("partial request");
        stream
    }

    async fn complete_health_request(address: SocketAddr) -> Vec<u8> {
        let mut stream = TcpStream::connect(address)
            .await
            .expect("health connection");
        stream
            .write_all(b"GET /healthz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .await
            .expect("health request");
        read_closed_response(&mut stream).await
    }

    async fn read_closed_response(stream: &mut TcpStream) -> Vec<u8> {
        let mut response = Vec::new();
        let mut chunk = [0_u8; 2048];
        loop {
            match stream.read(&mut chunk).await {
                Ok(0) => break,
                Ok(read) => response.extend_from_slice(&chunk[..read]),
                Err(error)
                    if error.kind() == std::io::ErrorKind::ConnectionReset
                        && !response.is_empty() =>
                {
                    break;
                }
                Err(error) => panic!("health response and closure: {error}"),
            }
        }
        response
    }

    async fn saturated_server() -> (DashboardServer, SocketAddr, Vec<TcpStream>) {
        let store = CoordinationStore::open_memory().await.expect("store");
        let server =
            DashboardServer::bind(store, SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0))
                .await
                .expect("dashboard");
        let address = server.info().binding.parse().expect("dashboard address");
        let mut partial_requests = Vec::with_capacity(MAX_CONNECTION_WORKERS);
        for _ in 0..MAX_CONNECTION_WORKERS {
            partial_requests.push(connect_partial(address).await);
        }
        let saturation = complete_health_request(address).await;
        assert!(
            saturation.starts_with(b"HTTP/1.1 503 Service Unavailable\r\n"),
            "partial requests did not observably occupy every connection permit"
        );
        (server, address, partial_requests)
    }

    #[tokio::test]
    async fn saturation_returns_bounded_overload_without_spawning() {
        timeout(TEST_WATCHDOG, async {
            let store = CoordinationStore::open_memory().await.expect("store");
            let server =
                DashboardServer::bind(store, SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0))
                    .await
                    .expect("dashboard");
            let address = server.info().binding.parse().expect("dashboard address");
            let mut partial_requests = Vec::with_capacity(MAX_CONNECTION_WORKERS);
            for _ in 0..MAX_CONNECTION_WORKERS {
                partial_requests.push(connect_partial(address).await);
            }

            let response = complete_health_request(address).await;
            let response = String::from_utf8(response).expect("UTF-8 overload response");
            assert!(
                response.starts_with("HTTP/1.1 503 Service Unavailable\r\n"),
                "the connection beyond the 32-worker budget was admitted: {response}"
            );
            assert!(response.contains("\r\nConnection: close\r\n"));
            assert!(response.len() < 2048, "overload response was not bounded");

            drop(partial_requests);
        })
        .await
        .expect("saturation watchdog expired before the overload response and closure");
    }

    #[tokio::test]
    async fn shutdown_closes_workers_and_releases_capacity() {
        timeout(TEST_WATCHDOG, async {
            let store = CoordinationStore::open_memory().await.expect("store");
            let server =
                DashboardServer::bind(store, SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0))
                    .await
                    .expect("dashboard");
            let address = server.info().binding.parse().expect("dashboard address");
            let mut partial_request = connect_partial(address).await;

            let readiness = complete_health_request(address).await;
            assert!(
                readiness.starts_with(b"HTTP/1.1 200 OK\r\n"),
                "readiness request did not prove the earlier partial request was accepted"
            );

            let released = server.shutdown().await;
            assert_eq!(released, MAX_CONNECTION_WORKERS);
            let mut remaining = Vec::new();
            partial_request
                .read_to_end(&mut remaining)
                .await
                .expect("shutdown connection read");
            assert!(
                remaining.is_empty(),
                "shutdown worker wrote an unexpected response"
            );
        })
        .await
        .expect("shutdown watchdog expired before accepted workers closed");
    }

    #[tokio::test]
    async fn dropping_server_closes_owned_connection_workers() {
        timeout(TEST_WATCHDOG, async {
            let store = CoordinationStore::open_memory().await.expect("store");
            let server =
                DashboardServer::bind(store, SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0))
                    .await
                    .expect("dashboard");
            let address = server.info().binding.parse().expect("dashboard address");
            let mut partial_request = connect_partial(address).await;

            let readiness = complete_health_request(address).await;
            assert!(readiness.starts_with(b"HTTP/1.1 200 OK\r\n"));
            drop(server);

            let mut remaining = Vec::new();
            partial_request
                .read_to_end(&mut remaining)
                .await
                .expect("dropped-server connection read");
            assert!(remaining.is_empty());
        })
        .await
        .expect("drop watchdog expired while an owned connection worker remained alive");
    }

    #[tokio::test]
    async fn successful_response_releases_connection_capacity() {
        timeout(TEST_WATCHDOG, async {
            let (_server, address, mut partial_requests) = saturated_server().await;
            let mut completing = partial_requests.swap_remove(0);
            completing
                .write_all(b"Host: localhost\r\nConnection: close\r\n\r\n")
                .await
                .expect("complete admitted request");
            let completed = read_closed_response(&mut completing).await;
            assert!(completed.starts_with(b"HTTP/1.1 200 OK\r\n"));

            let admitted = complete_health_request(address).await;
            assert!(
                admitted.starts_with(b"HTTP/1.1 200 OK\r\n"),
                "successful cleanup did not make its permit reusable"
            );
        })
        .await
        .expect("success-release watchdog expired before capacity became reusable");
    }

    #[tokio::test]
    async fn parse_failure_releases_connection_capacity() {
        timeout(TEST_WATCHDOG, async {
            let (_server, address, mut partial_requests) = saturated_server().await;
            let mut failing = partial_requests.swap_remove(0);
            failing
                .write_all(b"invalid-header\r\n\r\n")
                .await
                .expect("complete malformed request");
            let failure = read_closed_response(&mut failing).await;
            assert!(failure.starts_with(b"HTTP/1.1 400 Bad Request\r\n"));

            let admitted = complete_health_request(address).await;
            assert!(
                admitted.starts_with(b"HTTP/1.1 200 OK\r\n"),
                "parse-error cleanup did not make its permit reusable"
            );
        })
        .await
        .expect("parse-release watchdog expired before capacity became reusable");
    }

    #[tokio::test]
    async fn cancelled_connection_releases_connection_capacity() {
        timeout(TEST_WATCHDOG, async {
            let (_server, address, mut partial_requests) = saturated_server().await;
            drop(partial_requests.swap_remove(0));

            let admitted = loop {
                let response = complete_health_request(address).await;
                if response.starts_with(b"HTTP/1.1 200 OK\r\n") {
                    break response;
                }
                assert!(
                    response.starts_with(b"HTTP/1.1 503 Service Unavailable\r\n"),
                    "cancelled-connection probe returned an unexpected response"
                );
            };
            assert!(admitted.starts_with(b"HTTP/1.1 200 OK\r\n"));
        })
        .await
        .expect("cancellation-release watchdog expired before capacity became reusable");
    }
}
