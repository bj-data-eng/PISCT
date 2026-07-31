use std::{fmt, net::SocketAddr, time::Duration};

use serde::Deserialize;
use serde::Serialize;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    task::JoinHandle,
};

use super::{
    command_boundary::{CoordinationCommandBoundary, PublishDocumentRevision},
    domain::WorkspaceProvenanceKey,
    mcp::{ToolError, ToolFailure, invalid},
    role::{
        CoordinatorEditRequest, DashboardInfo, DocumentReadRequest, DocumentSearchInput,
        StatusRequest,
    },
    store::CoordinationStore,
};

const DASHBOARD_HTML: &str = include_str!("../../assets/dashboard.html");
const DASHBOARD_ROUTING_JS: &str = include_str!("../../assets/dashboard-routing.js");
const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_BODY_BYTES: usize = 64 * 1024;
const MAX_OUTPUT_BYTES: usize = 1024 * 1024;
const READ_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug)]
pub struct DashboardServer {
    info: DashboardInfo,
    task: JoinHandle<()>,
}

impl DashboardServer {
    pub(super) async fn bind_owned(
        store: CoordinationStore,
        address: SocketAddr,
        _owner: &super::shared_runtime::RuntimeLease,
    ) -> Result<Self, DashboardServerError> {
        Self::bind_inner(store, address).await
    }

    #[cfg(test)]
    pub(super) async fn bind(
        store: CoordinationStore,
        address: SocketAddr,
    ) -> Result<Self, DashboardServerError> {
        Self::bind_inner(store, address).await
    }

    async fn bind_inner(
        store: CoordinationStore,
        address: SocketAddr,
    ) -> Result<Self, DashboardServerError> {
        if !address.ip().is_loopback() {
            return Err(DashboardServerError::NonLoopback(address));
        }
        let listener = TcpListener::bind(address)
            .await
            .map_err(|source| DashboardServerError::Bind { address, source })?;
        let local_address = listener
            .local_addr()
            .map_err(DashboardServerError::LocalAddress)?;
        let info = DashboardInfo {
            dashboard_url: format!("http://{local_address}/dashboard"),
            binding: local_address.to_string(),
            local_only: true,
        };
        let boundary = CoordinationCommandBoundary::new(store);
        let task = tokio::spawn(async move {
            loop {
                let Ok((stream, peer)) = listener.accept().await else {
                    break;
                };
                if !peer.ip().is_loopback() {
                    continue;
                }
                let boundary = boundary.clone();
                tokio::spawn(async move {
                    let _ = serve_connection(stream, &boundary).await;
                });
            }
        });
        Ok(Self { info, task })
    }

    #[must_use]
    pub fn info(&self) -> DashboardInfo {
        self.info.clone()
    }

    #[must_use]
    pub fn url(&self) -> &str {
        &self.info.dashboard_url
    }
}

impl Drop for DashboardServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[derive(Debug)]
struct HttpRequest {
    method: String,
    path: String,
    query: Vec<(String, String)>,
    content_type: Option<String>,
    body: Vec<u8>,
}

async fn serve_connection(
    mut stream: TcpStream,
    boundary: &CoordinationCommandBoundary,
) -> Result<(), std::io::Error> {
    let request = match read_request(&mut stream).await {
        Ok(request) => request,
        Err(failure) => return write_failure(&mut stream, failure).await,
    };
    let is_head = request.method == "HEAD";
    let response = route_request(boundary, &request).await;
    write_response(&mut stream, response, is_head).await
}

async fn route_request(
    boundary: &CoordinationCommandBoundary,
    request: &HttpRequest,
) -> HttpResponse {
    if request.method != "GET" && request.method != "HEAD" && request.method != "POST" {
        return HttpResponse::json(
            405,
            "Method Not Allowed",
            &failure("method_not_allowed", "method is not allowed"),
        );
    }
    match request.path.as_str() {
        "/" | "/dashboard" => static_route(request, "text/html; charset=utf-8", DASHBOARD_HTML),
        "/dashboard-routing.js" => static_route(
            request,
            "application/javascript; charset=utf-8",
            DASHBOARD_ROUTING_JS,
        ),
        "/healthz" => health_route(request),
        "/api/snapshot" => snapshot_route(boundary, request).await,
        "/api/document" => document_route(boundary, request).await,
        "/api/search" => search_route(boundary, request).await,
        "/api/status" => status_route(boundary, request).await,
        "/api/coordinator/edit" => edit_route(boundary, request).await,
        "/api/coordinator/publish-revision" => publish_revision_route(boundary, request).await,
        _ => HttpResponse::json(404, "Not Found", &failure("not_found", "route not found")),
    }
}

fn static_route(request: &HttpRequest, content_type: &'static str, body: &str) -> HttpResponse {
    if request.method == "POST" {
        method_not_allowed()
    } else {
        HttpResponse::text(200, "OK", content_type, body)
    }
}

fn health_route(request: &HttpRequest) -> HttpResponse {
    if request.method == "POST" {
        method_not_allowed()
    } else {
        HttpResponse::json(
            200,
            "OK",
            &serde_json::json!({"status": "ok", "local_only": true, "plane": "coordination"}),
        )
    }
}

async fn snapshot_route(
    boundary: &CoordinationCommandBoundary,
    request: &HttpRequest,
) -> HttpResponse {
    if request.method == "POST" {
        method_not_allowed()
    } else {
        command_response(boundary.snapshot().await)
    }
}

async fn document_route(
    boundary: &CoordinationCommandBoundary,
    request: &HttpRequest,
) -> HttpResponse {
    if request.method == "POST" {
        return method_not_allowed();
    }
    let scope = match scope(request) {
        Ok(scope) => scope,
        Err(error) => return command_response::<()>(Err(error)),
    };
    let path = match query_value(request, "path") {
        Ok(value) => value,
        Err(error) => return command_response::<()>(Err(error)),
    };
    if !path_belongs_to_project(&path, &scope.project) {
        return command_response::<()>(Err(invalid(
            "document path is outside the selected project",
        )));
    }
    command_response(
        boundary
            .read_document(
                &scope.workspace,
                DocumentReadRequest {
                    path,
                    offset: Some(0),
                    limit: Some(128),
                    body_limit_bytes: Some(16 * 1024),
                    format: None,
                },
            )
            .await,
    )
}

