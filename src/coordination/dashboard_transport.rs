use std::{fmt, future::Future, net::SocketAddr, sync::Arc, time::Duration};

use serde::Serialize;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::Semaphore,
    task::{JoinHandle, JoinSet},
    time::{Instant, timeout_at},
};

#[cfg(test)]
use tokio::sync::Notify;

#[cfg(test)]
use std::sync::atomic::{AtomicBool, Ordering};

const MAX_CONNECTION_WORKERS: usize = 32;
const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_BODY_BYTES: usize = 64 * 1024;
const MAX_OUTPUT_BYTES: usize = 1024 * 1024;
const REQUEST_DEADLINE: Duration = Duration::from_secs(2);
const RESPONSE_WRITE_TIMEOUT: Duration = Duration::from_secs(2);

#[cfg(test)]
#[derive(Debug, Default)]
struct ResponseWriteProbe {
    started: Notify,
    started_flag: AtomicBool,
}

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
                let request_deadline = Instant::now() + REQUEST_DEADLINE;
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
                    let _ = serve_connection(stream, route, request_deadline).await;
                });
            }
        }
    }
    workers.shutdown().await;
}

async fn serve_connection<F, Fut>(
    mut stream: TcpStream,
    route: F,
    request_deadline: Instant,
) -> Result<(), std::io::Error>
where
    F: Fn(HttpRequest) -> Fut,
    Fut: Future<Output = HttpResponse>,
{
    let request = match read_request(&mut stream, request_deadline).await {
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
    #[cfg(test)]
    writer_probe: Option<Arc<ResponseWriteProbe>>,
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
            #[cfg(test)]
            writer_probe: None,
        }
    }

    pub(super) fn json<T: Serialize>(status: u16, reason: &'static str, value: &T) -> Self {
        let body = serde_json::to_vec(value)
            .unwrap_or_else(|_| br#"{"code":"serialization_error","message":"response serialization failed","retryable":false}"#.to_vec());
        Self::owned_json(status, reason, body)
    }

    pub(super) fn owned_json(status: u16, reason: &'static str, body: Vec<u8>) -> Self {
        if body.len() > MAX_OUTPUT_BYTES {
            return Self {
                status: 507,
                reason: "Insufficient Storage",
                content_type: "application/json; charset=utf-8",
                body: br#"{"code":"output_limit","message":"response exceeds the dashboard output limit","retryable":false}"#.to_vec(),
                #[cfg(test)]
                writer_probe: None,
            };
        }
        Self {
            status,
            reason,
            content_type: "application/json; charset=utf-8",
            body,
            #[cfg(test)]
            writer_probe: None,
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

async fn read_request(
    stream: &mut TcpStream,
    deadline: Instant,
) -> Result<HttpRequest, RequestFailure> {
    let (mut bytes, header_end) = read_headers(stream, deadline).await?;
    let parsed = parse_headers(&bytes[..header_end])?;
    read_body(
        stream,
        &mut bytes,
        header_end,
        parsed.content_length,
        deadline,
    )
    .await?;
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

async fn read_headers(
    stream: &mut TcpStream,
    deadline: Instant,
) -> Result<(Vec<u8>, usize), RequestFailure> {
    let mut bytes = Vec::new();
    let mut chunk = [0_u8; 4096];
    loop {
        if let Some(position) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
            let header_end = position + 4;
            if header_end <= MAX_HEADER_BYTES {
                return Ok((bytes, header_end));
            }
        }
        let remaining = MAX_HEADER_BYTES - bytes.len();
        if remaining == 0 {
            return Err(request_failure(
                431,
                "Request Header Fields Too Large",
                "header_limit",
                "request headers exceed the dashboard limit",
            ));
        }
        let read_limit = remaining.min(chunk.len());
        let read = timeout_at(deadline, stream.read(&mut chunk[..read_limit]))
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
    deadline: Instant,
) -> Result<(), RequestFailure> {
    let mut chunk = [0_u8; 4096];
    if bytes.len() - header_end > content_length {
        return Err(request_failure(
            400,
            "Bad Request",
            "body_length_mismatch",
            "request body length does not match content-length",
        ));
    }
    while bytes.len() - header_end < content_length {
        let remaining = content_length - (bytes.len() - header_end);
        let read_limit = remaining.min(chunk.len());
        let read = timeout_at(deadline, stream.read(&mut chunk[..read_limit]))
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
    write_response(stream, response, false).await
}

async fn write_response(
    stream: &mut TcpStream,
    response: HttpResponse,
    is_head: bool,
) -> Result<(), std::io::Error> {
    let deadline = Instant::now() + RESPONSE_WRITE_TIMEOUT;
    #[cfg(test)]
    if let Some(writer_probe) = &response.writer_probe {
        writer_probe.started_flag.store(true, Ordering::Release);
        writer_probe.started.notify_one();
    }
    timeout_at(deadline, async {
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
    })
    .await
    .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "response write timed out"))?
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
        sync::Arc,
        time::{Duration, Instant},
    };

    use tokio::{
        io::{AsyncRead, AsyncReadExt, AsyncWriteExt},
        net::{TcpSocket, TcpStream},
        sync::{Notify, Semaphore, mpsc},
        time::timeout,
    };

    use super::{
        super::{dashboard::DashboardServer, store::CoordinationStore},
        DashboardTransport, HttpResponse, MAX_BODY_BYTES, MAX_CONNECTION_WORKERS, MAX_HEADER_BYTES,
        MAX_OUTPUT_BYTES, REQUEST_DEADLINE, RESPONSE_WRITE_TIMEOUT, supervise_connections,
    };

    const TEST_WATCHDOG: Duration = REQUEST_DEADLINE.saturating_mul(3);
    const SOCKET_BUFFER_REQUEST: u32 = 4 * 1024;
    const WRITE_RELEASE_WATCHDOG_MARGIN: Duration = Duration::from_secs(1);
    const WRITE_FIXTURE_WATCHDOG_MARGIN: Duration = Duration::from_secs(3);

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

    async fn read_closed_response(stream: &mut (impl AsyncRead + Unpin)) -> Vec<u8> {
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

    fn header_request(total_header_bytes: usize) -> Vec<u8> {
        let prefix = b"GET /healthz HTTP/1.1\r\nHost: localhost\r\nX-Fill: ";
        let suffix = b"\r\n\r\n";
        let fill = total_header_bytes
            .checked_sub(prefix.len() + suffix.len())
            .expect("header boundary can contain the fixed request fields");
        let mut request = Vec::with_capacity(total_header_bytes);
        request.extend_from_slice(prefix);
        request.resize(request.len() + fill, b'a');
        request.extend_from_slice(suffix);
        assert_eq!(request.len(), total_header_bytes);
        request
    }

    async fn complete_request(address: SocketAddr, request: &[u8]) -> Vec<u8> {
        let mut stream = TcpStream::connect(address).await.expect("connection");
        stream.write_all(request).await.expect("complete request");
        read_closed_response(&mut stream).await
    }

    async fn saturated_server() -> (DashboardServer, SocketAddr, Vec<TcpStream>) {
        let store = CoordinationStore::open_memory_isolated()
            .await
            .expect("store");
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
            let store = CoordinationStore::open_memory_isolated()
                .await
                .expect("store");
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
            let store = CoordinationStore::open_memory_isolated()
                .await
                .expect("store");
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
            let store = CoordinationStore::open_memory_isolated()
                .await
                .expect("store");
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
    async fn header_limit_accepts_exact_boundary_and_rejects_next_byte() {
        timeout(TEST_WATCHDOG, async {
            let store = CoordinationStore::open_memory_isolated()
                .await
                .expect("store");
            let server =
                DashboardServer::bind(store, SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0))
                    .await
                    .expect("dashboard");
            let address = server.info().binding.parse().expect("dashboard address");

            let exact = complete_request(address, &header_request(MAX_HEADER_BYTES)).await;
            assert!(
                exact.starts_with(b"HTTP/1.1 200 OK\r\n"),
                "a delimiter ending at byte {MAX_HEADER_BYTES} did not reach the health route"
            );

            let over = complete_request(address, &header_request(MAX_HEADER_BYTES + 1)).await;
            assert!(
                over.starts_with(b"HTTP/1.1 431 Request Header Fields Too Large\r\n"),
                "a delimiter ending at byte {} passed the header admission bound: {}",
                MAX_HEADER_BYTES + 1,
                String::from_utf8_lossy(&over)
            );
        })
        .await
        .expect("header-boundary watchdog expired before both connections closed");
    }

    #[tokio::test]
    async fn header_and_body_trickle_share_one_request_deadline() {
        timeout(TEST_WATCHDOG, async {
            let store = CoordinationStore::open_memory_isolated().await.expect("store");
            let server =
                DashboardServer::bind(store, SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0))
                    .await
                    .expect("dashboard");
            let address = server.info().binding.parse().expect("dashboard address");
            let stream = TcpStream::connect(address).await.expect("trickle connection");
            let started = Instant::now();
            let (mut reader, mut writer) = stream.into_split();
            let (phase_tx, mut phase_rx) = mpsc::unbounded_channel();
            let writer_task = tokio::spawn(async move {
                writer
                    .write_all(b"POST /healthz HTTP/1.1\r\nHost: localhost\r\nContent-Length: 2\r\nX-Phase: ")
                    .await
                    .expect("initial trickled header");
                phase_tx
                    .send(("header-started", Instant::now()))
                    .expect("header phase signal");
                tokio::time::sleep(REQUEST_DEADLINE / 2).await;
                writer
                    .write_all(b"complete\r\n\r\na")
                    .await
                    .expect("header completion and first body byte");
                phase_tx
                    .send(("body-started", Instant::now()))
                    .expect("body phase signal");
                tokio::time::sleep_until(
                    (started + REQUEST_DEADLINE + REQUEST_DEADLINE / 4).into(),
                )
                .await;
                let final_attempt = Instant::now();
                phase_tx
                    .send(("body-final-attempt", final_attempt))
                    .expect("final body phase signal");
                let _ = writer.write_all(b"b").await;
            });

            let (phase, _) = phase_rx.recv().await.expect("header phase");
            assert_eq!(phase, "header-started");
            let (phase, _) = phase_rx.recv().await.expect("body phase");
            assert_eq!(phase, "body-started");

            let mut blockers = Vec::with_capacity(MAX_CONNECTION_WORKERS - 1);
            for _ in 0..MAX_CONNECTION_WORKERS - 1 {
                blockers.push(connect_partial(address).await);
            }
            let saturation = complete_health_request(address).await;
            assert!(
                saturation.starts_with(b"HTTP/1.1 503 Service Unavailable\r\n"),
                "the trickled request and blockers did not occupy every permit"
            );

            let response = read_closed_response(&mut reader).await;
            let response_at = Instant::now();
            let (phase, final_attempt_at) = phase_rx.recv().await.expect("final body phase");
            assert_eq!(phase, "body-final-attempt");
            assert!(
                response.starts_with(b"HTTP/1.1 408 Request Timeout\r\n"),
                "header/body progress extended the request deadline: {}",
                String::from_utf8_lossy(&response)
            );
            assert!(
                response_at <= started + REQUEST_DEADLINE + REQUEST_DEADLINE / 8,
                "request closure exceeded its accept-time deadline tolerance"
            );
            assert!(
                response_at < final_attempt_at,
                "the response waited for body progress beyond the shared deadline"
            );

            let admitted = complete_health_request(address).await;
            assert!(
                admitted.starts_with(b"HTTP/1.1 200 OK\r\n"),
                "request timeout did not make the released permit reusable"
            );

            drop(blockers);
            writer_task.await.expect("trickle writer task");
        })
        .await
        .expect("trickle watchdog expired before deadline closure and permit reuse");
    }

    #[tokio::test]
    async fn body_limit_accepts_exact_boundary_and_rejects_next_byte() {
        timeout(TEST_WATCHDOG, async {
            let store = CoordinationStore::open_memory_isolated().await.expect("store");
            let server =
                DashboardServer::bind(store, SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0))
                    .await
                    .expect("dashboard");
            let address = server.info().binding.parse().expect("dashboard address");

            let mut exact = format!(
                "POST /healthz HTTP/1.1\r\nHost: localhost\r\nContent-Length: {MAX_BODY_BYTES}\r\n\r\n"
            )
            .into_bytes();
            exact.resize(exact.len() + MAX_BODY_BYTES, b'a');
            let exact = complete_request(address, &exact).await;
            assert!(
                exact.starts_with(b"HTTP/1.1 405 Method Not Allowed\r\n"),
                "an exact-limit body did not reach normal route handling"
            );

            let over = format!(
                "POST /healthz HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n",
                MAX_BODY_BYTES + 1
            );
            let over = complete_request(address, over.as_bytes()).await;
            assert!(
                over.starts_with(b"HTTP/1.1 413 Content Too Large\r\n"),
                "an over-limit declared body was not rejected: {}",
                String::from_utf8_lossy(&over)
            );
        })
        .await
        .expect("body-boundary watchdog expired before both connections closed");
    }

    #[tokio::test]
    async fn successful_response_releases_capacity() {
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
    async fn parse_failure_releases_capacity() {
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

    #[tokio::test]
    async fn stalled_response_write_times_out_and_releases_capacity() {
        let listener_socket = TcpSocket::new_v4().expect("IPv4 listener socket");
        listener_socket
            .set_send_buffer_size(SOCKET_BUFFER_REQUEST)
            .expect("listener send buffer");
        let listener_send_buffer = listener_socket
            .send_buffer_size()
            .expect("listener send-buffer readback");
        listener_socket
            .bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0))
            .expect("loopback listener bind");
        let listener = listener_socket.listen(128).expect("loopback listener");
        let address = listener.local_addr().expect("listener address");

        let writer_probe = Arc::new(super::ResponseWriteProbe::default());
        let blocker_release = Arc::new(Notify::new());
        let (blocker_entered_tx, mut blocker_entered_rx) = mpsc::unbounded_channel();
        let large_json_value = Arc::new("x".repeat(MAX_OUTPUT_BYTES - 2));
        let permits = Arc::new(Semaphore::new(MAX_CONNECTION_WORKERS));
        let supervisor_permits = permits.clone();
        let route_writer_probe = writer_probe.clone();
        let route_blocker_release = blocker_release.clone();
        let route = move |request: super::HttpRequest| {
            let writer_probe = route_writer_probe.clone();
            let blocker_release = route_blocker_release.clone();
            let blocker_entered_tx = blocker_entered_tx.clone();
            let large_json_value = large_json_value.clone();
            async move {
                if request.path == "/stalled-write" {
                    let mut response = HttpResponse::json(200, "OK", &*large_json_value);
                    assert_eq!(response.body.len(), MAX_OUTPUT_BYTES);
                    response.writer_probe = Some(writer_probe);
                    response
                } else if request.path == "/block" {
                    blocker_entered_tx
                        .send(())
                        .expect("blocker-entry receiver remains live");
                    blocker_release.notified().await;
                    HttpResponse::text(200, "OK", "text/plain; charset=utf-8", "released")
                } else {
                    HttpResponse::text(200, "OK", "text/plain; charset=utf-8", "ok")
                }
            }
        };
        let supervisor = tokio::spawn(async move {
            supervise_connections(listener, route, supervisor_permits).await;
        });
        let server = DashboardTransport {
            local_address: address,
            permits: permits.clone(),
            supervisor: Some(supervisor),
        };

        let client_socket = TcpSocket::new_v4().expect("IPv4 client socket");
        client_socket
            .set_recv_buffer_size(SOCKET_BUFFER_REQUEST)
            .expect("client receive buffer");
        let client_receive_buffer = client_socket
            .recv_buffer_size()
            .expect("client receive-buffer readback");
        assert!(
            listener_send_buffer < MAX_OUTPUT_BYTES as u32,
            "effective listener send buffer {listener_send_buffer} must remain below the real {MAX_OUTPUT_BYTES}-byte response"
        );
        assert!(
            client_receive_buffer < MAX_OUTPUT_BYTES as u32,
            "effective client receive buffer {client_receive_buffer} must remain below the real {MAX_OUTPUT_BYTES}-byte response"
        );
        eprintln!(
            "stalled-write socket buffers: listener_send={listener_send_buffer}, client_receive={client_receive_buffer}, response={MAX_OUTPUT_BYTES}"
        );

        timeout(
            RESPONSE_WRITE_TIMEOUT + WRITE_FIXTURE_WATCHDOG_MARGIN,
            async {
                let mut blockers = Vec::with_capacity(MAX_CONNECTION_WORKERS - 1);
                for _ in 0..MAX_CONNECTION_WORKERS - 1 {
                    let mut blocker = TcpStream::connect(address)
                        .await
                        .expect("blocking connection");
                    blocker
                        .write_all(
                            b"GET /block HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
                        )
                        .await
                        .expect("blocking request");
                    blocker_entered_rx
                        .recv()
                        .await
                        .expect("blocking request entered handler");
                    blockers.push(blocker);
                }

                let mut stalled_client = client_socket
                    .connect(address)
                    .await
                    .expect("stalled client connection");
                stalled_client
                    .write_all(
                        b"GET /stalled-write HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
                    )
                    .await
                    .expect("stalled response request");
                writer_probe.started.notified().await;
                let writer_started_at = Instant::now();

                let saturation = complete_health_request(address).await;
                assert!(
                    saturation.starts_with(b"HTTP/1.1 503 Service Unavailable\r\n"),
                    "the stalled writer and partial requests did not occupy every permit"
                );

                let released = timeout(
                    RESPONSE_WRITE_TIMEOUT + WRITE_RELEASE_WATCHDOG_MARGIN,
                    permits.acquire(),
                )
                .await
                .unwrap_or_else(|_| {
                    panic!(
                        "stalled-write watchdog expired: socket_peer={:?}, socket_error={:?}, listener_send_buffer={listener_send_buffer}, client_receive_buffer={client_receive_buffer}, writer_started=true, available_permits={}, blockers={} ",
                        stalled_client.peer_addr(),
                        stalled_client.take_error(),
                        permits.available_permits(),
                        blockers.len()
                    )
                })
                .expect("transport semaphore remains open");
                let released_at = Instant::now();
                assert!(
                    released_at.duration_since(writer_started_at)
                        >= RESPONSE_WRITE_TIMEOUT.saturating_sub(Duration::from_millis(100)),
                    "the constrained response write ended before reaching its write deadline"
                );
                drop(released);

                let admitted = complete_health_request(address).await;
                assert!(
                    admitted.starts_with(b"HTTP/1.1 200 OK\r\n"),
                    "write-timeout cleanup did not make its permit reusable"
                );

                drop(stalled_client);
                blocker_release.notify_waiters();
                drop(blockers);
            },
        )
        .await
        .unwrap_or_else(|_| {
            panic!(
                "stalled-write fixture watchdog expired: socket=loopback:{address}, listener_send_buffer={listener_send_buffer}, client_receive_buffer={client_receive_buffer}, writer_started={}, available_permits={}",
                writer_probe.started_flag.load(super::Ordering::Acquire),
                permits.available_permits()
            )
        });

        drop(server);
    }
}
