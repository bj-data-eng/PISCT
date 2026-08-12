use std::net::SocketAddr;

use serde::Deserialize;
use serde::Serialize;

use super::{
    command_boundary::{
        CoordinationCommandBoundary, PublishDocumentRevision, SnapshotCommandError,
    },
    dashboard_projection::SerializedDashboardSnapshot,
    dashboard_transport::{DashboardTransport, HttpRequest, HttpResponse},
    domain::WorkspaceProvenanceKey,
    mcp::{ToolError, ToolFailure, invalid},
    role::{
        ActionStatusView, CoordinatorEditRequest, DashboardInfo, DocumentReadRequest,
        FindingStatusView, GitEvidenceView, GitOperationStatusView, LifecycleStageInput,
        PlanningStatusView, ScopedStatusView, StatusRequest, StatusView, WorkspaceStatusView,
    },
    store::CoordinationStore,
};

const DASHBOARD_HTML: &str = include_str!("../../assets/dashboard.html");
const DASHBOARD_ROUTING_JS: &str = include_str!("../../assets/dashboard-routing.js");
const SNAPSHOT_UNAVAILABLE_JSON: &[u8] = br#"{"code":"snapshot_unavailable","message":"dashboard snapshot is temporarily unavailable","retryable":true}"#;

pub(super) use super::dashboard_transport::DashboardServerError;

#[derive(Debug)]
pub struct DashboardServer {
    info: DashboardInfo,
    _transport: DashboardTransport,
    #[cfg(test)]
    repository_mutations: std::sync::Arc<super::store::RepositoryMutationAdmissionRegistry>,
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

    #[cfg(test)]
    async fn bind_with_snapshot_resource_error(
        store: CoordinationStore,
        address: SocketAddr,
        error: super::dashboard_projection::DashboardSnapshotError,
    ) -> Result<Self, DashboardServerError> {
        Self::bind_boundary(
            CoordinationCommandBoundary::with_snapshot_resource_error(store, error),
            address,
        )
        .await
    }

    async fn bind_inner(
        store: CoordinationStore,
        address: SocketAddr,
    ) -> Result<Self, DashboardServerError> {
        Self::bind_boundary(CoordinationCommandBoundary::new(store), address).await
    }

    async fn bind_boundary(
        boundary: CoordinationCommandBoundary,
        address: SocketAddr,
    ) -> Result<Self, DashboardServerError> {
        #[cfg(test)]
        let repository_mutations = std::sync::Arc::clone(boundary.repository_mutation_registry());
        let transport = DashboardTransport::bind(address, move |request| {
            let boundary = boundary.clone();
            async move { route_request(&boundary, &request).await }
        })
        .await?;
        let local_address = transport.local_address();
        let info = DashboardInfo {
            dashboard_url: format!("http://{local_address}/dashboard"),
            binding: local_address.to_string(),
            local_only: true,
        };
        Ok(Self {
            info,
            _transport: transport,
            #[cfg(test)]
            repository_mutations,
        })
    }

    #[must_use]
    pub fn info(&self) -> DashboardInfo {
        self.info.clone()
    }

    #[must_use]
    pub fn url(&self) -> &str {
        &self.info.dashboard_url
    }

    #[cfg(test)]
    pub(super) const fn repository_mutation_registry(
        &self,
    ) -> &std::sync::Arc<super::store::RepositoryMutationAdmissionRegistry> {
        &self.repository_mutations
    }

    #[cfg(test)]
    pub(super) async fn shutdown(self) -> usize {
        self._transport.shutdown().await
    }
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
        snapshot_response(boundary.snapshot().await)
    }
}