async fn search_route(
    boundary: &CoordinationCommandBoundary,
    request: &HttpRequest,
) -> HttpResponse {
    if request.method == "POST" {
        return method_not_allowed();
    }
    let scope = match scope(request) {
        Ok(scope) => scope,
        Err(error) => return command_response::<()>(Err(error)),
    };
    let query = match query_value(request, "q") {
        Ok(value) => value,
        Err(error) => return command_response::<()>(Err(error)),
    };
    command_response(
        boundary
            .search(
                &scope.workspace,
                DocumentSearchInput {
                    path: scope.project,
                    query,
                    limit: Some(50),
                    excerpt_bytes: Some(512),
                    include_revisions: Some(true),
                    format: None,
                },
            )
            .await,
    )
}

async fn status_route(
    boundary: &CoordinationCommandBoundary,
    request: &HttpRequest,
) -> HttpResponse {
    if request.method == "POST" {
        return method_not_allowed();
    }
    let scope = match scope(request) {
        Ok(scope) => scope,
        Err(error) => return command_response::<()>(Err(error)),
    };
    command_response(
        boundary
            .status(
                &scope.workspace,
                None,
                StatusRequest {
                    path: Some(scope.project),
                    format: None,
                },
            )
            .await,
    )
}

async fn edit_route(boundary: &CoordinationCommandBoundary, request: &HttpRequest) -> HttpResponse {
    if let Some(response) = validate_json_post(request) {
        return response;
    }
    let scope = match scope(request) {
        Ok(scope) => scope,
        Err(error) => return command_response::<()>(Err(error)),
    };
    let parsed = match serde_json::from_slice::<CoordinatorEditRequest>(&request.body) {
        Ok(parsed) => parsed,
        Err(error) => return invalid_json(&error),
    };
    if !path_belongs_to_project(&parsed.path, &scope.project) {
        return command_response::<()>(Err(invalid("edit path is outside the selected project")));
    }
    command_response(boundary.edit(&scope.workspace, parsed).await)
}

async fn publish_revision_route(
    boundary: &CoordinationCommandBoundary,
    request: &HttpRequest,
) -> HttpResponse {
    if let Some(response) = validate_json_post(request) {
        return response;
    }
    let scope = match scope(request) {
        Ok(scope) => scope,
        Err(error) => return command_response::<()>(Err(error)),
    };
    let parsed = match serde_json::from_slice::<PublishRevisionBody>(&request.body) {
        Ok(parsed) => parsed,
        Err(error) => return invalid_json(&error),
    };
    if !path_belongs_to_project(&parsed.path, &scope.project) {
        return command_response::<()>(Err(invalid(
            "revision path is outside the selected project",
        )));
    }
    command_response(
        boundary
            .publish_revision(
                &scope.workspace,
                PublishDocumentRevision::new(parsed.path, parsed.expected_generation),
            )
            .await,
    )
}

fn validate_json_post(request: &HttpRequest) -> Option<HttpResponse> {
    if request.method != "POST" {
        return Some(method_not_allowed());
    }
    if request
        .content_type
        .as_deref()
        .is_some_and(valid_json_content_type)
    {
        None
    } else {
        Some(HttpResponse::json(
            415,
            "Unsupported Media Type",
            &failure("unsupported_media_type", "application/json is required"),
        ))
    }
}

fn invalid_json(error: &serde_json::Error) -> HttpResponse {
    HttpResponse::json(
        400,
        "Bad Request",
        &failure("invalid_json", &format!("invalid JSON body: {error}")),
    )
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PublishRevisionBody {
    path: String,
    expected_generation: u64,
}

#[derive(Debug)]
struct Scope {
    workspace: String,
    project: String,
}

fn scope(request: &HttpRequest) -> Result<Scope, ToolError> {
    let workspace = query_value(request, "workspace")?;
    WorkspaceProvenanceKey::parse(workspace.clone()).map_err(invalid)?;
    let project = query_value(request, "project")?;
    let project_path = super::mcp::parse_path(&project)?;
    if project_path.parent().is_some() {
        return Err(invalid("project must be a canonical project path"));
    }
    Ok(Scope { workspace, project })
}

fn query_value(request: &HttpRequest, name: &str) -> Result<String, ToolError> {
    let mut values = request
        .query
        .iter()
        .filter(|(key, _)| key == name)
        .map(|(_, value)| value);
    let value = values
        .next()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| invalid(format!("query parameter '{name}' is required")))?;
    if values.next().is_some() {
        return Err(invalid(format!(
            "query parameter '{name}' must appear exactly once"
        )));
    }
    Ok(value.clone())
}

fn path_belongs_to_project(path: &str, project: &str) -> bool {
    path == project
        || path
            .strip_prefix(project)
            .is_some_and(|suffix| suffix.starts_with('/'))
}

fn valid_json_content_type(value: &str) -> bool {
    let normalized = value.to_ascii_lowercase();
    normalized == "application/json" || normalized == "application/json; charset=utf-8"
}

fn command_response<T: Serialize>(result: Result<T, ToolError>) -> HttpResponse {
    match result {
        Ok(value) => HttpResponse::json(200, "OK", &value),
        Err(error) => {
            let failure = error.into_failure();
            let (status, reason) = match failure.code {
                "invalid_input" => (422, "Unprocessable Content"),
                "protocol_error" => (500, "Internal Server Error"),
                _ => (409, "Conflict"),
            };
            HttpResponse::json(status, reason, &failure)
        }
    }
}

fn method_not_allowed() -> HttpResponse {
    HttpResponse::json(
        405,
        "Method Not Allowed",
        &failure("method_not_allowed", "method is not allowed for this route"),
    )
}

fn failure(code: &'static str, message: &str) -> ToolFailure {
    ToolFailure {
        code,
        message: message.to_owned(),
        retryable: false,
        path: None,
        expected_generation: None,
        observed_generation: None,
    }
}

#[derive(Debug)]
struct HttpResponse {
    status: u16,
    reason: &'static str,
    content_type: &'static str,
    body: Vec<u8>,
}

impl HttpResponse {
    fn text(status: u16, reason: &'static str, content_type: &'static str, body: &str) -> Self {
        Self {
            status,
            reason,
            content_type,
            body: body.as_bytes().to_vec(),
        }
    }

