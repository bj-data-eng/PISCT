use std::{fmt, net::SocketAddr, time::Duration};

use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    task::JoinHandle,
};

use crate::{
    model::{DashboardInfo, DashboardSnapshot, WorkQueueRequest},
    store::{StoreError, TelemetryStore, now_ms},
};

const DASHBOARD_HTML: &str = include_str!("../assets/dashboard.html");
const DASHBOARD_ROUTING_JS: &str = include_str!("../assets/dashboard-routing.js");
const MAX_REQUEST_BYTES: usize = 8 * 1024;

#[derive(Debug)]
pub struct DashboardServer {
    info: DashboardInfo,
    task: JoinHandle<()>,
}

impl DashboardServer {
    /// Bind the read-only dashboard to a loopback socket.
    ///
    /// # Errors
    ///
    /// Returns an error when the address is not loopback or the socket cannot be bound.
    pub async fn bind(
        store: TelemetryStore,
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
            dashboard_url: format!("http://{local_address}/"),
            binding: local_address.to_string(),
            local_only: true,
        };

        let task = tokio::spawn(async move {
            loop {
                let Ok((stream, _peer)) = listener.accept().await else {
                    break;
                };
                let store = store.clone();
                tokio::spawn(async move {
                    let _ = serve_connection(stream, &store).await;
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

async fn serve_connection(
    mut stream: TcpStream,
    store: &TelemetryStore,
) -> Result<(), std::io::Error> {
    let mut request = [0_u8; MAX_REQUEST_BYTES];
    let bytes_read =
        match tokio::time::timeout(Duration::from_secs(2), stream.read(&mut request)).await {
            Ok(result) => result?,
            Err(_) => return Ok(()),
        };
    if bytes_read == 0 {
        return Ok(());
    }

    let request_text = String::from_utf8_lossy(&request[..bytes_read]);
    let mut parts = request_text
        .lines()
        .next()
        .unwrap_or_default()
        .split_whitespace();
    let method = parts.next().unwrap_or_default();
    let path = parts
        .next()
        .unwrap_or_default()
        .split('?')
        .next()
        .unwrap_or_default();
    let is_head = method == "HEAD";

    if method != "GET" && !is_head {
        return write_response(
            &mut stream,
            405,
            "Method Not Allowed",
            "application/json; charset=utf-8",
            r#"{"error":"read-only endpoint"}"#,
            is_head,
        )
        .await;
    }

    match path {
        "/" | "/dashboard" => {
            write_response(
                &mut stream,
                200,
                "OK",
                "text/html; charset=utf-8",
                DASHBOARD_HTML,
                is_head,
            )
            .await
        }
        "/dashboard-routing.js" => write_dashboard_routing(&mut stream, is_head).await,
        "/api/snapshot" => match dashboard_snapshot(store).await {
            Ok(snapshot) => {
                let body = serde_json::to_string(&snapshot).unwrap_or_else(|error| {
                    serde_json::json!({ "error": error.to_string() }).to_string()
                });
                write_response(
                    &mut stream,
                    200,
                    "OK",
                    "application/json; charset=utf-8",
                    &body,
                    is_head,
                )
                .await
            }
            Err(error) => {
                let body = serde_json::json!({ "error": error.to_string() }).to_string();
                write_response(
                    &mut stream,
                    500,
                    "Internal Server Error",
                    "application/json; charset=utf-8",
                    &body,
                    is_head,
                )
                .await
            }
        },
        "/healthz" => {
            write_response(
                &mut stream,
                200,
                "OK",
                "application/json; charset=utf-8",
                r#"{"status":"ok","local_only":true}"#,
                is_head,
            )
            .await
        }
        _ => {
            write_response(
                &mut stream,
                404,
                "Not Found",
                "application/json; charset=utf-8",
                r#"{"error":"not found"}"#,
                is_head,
            )
            .await
        }
    }
}

async fn write_dashboard_routing(
    stream: &mut TcpStream,
    is_head: bool,
) -> Result<(), std::io::Error> {
    write_response(
        stream,
        200,
        "OK",
        "application/javascript; charset=utf-8",
        DASHBOARD_ROUTING_JS,
        is_head,
    )
    .await
}

async fn dashboard_snapshot(store: &TelemetryStore) -> Result<DashboardSnapshot, StoreError> {
    let mut workspaces = Vec::new();
    for workspace in store.workspace_summaries(100).await? {
        let request = WorkQueueRequest {
            workspace_id: workspace.workspace_id,
            scope: None,
            include_archived: Some(true),
            format: None,
        }
        .normalize()
        .map_err(|error| {
            StoreError::CorruptProjection(format!(
                "persisted dashboard workspace identifier is invalid: {error}"
            ))
        })?;
        workspaces.push(store.work_queue(&request).await?);
    }

    Ok(DashboardSnapshot {
        generated_at_ms: now_ms()?,
        workspaces,
        coordination_runs: store.coordination_runs_all().await?,
        recent_events: store.recent_events(200).await?,
    })
}

async fn write_response(
    stream: &mut TcpStream,
    status: u16,
    reason: &str,
    content_type: &str,
    body: &str,
    is_head: bool,
) -> Result<(), std::io::Error> {
    let headers = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nContent-Security-Policy: default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; connect-src 'self'; img-src 'self' data:; base-uri 'none'; frame-ancestors 'none'\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(headers.as_bytes()).await?;
    if !is_head {
        stream.write_all(body.as_bytes()).await?;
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
            Self::NonLoopback(address) => write!(
                formatter,
                "dashboard address {address} is not loopback; local-only binding is required"
            ),
            Self::Bind { address, source } => {
                write!(formatter, "failed to bind dashboard at {address}: {source}")
            }
            Self::LocalAddress(source) => {
                write!(formatter, "failed to read dashboard address: {source}")
            }
        }
    }
}

impl std::error::Error for DashboardServerError {}

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr};

    use super::*;

    async fn request(server: &DashboardServer, request_line: &str) -> String {
        let address: SocketAddr = server.info().binding.parse().expect("dashboard address");
        let mut stream = TcpStream::connect(address).await.expect("connect");
        let request = format!("{request_line}\r\nHost: localhost\r\nConnection: close\r\n\r\n");
        stream
            .write_all(request.as_bytes())
            .await
            .expect("write request");
        let mut response = Vec::new();
        stream
            .read_to_end(&mut response)
            .await
            .expect("read response");
        String::from_utf8(response).expect("UTF-8 response")
    }

    #[tokio::test]
    async fn rejects_non_loopback_binding() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let address = SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0);
        let error = DashboardServer::bind(store, address)
            .await
            .expect_err("public bind must fail");
        assert!(matches!(error, DashboardServerError::NonLoopback(_)));
    }

    #[tokio::test]
    async fn does_not_reject_ipv4_loopback_outside_127_0_0_1() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let address = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(127, 42, 0, 1)), 0);
        let result = DashboardServer::bind(store, address).await;

        assert!(!matches!(result, Err(DashboardServerError::NonLoopback(_))));
    }

    #[tokio::test]
    async fn serves_exact_dashboard_routing_helper_for_get_and_head() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let server =
            DashboardServer::bind(store, SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0))
                .await
                .expect("dashboard");

        let get_response = request(&server, "GET /dashboard-routing.js HTTP/1.1").await;
        let (get_headers, get_body) = get_response
            .split_once("\r\n\r\n")
            .expect("GET response separator");
        assert!(get_headers.starts_with("HTTP/1.1 200 OK"));
        assert!(
            get_headers.contains("\r\nContent-Type: application/javascript; charset=utf-8\r\n")
        );
        let expected = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/assets/dashboard-routing.js"
        ))
        .expect("production dashboard routing helper");
        assert_eq!(get_body, expected);

        let head_response = request(&server, "HEAD /dashboard-routing.js HTTP/1.1").await;
        let (head_headers, head_body) = head_response
            .split_once("\r\n\r\n")
            .expect("HEAD response separator");
        assert!(head_headers.starts_with("HTTP/1.1 200 OK"));
        assert!(
            head_headers.contains("\r\nContent-Type: application/javascript; charset=utf-8\r\n")
        );
        assert!(head_headers.contains(&format!("\r\nContent-Length: {}\r\n", expected.len())));
        assert!(head_body.is_empty());
    }

    #[test]
    fn dashboard_loads_routing_helper_before_application_script() {
        let helper_index = DASHBOARD_HTML
            .find(r#"<script src="/dashboard-routing.js"></script>"#)
            .expect("dashboard routing helper script");
        let application_index = DASHBOARD_HTML
            .find("  <script>\n")
            .expect("dashboard application script");

        assert!(helper_index < application_index);
    }

    #[test]
    fn dashboard_has_workspace_accordion_without_removed_scope_surfaces() {
        for removed in [
            r#"id="scopeTabs""#,
            r#"id="scopeTabWorkspace""#,
            r#"id="scopeTabProject""#,
            r#"id="nextHeading""#,
            r#"id="nextStatus""#,
            r#"id="nextWork""#,
            "Next Eligible Work",
            "renderNext(",
        ] {
            assert!(
                !DASHBOARD_HTML.contains(removed),
                "removed dashboard surface remains: {removed}"
            );
        }

        assert!(DASHBOARD_HTML.contains(r#"id="toggleWorkspaces""#));
        assert!(DASHBOARD_HTML.contains(r#"node("button", "workspace-disclosure")"#));
        assert!(DASHBOARD_HTML.contains(r#"disclosure.setAttribute("aria-expanded""#));
        assert!(DASHBOARD_HTML.contains(r#"disclosure.setAttribute("aria-controls""#));
        assert!(DASHBOARD_HTML.contains("checked_out_by_workspace_id"));
        assert!(!DASHBOARD_HTML.contains(concat!("checked_", "in_by_workspace_id")));
    }

    #[test]
    fn dashboard_uses_bare_revision_and_checked_out_presentations() {
        assert!(DASHBOARD_HTML.contains(r"statusPresentation(value)"));
        assert!(DASHBOARD_HTML.contains(r"latestDirectRevision(project)"));
        assert!(DASHBOARD_HTML.contains(r"latestDirectRevision(initiative)"));
        assert!(
            DASHBOARD_HTML
                .contains(r#"node("span", "revision-label", cycle.spec_revision.revision)"#)
        );
        assert!(!DASHBOARD_HTML.contains(r#""Spec " +"#));
        assert!(!DASHBOARD_HTML.contains(r#""revision")"#));
    }

    #[test]
    fn dashboard_distinguishes_cycle_completion_review_and_closure_states() {
        for source in [
            "function cycleLifecycleMarkers(cycle)",
            r#"makeBadge("archived_closed")"#,
            r#"makeBadge("clean", "review-clean")"#,
            r#"makeBadge("not_clean", "review-not-clean")"#,
            r#"makeBadge("review_invalidated", "review-invalidated")"#,
            r#""cycle-lifecycle""#,
        ] {
            assert!(
                DASHBOARD_HTML.contains(source),
                "dashboard omitted lifecycle source: {source}"
            );
        }
        assert!(
            DASHBOARD_HTML
                .contains(r#"node("span", "revision-label", cycle.spec_revision.revision)"#),
            "stable cycle revision pill changed"
        );
        assert!(!DASHBOARD_HTML.contains("reopen_task("));
        assert!(!DASHBOARD_HTML.contains("record_cycle_review("));
        assert!(!DASHBOARD_HTML.contains("close_cycle("));
    }
}