fn snapshot_response(
    result: Result<SerializedDashboardSnapshot, SnapshotCommandError>,
) -> HttpResponse {
    match result {
        Ok(snapshot) => HttpResponse::owned_json(200, "OK", snapshot.into_json()),
        Err(SnapshotCommandError::Resource(_error)) => HttpResponse::owned_json(
            503,
            "Service Unavailable",
            SNAPSHOT_UNAVAILABLE_JSON.to_vec(),
        ),
        Err(SnapshotCommandError::Tool(error)) => command_response::<()>(Err(error)),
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
            .search_dashboard(&scope.workspace, scope.project, query)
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
    dashboard_status_response(
        boundary
            .status(
                &scope.workspace,
                None,
                StatusRequest {
                    path: Some(scope.project),
                    format: None,
                    review_page: None,
                },
            )
            .await,
    )
}

#[derive(Debug, Serialize)]
struct DashboardStatusView {
    workspace: WorkspaceStatusView,
    scope: Option<DashboardScopedStatusView>,
}

#[derive(Debug, Serialize)]
struct DashboardScopedStatusView {
    scope: String,
    lifecycle_stage: LifecycleStageInput,
    planning: PlanningStatusView,
    actions: Vec<ActionStatusView>,
    findings: Vec<FindingStatusView>,
    git_evidence: GitEvidenceView,
    generated_operation: Option<GitOperationStatusView>,
    publication: Option<GitOperationStatusView>,
}

impl From<StatusView> for DashboardStatusView {
    fn from(value: StatusView) -> Self {
        let StatusView { workspace, scope } = value;
        let scope = scope.map(|scope| {
            let ScopedStatusView {
                scope,
                lifecycle_stage,
                reopen: _,
                planning,
                actions,
                findings,
                finding_count: _,
                findings_truncated: _,
                current_clean_evidence_count: _,
                current_changes_requested_evidence_count: _,
                review_records: _,
                git_evidence,
                generated_operation,
                publication,
            } = scope;
            DashboardScopedStatusView {
                scope,
                lifecycle_stage,
                planning,
                actions,
                findings,
                git_evidence,
                generated_operation,
                publication,
            }
        });
        Self { workspace, scope }
    }
}

fn dashboard_status_response(result: Result<StatusView, ToolError>) -> HttpResponse {
    command_response(result.map(DashboardStatusView::from))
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

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr};

    use super::*;
    use crate::coordination::{
        bootstrap::NormalizedBootstrapImport,
        dashboard_projection::DashboardSnapshotError,
        domain::{CanonicalRepositoryRoot, CommandId, NormalizedCommand, WorkspaceId},
        path::HierarchyPath,
        role::{DocumentEditInput, SectionKindInput},
        transaction_boundary::StoreSql as _,
    };
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpStream,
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
    async fn snapshot_resource_failures_return_fixed_service_unavailable() {
        let errors = [
            DashboardSnapshotError::SnapshotDeadlineExceeded,
            DashboardSnapshotError::SnapshotLimitExceeded {
                collection: "workspaces",
                limit: 32,
            },
            DashboardSnapshotError::SnapshotByteBudgetExceeded,
            DashboardSnapshotError::SnapshotOutputLimitExceeded,
        ];
        let diagnostics = errors
            .iter()
            .map(ToString::to_string)
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(diagnostics.len(), errors.len());

        let mut canonical_response = None;
        for error in errors {
            let store = CoordinationStore::open_memory_isolated()
                .await
                .expect("store");
            let server = DashboardServer::bind_with_snapshot_resource_error(
                store,
                SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
                error,
            )
            .await
            .expect("dashboard");

            let response = request(
                &server,
                b"GET /api/snapshot HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
            )
            .await;

            if let Some(canonical_response) = &canonical_response {
                assert_eq!(&response, canonical_response);
            } else {
                canonical_response = Some(response.clone());
            }
            let (headers, body) = response.split_once("\r\n\r\n").expect("HTTP response");
            let headers = headers.lines().collect::<std::collections::BTreeSet<_>>();
            let expected_content_length =
                format!("Content-Length: {}", SNAPSHOT_UNAVAILABLE_JSON.len());
            assert!(headers.contains("HTTP/1.1 503 Service Unavailable"));
            assert!(headers.contains("Content-Type: application/json; charset=utf-8"));
            assert!(headers.contains(expected_content_length.as_str()));
            assert!(headers.contains("Cache-Control: no-store, max-age=0"));
            assert!(headers.contains("Cross-Origin-Opener-Policy: same-origin"));
            assert!(headers.contains("Cross-Origin-Resource-Policy: same-origin"));
            assert!(headers.contains("Referrer-Policy: no-referrer"));
            assert!(headers.contains("X-Content-Type-Options: nosniff"));
            assert!(headers.contains("X-Frame-Options: DENY"));
            assert!(headers.contains("Connection: close"));
            assert!(
                headers
                    .iter()
                    .any(|header| header.starts_with("Content-Security-Policy: "))
            );
            assert!(
                headers
                    .iter()
                    .any(|header| header.starts_with("Permissions-Policy: "))
            );
            assert_eq!(body.as_bytes(), SNAPSHOT_UNAVAILABLE_JSON);
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(body).expect("failure JSON"),
                serde_json::json!({
                    "code": "snapshot_unavailable",
                    "message": "dashboard snapshot is temporarily unavailable",
                    "retryable": true,
                })
            );
        }
    }

    #[tokio::test]
    async fn ordinary_snapshot_route_preserves_json_meaning() {
        let store = CoordinationStore::open_memory_isolated()
            .await
            .expect("store");
        let server =
            DashboardServer::bind(store, SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0))
                .await
                .expect("dashboard");

        let response = request(
            &server,
            b"GET /api/snapshot HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
        )
        .await;

        assert!(response.starts_with("HTTP/1.1 200 OK\r\n"));
        let body = response.split_once("\r\n\r\n").expect("response body").1;
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(body).expect("snapshot JSON"),
            serde_json::json!({
                "schema": "surgeist-agent:coordination:dashboard:v1",
                "workspaces": [],
            })
        );
    }

    #[tokio::test]
    async fn rejects_non_loopback_binding() {
        let store = CoordinationStore::open_memory_isolated()
            .await
            .expect("store");
        let error =
            DashboardServer::bind(store, SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0))
                .await
                .expect_err("remote bind");
        assert!(matches!(error, DashboardServerError::NonLoopback(_)));
    }

    #[tokio::test]
    async fn exact_routes_have_security_headers_and_bounded_bodies() {
        let store = CoordinationStore::open_memory_isolated()
            .await
            .expect("store");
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
        let store = CoordinationStore::open_memory_isolated()
            .await
            .expect("store");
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

    #[tokio::test]
    async fn issue_and_reopen_views_add_no_dashboard_mutation_routes() {
        let store = CoordinationStore::open_memory_isolated()
            .await
            .expect("store");
        let server =
            DashboardServer::bind(store, SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0))
                .await
                .expect("dashboard");

        for path in [
            "/api/coordinator/issue",
            "/api/coordinator/reopen",
            "/api/issues",
            "/api/reopen",
        ] {
            let request_bytes = format!(
                "POST {path} HTTP/1.1\r\nHost: localhost\r\nContent-Type: \
                 application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
            );
            let response = request(&server, request_bytes.as_bytes()).await;
            assert!(
                response.starts_with("HTTP/1.1 404 Not Found\r\n"),
                "unexpected dashboard mutation route {path}: {response}"
            );
        }

        for path in ["/api/coordinator/edit", "/api/coordinator/publish-revision"] {
            let request_bytes = format!(
                "POST {path} HTTP/1.1\r\nHost: localhost\r\nContent-Type: text/plain\r\n\
                 Content-Length: 2\r\nConnection: close\r\n\r\n{{}}"
            );
            let response = request(&server, request_bytes.as_bytes()).await;
            assert!(
                response.starts_with("HTTP/1.1 415 Unsupported Media Type\r\n"),
                "existing dashboard route changed or disappeared for {path}: {response}"
            );
        }
    }

    async fn same_repository_fixture() -> (CoordinationStore, WorkspaceProvenanceKey) {
        let (store, _, provenance_key) = same_repository_projects(&["P02", "P03"]).await;
        (store, provenance_key)
    }

    async fn same_repository_projects(
        paths: &[&str],
    ) -> (CoordinationStore, WorkspaceId, WorkspaceProvenanceKey) {
        let store = CoordinationStore::open_memory_isolated()
            .await
            .expect("store");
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
    fn dashboard_scope_requires_full_provenance_and_project_path() {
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
    async fn equal_project_paths_route_to_exact_workspace() {
        let store = CoordinationStore::open_memory_isolated()
            .await
            .expect("store");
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

    #[tokio::test]
    async fn dashboard_snapshot_and_edit_require_full_provenance_selector() {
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
            sequence_operations: Vec::new(),
            expected_workspace_cursor: None,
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
        let live_edit = live_edit
            .into_operation_result()
            .expect("document-only edit returned a sequence receipt");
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
            sequence_operations: Vec::new(),
            expected_workspace_cursor: None,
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
    async fn dashboard_keeps_existing_bounded_current_finding_summary() {
        let (store, workspace_id, _) = same_repository_projects(&["P07", "P10"]).await;
        seed_project_evidence(&store, &workspace_id, "P07").await;
        seed_project_evidence(&store, &workspace_id, "P10").await;
        let connection = store.database.connect().expect("finding connection");
        connection
            .sql_execute(
                "UPDATE coordination_findings SET invalidated_sequence = 14
                 WHERE finding_id = 'finding-P10-planning'",
                Vec::<Value>::new(),
            )
            .await
            .expect("invalidate dashboard finding");
        let rows = (0..98)
            .map(|offset| {
                format!(
                    "('dashboard-current-{offset:03}', '{}', 'implementation', NULL, NULL, NULL, \
                     'assignment-P07', 'low', 'P07 current {offset:03}', 'bounded detail', \
                     'open', 13, NULL)",
                    workspace_id
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        connection
            .sql_execute_batch(format!(
                "INSERT INTO coordination_findings (
                     finding_id, workspace_id, finding_kind, snapshot_id, revision_id,
                     section_id, assignment_id, severity, summary, detail, disposition,
                     recorded_sequence, invalidated_sequence
                 ) VALUES {rows};"
            ))
            .await
            .expect("bounded dashboard findings");

        let snapshot = CoordinationCommandBoundary::new(store)
            .snapshot()
            .await
            .expect("dashboard snapshot");
        let workspace = snapshot.workspaces.first().expect("workspace");
        let project = workspace
            .projects
            .iter()
            .find(|project| project.path == "P07")
            .expect("P07 project");

        assert_eq!(project.findings.len(), 100);
        assert!(
            project
                .findings
                .iter()
                .all(|finding| !finding.summary.starts_with("P10-"))
        );
    }

    #[tokio::test]
    async fn dashboard_status_route_preserves_summary_only_shape_without_review_history() {
        let (store, workspace_id, provenance_key) = same_repository_projects(&["P07"]).await;
        let connection = store.database.connect().expect("review fixture connection");
        let assignment_id = "018f2000-0000-7000-8000-000000000700";
        connection
            .sql_execute(
                "INSERT INTO coordination_assignments (
                     assignment_id, workspace_id, target_path, generation, role, action_kind,
                     state, context_digest, planning_snapshot_id, git_basis_id, last_sequence
                 ) VALUES (?, ?, 'P07/I01', 1, 'worker', 'implement', 'completed',
                           'dashboard-review-context',
                           '018f2000-0000-7000-8000-000000000710',
                           'dashboard-review-basis', 1)",
                vec![
                    Value::Text(assignment_id.into()),
                    Value::Text(workspace_id.to_string()),
                ],
            )
            .await
            .expect("review fixture assignment");
        connection
            .sql_execute(
                "UPDATE coordination_role_projection_metadata
                 SET last_workspace_sequence = 2 WHERE workspace_id = ?",
                vec![Value::Text(workspace_id.to_string())],
            )
            .await
            .expect("review fixture cursor");
        connection
            .sql_execute(
                "INSERT INTO coordination_findings (
                     finding_id, workspace_id, finding_kind, snapshot_id, revision_id,
                     section_id, assignment_id, severity, summary, detail, disposition,
                     recorded_sequence, invalidated_sequence
                 ) VALUES
                     ('018f2000-0000-7000-8000-000000000701', ?, 'implementation', NULL,
                      NULL, NULL, ?, 'high', 'dashboard current summary',
                      'dashboard authored current detail', 'open', 1, NULL),
                     ('018f2000-0000-7000-8000-000000000702', ?, 'implementation', NULL,
                      NULL, NULL, ?, 'medium', 'dashboard invalidated history summary',
                      'dashboard authored invalidated detail', 'resolved', 1, 2)",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(assignment_id.into()),
                    Value::Text(workspace_id.to_string()),
                    Value::Text(assignment_id.into()),
                ],
            )
            .await
            .expect("review fixture findings");
        let server =
            DashboardServer::bind(store, SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0))
                .await
                .expect("dashboard");
        let raw = format!(
            "GET /api/status?workspace={provenance_key}&project=P07 HTTP/1.1\r\nHost: \
             localhost\r\nConnection: close\r\n\r\n"
        );

        let response = request(&server, raw.as_bytes()).await;

        assert!(
            response.starts_with("HTTP/1.1 200 OK\r\n"),
            "unexpected dashboard response: {response}"
        );
        let body = response.split_once("\r\n\r\n").expect("response body").1;
        let status: serde_json::Value = serde_json::from_str(body).expect("status JSON");
        assert_eq!(
            status["scope"]
                .as_object()
                .expect("scoped dashboard status")
                .keys()
                .map(String::as_str)
                .collect::<std::collections::BTreeSet<_>>(),
            std::collections::BTreeSet::from([
                "actions",
                "findings",
                "generated_operation",
                "git_evidence",
                "lifecycle_stage",
                "planning",
                "publication",
                "scope",
            ])
        );
        assert_eq!(
            status["scope"]["findings"].as_array().map(Vec::len),
            Some(1)
        );
        assert_eq!(
            status["scope"]["findings"][0]["summary"],
            "dashboard current summary"
        );
        for private_history in [
            "review_records",
            "dashboard authored current detail",
            "dashboard invalidated history summary",
            "dashboard authored invalidated detail",
            "018f2000-0000-7000-8000-000000000702",
        ] {
            assert!(
                !body.contains(private_history),
                "dashboard status exposed {private_history}"
            );
        }
    }

    #[tokio::test]
    async fn same_project_path_in_distinct_workspaces_has_only_its_own_revision_labels() {
        let store = CoordinationStore::open_memory_isolated()
            .await
            .expect("store");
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