    fn json<T: Serialize>(status: u16, reason: &'static str, value: &T) -> Self {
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
        let read = tokio::time::timeout(READ_TIMEOUT, stream.read(&mut chunk))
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
        let read = tokio::time::timeout(READ_TIMEOUT, stream.read(&mut chunk))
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

async fn write_failure(
    stream: &mut TcpStream,
    request_error: RequestFailure,
) -> Result<(), std::io::Error> {
    write_response(
        stream,
        HttpResponse::json(
            request_error.status,
            request_error.reason,
            &failure(request_error.code, &request_error.message),
        ),
        false,
    )
    .await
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
pub enum DashboardServerError {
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
    use std::net::{IpAddr, Ipv4Addr};

    use super::*;
    use crate::coordination::{
        bootstrap::NormalizedBootstrapImport,
        domain::{CanonicalRepositoryRoot, CommandId, NormalizedCommand, WorkspaceId},
        path::HierarchyPath,
        role::{DocumentEditInput, SectionKindInput},
        transaction_boundary::StoreSql as _,
    };
    use turso::Value;

    async fn request(server: &DashboardServer, request: &[u8]) -> String {
        let address: SocketAddr = server.info().binding.parse().expect("dashboard address");
        let mut stream = TcpStream::connect(address).await.expect("connect");
        stream.write_all(request).await.expect("request");
        let mut response = Vec::new();
        stream.read_to_end(&mut response).await.expect("response");
        String::from_utf8(response).expect("UTF-8 response")
    }

    #[tokio::test]
    async fn rejects_non_loopback_binding() {
        let store = CoordinationStore::open_memory().await.expect("store");
        let error =
            DashboardServer::bind(store, SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0))
                .await
                .expect_err("remote bind");
        assert!(matches!(error, DashboardServerError::NonLoopback(_)));
    }

    #[tokio::test]
    async fn exact_routes_have_security_headers_and_bounded_bodies() {
        let store = CoordinationStore::open_memory().await.expect("store");
        let server =
            DashboardServer::bind(store, SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0))
                .await
                .expect("dashboard");
        let snapshot = request(
            &server,
            b"GET /api/snapshot HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(snapshot.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(snapshot.contains("\r\nCache-Control: no-store, max-age=0\r\n"));
        assert!(snapshot.contains("\r\nContent-Security-Policy: "));
        assert!(
            snapshot.ends_with(
                r#"{"schema":"surgeist-agent:coordination:dashboard:v1","workspaces":[]}"#
            )
        );

        let health = request(
            &server,
            b"GET /healthz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert_eq!(
            health.rsplit_once("\r\n\r\n").map(|(_, body)| body),
            Some(r#"{"local_only":true,"plane":"coordination","status":"ok"}"#)
        );

        let oversized = request(
            &server,
            b"POST /api/coordinator/edit HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: 65537\r\n\r\n",
        )
        .await;
        assert!(oversized.starts_with("HTTP/1.1 413 Content Too Large\r\n"));
        assert!(oversized.contains(r#""code":"body_limit""#));
    }

    #[tokio::test]
    async fn rejects_traversal_unknown_commands_and_wrong_content_type() {
        let store = CoordinationStore::open_memory().await.expect("store");
        let server =
            DashboardServer::bind(store, SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0))
                .await
                .expect("dashboard");
        let traversal = request(
            &server,
            b"GET /../Cargo.toml HTTP/1.1\r\nHost: localhost\r\n\r\n",
        )
        .await;
        assert!(traversal.starts_with("HTTP/1.1 400 Bad Request\r\n"));

        let arbitrary = request(
            &server,
            b"POST /api/command/admin_purge HTTP/1.1\r\nHost: localhost\r\nContent-Length: 0\r\n\r\n",
        )
        .await;
        assert!(arbitrary.starts_with("HTTP/1.1 404 Not Found\r\n"));

        let content_type = request(
            &server,
            b"POST /api/coordinator/edit?workspace=x&project=P07 HTTP/1.1\r\nHost: localhost\r\nContent-Type: text/plain\r\nContent-Length: 2\r\n\r\n{}",
        )
        .await;
        assert!(content_type.starts_with("HTTP/1.1 415 Unsupported Media Type\r\n"));
    }

    async fn same_repository_fixture() -> (CoordinationStore, WorkspaceProvenanceKey) {
        let (store, _, provenance_key) = same_repository_projects(&["P02", "P03"]).await;
        (store, provenance_key)
    }

    async fn same_repository_projects(
        paths: &[&str],
    ) -> (CoordinationStore, WorkspaceId, WorkspaceProvenanceKey) {
        let store = CoordinationStore::open_memory().await.expect("store");
        let canonical_repository =
            CanonicalRepositoryRoot::normalize("/workspace/shared").expect("canonical repository");
        let provenance_key = WorkspaceProvenanceKey::for_repository(&canonical_repository);
        let mut workspace_id = None;
        let mut prior_code = 0_u64;
        for path in paths {
            let code = path
                .strip_prefix('P')
                .and_then(|code| code.parse::<u64>().ok())
                .expect("project code");
            let retired_paths = ((prior_code + 1)..code)
                .map(|retired| format!("P{retired:02}"))
                .collect::<Vec<_>>();
            let retired = retired_paths
                .iter()
                .map(|path| (path.as_str(), "archived"))
                .collect::<Vec<_>>();
            let packet = crate::coordination::bootstrap_tests::strict_packet(
                path,
                vec![crate::coordination::bootstrap_tests::project_entry(path)],
                retired,
            );
            if let Some(workspace_id) = &workspace_id {
                let cursor = store
                    .core_workspace_cursor(workspace_id)
                    .await
                    .expect("workspace cursor");
                store
                    .execute(&NormalizedCommand::BootstrapImport(
                        NormalizedBootstrapImport::new(
                            CommandId::generate(),
                            workspace_id.clone(),
                            cursor,
                            packet,
                            canonical_repository.clone(),
                        ),
                    ))
                    .await
                    .expect("additional project import");
            } else {
                workspace_id = Some(
                    store
                        .import_test_packet(packet, canonical_repository.clone())
                        .await
                        .expect("workspace project import"),
                );
            }
            prior_code = code;
        }
        let workspace_id = workspace_id.expect("at least one project");
        let project = HierarchyPath::parse(paths[0]).expect("project path");
        store
            .start_project_lifecycle(&workspace_id, &project)
            .await
            .expect("lifecycle");
        (store, workspace_id, provenance_key)
    }

    async fn add_workspace_project(
        store: &CoordinationStore,
        display_label: &str,
        title: &str,
    ) -> (WorkspaceId, WorkspaceProvenanceKey) {
        let canonical_repository =
            CanonicalRepositoryRoot::normalize(format!("/workspace/{display_label}"))
                .expect("canonical repository");
        let provenance_key = WorkspaceProvenanceKey::for_repository(&canonical_repository);
        let workspace_id = store
            .import_test_packet(
                crate::coordination::bootstrap_tests::strict_packet(
                    "P02",
                    vec![crate::coordination::bootstrap_tests::project_entry("P02")],
                    vec![("P01", "archived")],
                ),
                canonical_repository,
            )
            .await
            .unwrap_or_else(|error| {
                panic!("dashboard project import for {title} ({display_label}): {error}")
            });
        let project = HierarchyPath::parse("P02").expect("project path");
        store
            .start_project_lifecycle(&workspace_id, &project)
            .await
            .expect("lifecycle");
        (workspace_id, provenance_key)
    }

    async fn seed_dashboard_revision(
        connection: &turso::Connection,
        workspace_id: &WorkspaceId,
        revision_number: i64,
    ) {
        let ids = project_evidence_ids(connection, workspace_id, "P02").await;
        let revision_path = format!("P02/V{revision_number:02}");
        connection
            .sql_execute(
                "INSERT INTO coordination_document_revisions (
                    revision_id, workspace_id, document_id, revision_number, revision_path,
                    entity_path, title, content_digest, published_sequence
                 ) VALUES (?, ?, ?, ?, ?, 'P02', ?, ?, ?)",
                vec![
                    Value::Text(format!("{workspace_id}-{revision_path}")),
                    Value::Text(workspace_id.to_string()),
                    Value::Text(ids.document),
                    Value::Integer(revision_number),
                    Value::Text(revision_path.clone()),
                    Value::Text(format!("Revision {revision_path}")),
                    Value::Text(format!("digest-{workspace_id}-{revision_path}")),
                    Value::Integer(revision_number),
                ],
            )
            .await
            .expect("revision");
    }

    struct ProjectEvidenceIds {
        document: String,
        repository: String,
        revision: String,
        snapshot: String,
        assignment: String,
        basis: String,
        target: String,
    }

    async fn project_evidence_ids(
        connection: &turso::Connection,
        workspace_id: &WorkspaceId,
        project: &str,
    ) -> ProjectEvidenceIds {
        let mut project_rows = connection
            .sql_query(
                "SELECT document.document_id, repository.repository_id
                 FROM coordination_entity_projection entity
                 JOIN coordination_document_projection document ON document.entity_id = entity.entity_id
                 JOIN coordination_project_repository_projection link
                   ON link.project_entity_id = entity.entity_id
                 JOIN coordination_repository_projection repository
                   ON repository.repository_id = link.repository_id
                 WHERE entity.workspace_id = ? AND entity.canonical_path = ?",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(project.to_owned()),
                ],
            )
            .await
            .expect("project query");
        let project_row = project_rows
            .next()
            .await
            .expect("project row read")
            .expect("project row");
        ProjectEvidenceIds {
            document: project_row.get::<String>(0).expect("document ID"),
            repository: project_row.get::<String>(1).expect("repository ID"),
            revision: format!("revision-{project}"),
            snapshot: format!("snapshot-{project}"),
            assignment: format!("assignment-{project}"),
            basis: format!("basis-{project}"),
            target: format!("{project}/I01/S01/C01/T01"),
        }
    }

    async fn seed_planning_evidence(
        connection: &turso::Connection,
        workspace_id: &WorkspaceId,
        project: &str,
        ids: &ProjectEvidenceIds,
    ) {
        connection
            .sql_execute(
                "INSERT INTO coordination_document_revisions (
                    revision_id, workspace_id, document_id, revision_number, revision_path,
                    entity_path, title, content_digest, published_sequence
                 ) VALUES (?, ?, ?, 2, ?, ?, ?, ?, 10)",
                vec![
                    Value::Text(ids.revision.clone()),
                    Value::Text(workspace_id.to_string()),
                    Value::Text(ids.document.clone()),
                    Value::Text(format!("{project}/V02")),
                    Value::Text(project.to_owned()),
                    Value::Text(format!("Revision {project}")),
                    Value::Text(format!("revision-digest-{project}")),
                ],
            )
            .await
            .expect("revision");
        connection
            .sql_execute(
                "INSERT INTO coordination_planning_snapshots (
                    snapshot_id, workspace_id, scope_path, content_digest, published_sequence
                 ) VALUES (?, ?, ?, ?, 11)",
                vec![
                    Value::Text(ids.snapshot.clone()),
                    Value::Text(workspace_id.to_string()),
                    Value::Text(project.to_owned()),
                    Value::Text(format!("snapshot-digest-{project}")),
                ],
            )
            .await
            .expect("snapshot");
        connection
            .sql_execute(
                "INSERT INTO coordination_snapshot_revisions (snapshot_id, revision_id, entity_path)
                 VALUES (?, ?, ?)",
                vec![
                    Value::Text(ids.snapshot.clone()),
                    Value::Text(ids.revision.clone()),
                    Value::Text(project.to_owned()),
                ],
            )
            .await
            .expect("snapshot revision");
        insert_finding(
            connection,
            workspace_id,
            project,
            "planning",
            Some(ids.snapshot.as_str()),
            Some(ids.revision.as_str()),
            None,
        )
        .await;
    }

    async fn seed_assignment_evidence(
        connection: &turso::Connection,
        workspace_id: &WorkspaceId,
        project: &str,
        ids: &ProjectEvidenceIds,
    ) {
        connection
            .sql_execute(
                "INSERT INTO coordination_assignments (
                    assignment_id, workspace_id, target_path, generation, role, action_kind,
                    state, context_digest, planning_snapshot_id, git_basis_id, last_sequence
                 ) VALUES (?, ?, ?, 1, 'worker', 'implement', 'completed', ?, ?, ?, 12)",
                vec![
                    Value::Text(ids.assignment.clone()),
                    Value::Text(workspace_id.to_string()),
                    Value::Text(ids.target.clone()),
                    Value::Text(format!("context-{project}")),
                    Value::Text(ids.snapshot.clone()),
                    Value::Text(ids.basis.clone()),
                ],
            )
            .await
            .expect("assignment");
        connection
            .sql_execute(
                "INSERT INTO coordination_action_projection (
                    action_id, workspace_id, project_path, target_path, generation, role,
                    action_kind, lifecycle_stage, state, precedence, assignment_id,
                    planning_snapshot_id, planning_snapshot_digest, invalidated_sequence,
                    last_sequence
                 ) VALUES (?, ?, ?, ?, 1, 'worker', 'implement', 'implementation',
                           'completed', 1, ?, ?, ?, NULL, 12)",
                vec![
                    Value::Text(format!("action-{project}")),
                    Value::Text(workspace_id.to_string()),
                    Value::Text(project.to_owned()),
                    Value::Text(ids.target.clone()),
                    Value::Text(ids.assignment.clone()),
                    Value::Text(ids.snapshot.clone()),
                    Value::Text(format!("snapshot-digest-{project}")),
                ],
            )
            .await
            .expect("action");
        insert_finding(
            connection,
            workspace_id,
            project,
            "implementation",
            None,
            None,
            Some(ids.assignment.as_str()),
        )
        .await;
    }

    async fn insert_finding(
        connection: &turso::Connection,
        workspace_id: &WorkspaceId,
        project: &str,
        kind: &str,
        snapshot: Option<&str>,
        revision: Option<&str>,
        assignment: Option<&str>,
    ) {
        connection
            .sql_execute(
                "INSERT INTO coordination_findings (
                    finding_id, workspace_id, finding_kind, snapshot_id, revision_id,
                    section_id, assignment_id, severity, summary, detail, disposition,
                    recorded_sequence, invalidated_sequence
                 ) VALUES (?, ?, ?, ?, ?, NULL, ?, 'high', ?, ?, 'open', 13, NULL)",
                vec![
                    Value::Text(format!("finding-{project}-{kind}")),
                    Value::Text(workspace_id.to_string()),
                    Value::Text(kind.to_owned()),
                    snapshot.map_or(Value::Null, |value| Value::Text(value.to_owned())),
                    revision.map_or(Value::Null, |value| Value::Text(value.to_owned())),
                    assignment.map_or(Value::Null, |value| Value::Text(value.to_owned())),
                    Value::Text(format!("{project}-{kind}")),
                    Value::Text(format!("{project} {kind} detail")),
                ],
            )
            .await
            .expect("finding");
    }

    async fn seed_verification_and_git_evidence(
        connection: &turso::Connection,
        workspace_id: &WorkspaceId,
        project: &str,
        ids: &ProjectEvidenceIds,
    ) {
        connection
            .sql_execute(
                "INSERT INTO coordination_verification_runs (
                    run_id, workspace_id, assignment_id, context_digest, policy_blob_id,
                    policy_digest, bundle_digest, bundle_json, git_observation_digest,
                    git_observation_json, recorded_sequence
                 ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, '{}', 14)",
                vec![
                    Value::Text(format!("run-{project}")),
                    Value::Text(workspace_id.to_string()),
                    Value::Text(ids.assignment.clone()),
                    Value::Text(format!("context-{project}")),
                    Value::Text(format!("policy-blob-{project}")),
                    Value::Text(format!("policy-digest-{project}")),
                    Value::Text(format!("bundle-digest-{project}")),
                    Value::Text(format!(r#"{{"project":"{project}"}}"#)),
                    Value::Text(format!("observation-{project}")),
                ],
            )
            .await
            .expect("verification");
        connection
            .sql_execute(
                "INSERT INTO coordination_git_bases (
                    git_basis_id, workspace_id, assignment_id, repository_id, worktree_id,
                    head_reference, base_commit, base_tree, status_digest, status_json,
                    check_set_digest, authorized_paths_json, basis_json
                 ) VALUES (?, ?, ?, ?, ?, 'refs/heads/main', ?, ?, ?, '{}', ?, '[]', ?)",
                vec![
                    Value::Text(ids.basis.clone()),
                    Value::Text(workspace_id.to_string()),
                    Value::Text(ids.assignment.clone()),
                    Value::Text(ids.repository.clone()),
                    Value::Text(format!("worktree-{project}")),
                    Value::Text(format!("base-{project}")),
                    Value::Text(format!("tree-{project}")),
                    Value::Text(format!("status-{project}")),
                    Value::Text(format!("checks-{project}")),
                    Value::Text(format!(r#"{{"project":"{project}"}}"#)),
                ],
            )
            .await
            .expect("Git basis");
        connection
            .sql_execute(
                "INSERT INTO coordination_git_spans (
                    git_span_id, workspace_id, git_basis_id, assignment_id,
                    target_path, head_commit
                 ) VALUES (?, ?, ?, ?, ?, ?)",
                vec![
                    Value::Text(format!("span-{project}")),
                    Value::Text(workspace_id.to_string()),
                    Value::Text(ids.basis.clone()),
                    Value::Text(ids.assignment.clone()),
                    Value::Text(ids.target.clone()),
                    Value::Text(format!("head-{project}")),
                ],
            )
            .await
            .expect("Git span");
    }

    async fn seed_project_evidence(
        store: &CoordinationStore,
        workspace_id: &WorkspaceId,
        project: &str,
    ) {
        let connection = store.database.connect().expect("connection");
        let ids = project_evidence_ids(&connection, workspace_id, project).await;
        seed_planning_evidence(&connection, workspace_id, project, &ids).await;
        seed_assignment_evidence(&connection, workspace_id, project, &ids).await;
        seed_verification_and_git_evidence(&connection, workspace_id, project, &ids).await;
    }

    #[test]
    fn p04_c01_t07_dashboard_scope_requires_full_provenance_and_project_path() {
        let display_label_request = HttpRequest {
            method: "GET".into(),
            path: "/api/status".into(),
            query: vec![
                ("workspace".into(), "shared-workspace-a1b2c3d4e5f6".into()),
                ("project".into(), "P02".into()),
            ],
            content_type: None,
            body: Vec::new(),
        };
        let failure = scope(&display_label_request)
            .expect_err("display labels must not establish dashboard authority")
            .into_failure();
        assert_eq!(failure.code, "invalid_input");
        assert!(failure.message.contains("repository provenance key"));

        let canonical_repository =
            CanonicalRepositoryRoot::normalize("/workspace/exact-route").expect("repository");
        let provenance_key = WorkspaceProvenanceKey::for_repository(&canonical_repository);
        let exact_request = HttpRequest {
            method: "GET".into(),
            path: "/api/status".into(),
            query: vec![
                ("workspace".into(), provenance_key.to_string()),
                ("project".into(), "P02".into()),
            ],
            content_type: None,
            body: Vec::new(),
        };
        let parsed = scope(&exact_request).expect("full provenance plus project");
        assert_eq!(parsed.workspace, provenance_key.as_str());
        assert_eq!(parsed.project, "P02");
    }

    #[tokio::test]
    async fn p04_c01_t07_equal_project_paths_route_to_exact_workspace() {
        let store = CoordinationStore::open_memory().await.expect("store");
        let (_alpha, alpha_key) =
            add_workspace_project(&store, "alpha-route", "Shared project").await;
        let (_beta, beta_key) = add_workspace_project(&store, "beta-route", "Shared project").await;
        let server =
            DashboardServer::bind(store, SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0))
                .await
                .expect("dashboard");

        let body = serde_json::json!({
            "path": "P02",
            "expected_generation": 0,
            "document_operations": [{
                "operation": "insert",
                "parent_section_id": null,
                "ordinal": 1,
                "heading": "Beta only",
                "body": "The full provenance route selected beta.",
                "section_kind": "purpose"
            }],
            "dependency_operations": []
        })
        .to_string();
        let edit = format!(
            "POST /api/coordinator/edit?workspace={beta_key}&project=P02 HTTP/1.1\r\nHost: \
             localhost\r\nContent-Type: application/json\r\nContent-Length: \
             {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let edit_response = request(&server, edit.as_bytes()).await;
        assert!(edit_response.starts_with("HTTP/1.1 200 OK\r\n"));

        for (workspace, expected_generation, expected_heading) in
            [(alpha_key, 0, None), (beta_key, 1, Some("Beta only"))]
        {
            let read = format!(
                "GET /api/document?workspace={workspace}&project=P02&path=P02 \
                 HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n"
            );
            let response = request(&server, read.as_bytes()).await;
            assert!(response.starts_with("HTTP/1.1 200 OK\r\n"));
            let response_body = response.split_once("\r\n\r\n").expect("response").1;
            let document: serde_json::Value =
                serde_json::from_str(response_body).expect("document JSON");
            assert_eq!(document["generation"], expected_generation);
            let headings = document["sections"]
                .as_array()
                .expect("sections")
                .iter()
                .filter_map(|section| section["heading"].as_str())
                .collect::<Vec<_>>();
            assert_eq!(
                headings.contains(&"Beta only"),
                expected_heading == Some("Beta only")
            );
        }
    }

    #[test]
    fn p04_c01_t07_static_guidance_and_manifests_match_final_contract() {
        const GUIDANCE: &[(&str, &str)] = &[
            ("README.md", include_str!("../../README.md")),
            (
                "docs/conformance.md",
                include_str!("../../docs/conformance.md"),
            ),
            (
                "docs/coordination-authority.md",
                include_str!("../../docs/coordination-authority.md"),
            ),
            ("docs/dashboard.md", include_str!("../../docs/dashboard.md")),
            (
                "docs/mcp-reference.md",
                include_str!("../../docs/mcp-reference.md"),
            ),
            ("docs/storage.md", include_str!("../../docs/storage.md")),
            (
                "skills/agents-template/SKILL.md",
                include_str!("../../skills/agents-template/SKILL.md"),
            ),
            (
                "skills/agents-template/references/repository-guide-template.md",
                include_str!(
                    "../../skills/agents-template/references/repository-guide-template.md"
                ),
            ),
            (
                "skills/coordination/SKILL.md",
                include_str!("../../skills/coordination/SKILL.md"),
            ),
            (
                "skills/instruction-review/SKILL.md",
                include_str!("../../skills/instruction-review/SKILL.md"),
            ),
            (
                "skills/review/SKILL.md",
                include_str!("../../skills/review/SKILL.md"),
            ),
            (
                "skills/sprawl-review/SKILL.md",
                include_str!("../../skills/sprawl-review/SKILL.md"),
            ),
            (
                "skills/worker/SKILL.md",
                include_str!("../../skills/worker/SKILL.md"),
            ),
            (
                "skills/workflow/SKILL.md",
                include_str!("../../skills/workflow/SKILL.md"),
            ),
            (
                "skills/workflow/references/canonical-gate.md",
                include_str!("../../skills/workflow/references/canonical-gate.md"),
            ),
            (
                "agent-profiles/surgeist-adjudicator.toml",
                include_str!("../../agent-profiles/surgeist-adjudicator.toml"),
            ),
            (
                "agent-profiles/surgeist-holistic-reviewer.toml",
                include_str!("../../agent-profiles/surgeist-holistic-reviewer.toml"),
            ),
            (
                "agent-profiles/surgeist-instruction-reviewer.toml",
                include_str!("../../agent-profiles/surgeist-instruction-reviewer.toml"),
            ),
            (
                "agent-profiles/surgeist-planning-reviewer.toml",
                include_str!("../../agent-profiles/surgeist-planning-reviewer.toml"),
            ),
            (
                "agent-profiles/surgeist-root-integration-reviewer.toml",
                include_str!("../../agent-profiles/surgeist-root-integration-reviewer.toml"),
            ),
            (
                "agent-profiles/surgeist-sprawl-reviewer.toml",
                include_str!("../../agent-profiles/surgeist-sprawl-reviewer.toml"),
            ),
            (
                "agent-profiles/surgeist-sprawl-sub-reviewer.toml",
                include_str!("../../agent-profiles/surgeist-sprawl-sub-reviewer.toml"),
            ),
            (
                "agent-profiles/surgeist-task-reviewer.toml",
                include_str!("../../agent-profiles/surgeist-task-reviewer.toml"),
            ),
            (
                "agent-profiles/surgeist-worker.toml",
                include_str!("../../agent-profiles/surgeist-worker.toml"),
            ),
        ];
        const STALE_RUNTIME_WORDING: &[&str] = &[
            "installed Codex plugin",
            "installed `surgeist-agent` plugin",
            "install or update the plugin",
            "update the plugin or ask",
            "plugin install, update, or Codex restart",
            "restart Codex",
            "Codex can then restart",
            "plugin startup or registration",
            "plugin process",
            "plugin cache",
            "plugin-cache infrastructure",
            "[plugins.\"surgeist-agent@personal\"]",
            ".mcp_servers.surgeist-coordination",
        ];
        let mut failures = Vec::new();
        for (path, content) in GUIDANCE {
            for stale in STALE_RUNTIME_WORDING {
                if content.contains(stale) {
                    failures.push(format!("{path} retains stale runtime wording {stale:?}"));
                }
            }
            if content.contains("surgeist-agent:coordination:v4") {
                failures.push(format!("{path} retains the v4 schema identity"));
            }
        }

        let readme = include_str!("../../README.md");
        for required in [
            "surgeist-agent:coordination:v5",
            "coordinator_create",
            "strict manifest v2",
            "allocation cursor",
            "full `WorkspaceProvenanceKey`",
            "23-tool",
            "reviewed immediately",
        ] {
            if !readme.contains(required) {
                failures.push(format!("README.md is missing {required:?}"));
            }
        }

        let storage = include_str!("../../docs/storage.md");
        for required in [
            "surgeist-agent:coordination:v5",
            "allocation cursor",
            "coordination_create_receipts",
            "coordination_import_receipts",
        ] {
            if !storage.contains(required) {
                failures.push(format!("docs/storage.md is missing {required:?}"));
            }
        }

        let dashboard = include_str!("../../docs/dashboard.md");
        for required in [
            "WorkspaceProvenanceKey",
            "exactly one workspace and project",
            "display labels",
            "does not select a fallback",
        ] {
            if !dashboard.contains(required) {
                failures.push(format!("docs/dashboard.md is missing {required:?}"));
            }
        }

        let coordination = include_str!("../../skills/coordination/SKILL.md");
        for required in [
            "exactly 23 tools",
            "WorkspaceProvenanceKey",
            "display labels",
            "strict manifest v2",
            "allocation cursor",
            "reviewed immediately",
        ] {
            if !coordination.contains(required) {
                failures.push(format!(
                    "skills/coordination/SKILL.md is missing {required:?}"
                ));
            }
        }

        let plugin: serde_json::Value =
            serde_json::from_str(include_str!("../../.codex-plugin/plugin.json"))
                .expect("plugin manifest JSON");
        let long_description = plugin["interface"]["longDescription"]
            .as_str()
            .expect("plugin long description");
        for required in [
            "v5",
            "server-owned hierarchy",
            "coordinator_create",
            "full-provenance",
            "strict import",
            "manifest v2",
            "allocation cursor",
            "immediate task review",
            "23-tool",
        ] {
            if !long_description.contains(required) {
                failures.push(format!("plugin longDescription is missing {required:?}"));
            }
        }
        assert_eq!(plugin["mcpServers"], "./.mcp.json");

        let mcp: serde_json::Value =
            serde_json::from_str(include_str!("../../.mcp.json")).expect("MCP manifest JSON");
        assert!(mcp["mcpServers"]["surgeist-coordination"].is_object());

        assert!(
            failures.is_empty(),
            "static contract drift:\n{}",
            failures.join("\n")
        );
    }

    #[tokio::test]
    async fn p04_c01_t03_dashboard_snapshot_and_edit_require_full_provenance_selector() {
        let (store, provenance_key) = same_repository_fixture().await;
        let boundary = CoordinationCommandBoundary::new(store);
        let snapshot = boundary.snapshot().await.expect("dashboard snapshot");
        let snapshot_workspace_key = snapshot
            .workspaces
            .first()
            .expect("dashboard workspace")
            .workspace_key
            .clone();
        let edit = CoordinatorEditRequest {
            path: "P02".into(),
            expected_generation: 0,
            document_operations: vec![DocumentEditInput::Insert {
                parent_section_id: None,
                ordinal: 1,
                heading: "Purpose".into(),
                body: "Provenance-selected boundary".into(),
                section_kind: SectionKindInput::Purpose,
            }],
            dependency_operations: Vec::new(),
        };

        let display_label_edit = boundary.edit("alpha", edit.clone()).await;
        let provenance_edit = boundary.edit(provenance_key.as_str(), edit).await;
        assert!(
            display_label_edit.is_err(),
            "test mode exposed workspace_key={snapshot_workspace_key:?}, accepted the display \
             label edit as {display_label_edit:?}, and then observed full-key behavior \
             {provenance_edit:?}"
        );
        let display_label_failure = display_label_edit
            .expect_err("display label selector must be rejected")
            .into_failure();
        assert_eq!(display_label_failure.code, "corrupt_ledger");
        assert!(
            display_label_failure
                .message
                .contains("repository provenance key")
        );
        assert_eq!(snapshot_workspace_key, provenance_key.as_str());
        let suffix = snapshot_workspace_key
            .strip_prefix("repo-sha256:")
            .expect("full provenance prefix");
        assert_eq!(suffix.len(), 64);
        assert!(
            suffix
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        );
        let live_edit = provenance_edit.expect("full provenance selector edit");
        assert_eq!(live_edit.path, "P02");
        assert_eq!(live_edit.operation, "coordinator_edit");
        assert_eq!(live_edit.detail, "typed edit applied");
    }

    #[tokio::test]
    async fn multiple_same_repository_projects_and_stale_http_mcp_shapes_are_exact() {
        let (store, provenance_key) = same_repository_fixture().await;
        let boundary = CoordinationCommandBoundary::new(store.clone());
        let edit = CoordinatorEditRequest {
            path: "P02".into(),
            expected_generation: 0,
            document_operations: vec![DocumentEditInput::Insert {
                parent_section_id: None,
                ordinal: 1,
                heading: "Purpose".into(),
                body: "Shared boundary".into(),
                section_kind: SectionKindInput::Purpose,
            }],
            dependency_operations: Vec::new(),
        };
        boundary
            .edit(provenance_key.as_str(), edit.clone())
            .await
            .expect("first edit");
        let direct_failure = boundary
            .edit(provenance_key.as_str(), edit.clone())
            .await
            .expect_err("stale MCP-boundary edit")
            .into_failure();
        assert_eq!(direct_failure.code, "stale_generation");
        assert_eq!(direct_failure.expected_generation, Some(0));
        assert_eq!(direct_failure.observed_generation, Some(1));

        let server =
            DashboardServer::bind(store, SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0))
                .await
                .expect("dashboard");
        let snapshot = request(
            &server,
            b"GET /api/snapshot HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
        )
        .await;
        let snapshot_body = snapshot.split_once("\r\n\r\n").expect("response").1;
        let snapshot_value: serde_json::Value =
            serde_json::from_str(snapshot_body).expect("snapshot JSON");
        let projects = snapshot_value["workspaces"][0]["projects"]
            .as_array()
            .expect("projects");
        assert_eq!(projects.len(), 2);
        assert_eq!(projects[0]["repository_root"], "/workspace/shared");
        assert_eq!(projects[1]["repository_root"], "/workspace/shared");

        let body = serde_json::json!({
            "path": "P02",
            "expected_generation": 0,
            "document_operations": [{
                "operation": "insert",
                "parent_section_id": null,
                "ordinal": 1,
                "heading": "Purpose",
                "body": "Shared boundary",
                "section_kind": "purpose"
            }],
            "dependency_operations": []
        })
        .to_string();
        let raw = format!(
            "POST /api/coordinator/edit?workspace={provenance_key}&project=P02 HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let response = request(&server, raw.as_bytes()).await;
        assert!(response.starts_with("HTTP/1.1 409 Conflict\r\n"));
        let response_body = response.split_once("\r\n\r\n").expect("response").1;
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(response_body).expect("HTTP failure"),
            serde_json::to_value(direct_failure).expect("MCP-boundary failure")
        );
    }

    #[tokio::test]
    async fn same_workspace_projects_never_share_findings_verification_or_git_evidence() {
        let (store, workspace_id, _) = same_repository_projects(&["P07", "P10"]).await;
        seed_project_evidence(&store, &workspace_id, "P07").await;
        seed_project_evidence(&store, &workspace_id, "P10").await;

        let snapshot = CoordinationCommandBoundary::new(store)
            .snapshot()
            .await
            .expect("dashboard snapshot");
        let workspace = snapshot.workspaces.first().expect("workspace");
        for project_path in ["P07", "P10"] {
            let project = workspace
                .projects
                .iter()
                .find(|project| project.path == project_path)
                .expect("project");
            assert_eq!(project.repository_root, "/workspace/shared");
            let mut finding_summaries = project
                .findings
                .iter()
                .map(|finding| finding.summary.as_str())
                .collect::<Vec<_>>();
            finding_summaries.sort_unstable();
            assert_eq!(
                finding_summaries,
                [
                    format!("{project_path}-implementation"),
                    format!("{project_path}-planning"),
                ]
            );
            assert_eq!(project.verification.len(), 1);
            assert_eq!(project.verification[0]["project"], project_path);
            assert_eq!(project.git.bases.len(), 1);
            assert_eq!(project.git.bases[0]["project"], project_path);
            assert_eq!(project.git.spans.len(), 1);
            assert_eq!(
                project.git.spans[0]["target_path"],
                format!("{project_path}/I01/S01/C01/T01")
            );
            assert_eq!(
                project.git.spans[0]["head_commit"],
                format!("head-{project_path}")
            );
        }
        assert!(!path_belongs_to_project("P070", "P07"));
    }

    #[tokio::test]
    async fn same_project_path_in_distinct_workspaces_has_only_its_own_revision_labels() {
        let store = CoordinationStore::open_memory().await.expect("store");
        let (alpha, alpha_key) = add_workspace_project(&store, "alpha-revisions", "Alpha").await;
        let (beta, beta_key) = add_workspace_project(&store, "beta-revisions", "Beta").await;
        let connection = store.database.connect().expect("connection");
        seed_dashboard_revision(&connection, &alpha, 2).await;
        seed_dashboard_revision(&connection, &beta, 2).await;
        seed_dashboard_revision(&connection, &alpha, 3).await;

        let snapshot = CoordinationCommandBoundary::new(store)
            .snapshot()
            .await
            .expect("dashboard snapshot");
        for (workspace_key, expected_revisions) in [
            (alpha_key, ["P02/V03", "P02/V02", "P02/V01"].as_slice()),
            (beta_key, ["P02/V02", "P02/V01"].as_slice()),
        ] {
            let workspace = snapshot
                .workspaces
                .iter()
                .find(|workspace| workspace.workspace_key == workspace_key.as_str())
                .expect("workspace");
            let project = workspace
                .projects
                .iter()
                .find(|project| project.path == "P02")
                .expect("project");
            let entity = project
                .entities
                .iter()
                .find(|entity| entity.path == "P02")
                .expect("project entity");
            assert_eq!(entity.revisions, expected_revisions);
        }
    }

    #[tokio::test]
    async fn corrupt_dashboard_evidence_is_a_visible_store_failure() {
        let (store, workspace_id, _) = same_repository_projects(&["P07"]).await;
        seed_project_evidence(&store, &workspace_id, "P07").await;
        store
            .database
            .connect()
            .expect("connection")
            .sql_execute(
                "UPDATE coordination_verification_runs SET bundle_json = '{' WHERE run_id = 'run-P07'",
                Vec::<Value>::new(),
            )
            .await
            .expect("corrupt evidence");

        let failure = CoordinationCommandBoundary::new(store)
            .snapshot()
            .await
            .expect_err("corrupt evidence must fail")
            .into_failure();
        assert_eq!(failure.code, "coordination_rejected");
        assert!(failure.message.contains("planning projection is corrupt"));
        assert!(failure.message.contains("verification"));
    }

    #[tokio::test]
    async fn negative_dashboard_projection_numbers_are_a_visible_store_failure() {
        let (store, workspace_id, _) = same_repository_projects(&["P07"]).await;
        let connection = store.database.connect().expect("connection");
        connection
            .sql_execute("PRAGMA ignore_check_constraints = ON", Vec::<Value>::new())
            .await
            .expect("allow corruption fixture");
        connection
            .sql_execute(
                "UPDATE coordination_document_projection
                 SET generation = -1
                 WHERE workspace_id = ?",
                vec![Value::Text(workspace_id.to_string())],
            )
            .await
            .expect("corrupt generation");

        let failure = CoordinationCommandBoundary::new(store)
            .snapshot()
            .await
            .expect_err("negative generation must fail")
            .into_failure();
        assert_eq!(failure.code, "coordination_rejected");
        assert!(failure.message.contains("planning projection is corrupt"));
        assert!(failure.message.contains("generation"));
    }
}
