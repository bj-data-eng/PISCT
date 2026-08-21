use super::planning_review_support::{
    changes_report, planning_review_fixture, public_status, submit_planning_decision,
};
use super::support::*;
use super::*;

async fn register_dashboard_workspace(
    store: &CoordinationStore,
    workspace_key: &str,
    project_path: &str,
    worktree_root: &Path,
) -> WorkspaceId {
    let canonical_repository = CanonicalRepositoryRoot::normalize(worktree_root.to_string_lossy())
        .expect("canonical dashboard repository");
    let mut retired = Vec::new();
    if project_path == "P02" {
        retired.push(("P01", "archived"));
    }
    let packet = crate::coordination::bootstrap_tests::strict_packet(
        project_path,
        vec![
            crate::coordination::bootstrap_tests::project_entry(project_path),
            (
                format!("initiatives/{project_path}-I01-dashboard.md"),
                format!(
                    "# {project_path}/I01 Dashboard\n\n## 01. Objective\n\n\
                     Exercise dashboard focus.\n"
                )
                .into_bytes(),
            ),
        ],
        retired,
    );
    let command = NormalizedBootstrapImport::for_caller(
        CommandId::generate(),
        WorkspaceAllocationCursor::ZERO,
        packet,
        Title::normalize(format!("Workspace {workspace_key}")).expect("workspace title"),
        WorkspaceDisplayLabel::parse(workspace_key).expect("workspace display label"),
        WorkspaceProvenanceKey::for_repository(&canonical_repository),
        canonical_repository,
    );
    let workspace_id = command.workspace_id().clone();
    store
        .execute(&NormalizedCommand::BootstrapImport(command))
        .await
        .expect("dashboard workspace import");
    workspace_id
}

#[tokio::test]
async fn public_planning_review_submission_and_selective_invalidation_reach_dashboard_summary() {
    let fixture = planning_review_fixture().await;
    let invalidated_target = fixture
        .targets
        .iter()
        .find(|(revision, _)| revision.starts_with("P02/V"))
        .cloned()
        .expect("project revision target");
    let report = changes_report(&[invalidated_target]);
    let result = submit_planning_decision(&fixture, SubmissionOutcome::Returned, report.clone())
        .await
        .expect("public planning-review submission");
    let receipt = result.review_report.expect("public review receipt");
    let snapshot = CoordinationCommandBoundary::new(fixture.service.store.clone())
        .snapshot()
        .await
        .expect("dashboard snapshot");
    let project = snapshot
        .workspaces
        .iter()
        .find(|workspace| workspace.workspace_id == fixture.workspace_id.to_string())
        .and_then(|workspace| {
            workspace
                .projects
                .iter()
                .find(|project| project.path == fixture.project.to_string())
        })
        .expect("dashboard project");
    assert_eq!(project.findings.len(), 1);
    assert_eq!(project.findings[0].finding_id, receipt.finding_ids[0]);
    assert_eq!(project.findings[0].summary, report.findings[0].summary);
    assert_eq!(project.findings[0].detail, report.findings[0].detail);

    let caller = caller_workspace(&fixture.repository.canonical_path()).await;
    let author = fixture
        .service
        .store
        .next_action(&fixture.workspace_id, &fixture.project)
        .await
        .expect("corrected planning author");
    let author_assignment = fixture
        .service
        .checkout_action(author, &caller)
        .await
        .expect("corrected planning author checkout");
    let revisions = prepare_revised_document_snapshot(
        &fixture.service,
        &caller,
        &fixture.workspace_id,
        &fixture.project,
        "P02",
        "Corrected project objective.",
    )
    .await;
    fixture
        .service
        .publish(
            CoordinatorPublishRequest {
                command: CoordinatorPublishOperation::PlanningSnapshot {
                    path: fixture.project.to_string(),
                    revisions,
                },
            },
            &caller,
        )
        .await
        .expect("publish corrected candidate");
    submit_outcome(
        &fixture.service,
        &author_assignment,
        SubmissionOutcome::Completed,
    )
    .await
    .expect("complete corrected authoring");
    submit_outcome(
        &fixture.service,
        &author_assignment,
        SubmissionOutcome::Accepted,
    )
    .await
    .expect("accept corrected authoring");
    let review = fixture
        .service
        .store
        .next_action(&fixture.workspace_id, &fixture.project)
        .await
        .expect("corrected candidate review");
    let review_assignment = fixture
        .service
        .checkout_action(review, &caller)
        .await
        .expect("corrected candidate review checkout");
    submit_outcome(
        &fixture.service,
        &review_assignment,
        SubmissionOutcome::Completed,
    )
    .await
    .expect("complete corrected candidate review");
    submit_outcome(
        &fixture.service,
        &review_assignment,
        SubmissionOutcome::Accepted,
    )
    .await
    .expect("clean corrected candidate acceptance");

    let status = public_status(&fixture, &fixture.project.to_string()).await;
    assert_eq!(
        status["scope"]["review_records"]["findings"]["items"][0]["state"],
        "invalidated"
    );
    let snapshot = CoordinationCommandBoundary::new(fixture.service.store.clone())
        .snapshot()
        .await
        .expect("dashboard snapshot after selective invalidation");
    let project = snapshot
        .workspaces
        .iter()
        .find(|workspace| workspace.workspace_id == fixture.workspace_id.to_string())
        .and_then(|workspace| {
            workspace
                .projects
                .iter()
                .find(|project| project.path == fixture.project.to_string())
        })
        .expect("dashboard project after selective invalidation");
    assert!(project.findings.is_empty());
}

async fn register_dashboard_project(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    project_path: &str,
    worktree_root: &Path,
) {
    let cursor = store
        .core_workspace_cursor(workspace_id)
        .await
        .expect("workspace cursor");
    let canonical_repository = CanonicalRepositoryRoot::normalize(worktree_root.to_string_lossy())
        .expect("canonical dashboard repository");
    store
        .execute(&NormalizedCommand::BootstrapImport(
            NormalizedBootstrapImport::new(
                CommandId::generate(),
                workspace_id.clone(),
                cursor,
                crate::coordination::bootstrap_tests::strict_packet(
                    project_path,
                    vec![crate::coordination::bootstrap_tests::project_entry(
                        project_path,
                    )],
                    Vec::new(),
                ),
                canonical_repository,
            ),
        ))
        .await
        .expect("dashboard project import");
}

#[tokio::test]
async fn dashboard_open_scopes_widget_url_to_configured_non_first_workspace() {
    const WORKSPACE_KEY: &str = "target +/%?&=ß";

    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let worktree_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .canonicalize()
        .expect("canonical worktree");
    let alternate_root = worktree_root
        .join("src")
        .canonicalize()
        .expect("alternate root");
    register_dashboard_workspace(&store, "alpha", "P01", &alternate_root).await;
    let caller = caller_workspace(&worktree_root).await;
    register_dashboard_workspace(
        &store,
        WORKSPACE_KEY,
        "P02",
        Path::new(caller.repository_directory().as_str()),
    )
    .await;
    let server = DashboardServer::bind(
        store.clone(),
        SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
    )
    .await
    .expect("dashboard");
    let dashboard = server.info();
    let service = CoordinationService::from_store(
        store.clone(),
        CoordinationServiceConfig {
            dashboard: dashboard.clone(),
        },
    )
    .expect("coordination service");
    let expected_url = format!(
        "{}?workspace={}&project=P02&path=P02",
        dashboard.dashboard_url,
        encode_query_value(caller.workspace_key())
    );

    let structured = service
        .dashboard_open(
            Parameters(OpenDashboardRequest { path: None }),
            caller_metadata(&worktree_root),
        )
        .await
        .expect("structured dashboard output");
    assert!(structured.content.is_empty());
    assert_eq!(
        structured.structured_content,
        Some(json!({
            "dashboard": {
                "dashboard_url": expected_url,
                "binding": dashboard.binding,
                "local_only": dashboard.local_only,
            },
            "project_path": "P02",
        }))
    );

    let snapshot = CoordinationCommandBoundary::new(store)
        .snapshot()
        .await
        .expect("dashboard snapshot");
    assert!(
        snapshot
            .workspaces
            .iter()
            .all(|workspace| { workspace.workspace_key.starts_with("repo-sha256:") })
    );
    let restored_workspace = snapshot
        .workspaces
        .iter()
        .find(|workspace| workspace.workspace_key == caller.workspace_key())
        .expect("scoped workspace");
    assert_eq!(restored_workspace.projects[0].path, "P02");
    assert_eq!(
        expected_url.rsplit_once("path=").map(|(_, path)| path),
        Some("P02")
    );
}

pub(crate) async fn verify_dashboard_open_is_structured_without_selector() {
    let dashboard = DashboardInfo {
        dashboard_url: "http://127.0.0.1:1/dashboard".into(),
        binding: "127.0.0.1:1".into(),
        local_only: true,
    };
    let service = CoordinationService::open_memory_isolated(CoordinationServiceConfig {
        dashboard: dashboard.clone(),
    })
    .await
    .expect("coordination service");
    let request = serde_json::from_value::<OpenDashboardRequest>(json!({"path": null}))
        .expect("selector-free dashboard request");
    assert!(
        serde_json::from_value::<OpenDashboardRequest>(json!({"path": null, "format": "json"}))
            .is_err(),
        "legacy dashboard format selector must be rejected"
    );

    let opened = service
        .dashboard_open(
            Parameters(request),
            caller_metadata(Path::new(env!("CARGO_MANIFEST_DIR"))),
        )
        .await
        .expect("dashboard output");
    assert!(opened.content.is_empty());
    assert_eq!(
        opened.structured_content,
        Some(json!({
            "dashboard": dashboard,
            "project_path": null,
        }))
    );
}

#[tokio::test]
async fn dashboard_open_requires_unambiguous_exact_focus() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let worktree_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .canonicalize()
        .expect("canonical worktree");
    let caller = caller_workspace(&worktree_root).await;
    let workspace_id = register_dashboard_workspace(
        &store,
        "multi-project",
        "P02",
        Path::new(caller.repository_directory().as_str()),
    )
    .await;
    register_dashboard_project(
        &store,
        &workspace_id,
        "P03",
        Path::new(caller.repository_directory().as_str()),
    )
    .await;
    let dashboard = DashboardInfo {
        dashboard_url: "http://127.0.0.1:1/dashboard".into(),
        binding: "127.0.0.1:1".into(),
        local_only: true,
    };
    let service = CoordinationService::from_store(
        store,
        CoordinationServiceConfig {
            dashboard: dashboard.clone(),
        },
    )
    .expect("coordination service");

    let error = service
        .dashboard_open(
            Parameters(OpenDashboardRequest { path: None }),
            caller_metadata(&worktree_root),
        )
        .await
        .expect_err("multiple projects require focus");
    assert_eq!(
        error.into_failure().message,
        "dashboard path is required when the caller workspace has multiple projects"
    );

    let opened = service
        .dashboard_open(
            Parameters(OpenDashboardRequest {
                path: Some("P02/I01".into()),
            }),
            caller_metadata(&worktree_root),
        )
        .await
        .expect("focused dashboard");
    let expected_url = format!(
        "{}?workspace={}&project=P02&path=P02%2FI01",
        dashboard.dashboard_url,
        encode_query_value(caller.workspace_key())
    );
    assert_eq!(
        opened.structured_content,
        Some(json!({
            "dashboard": {
                "dashboard_url": expected_url,
                "binding": dashboard.binding,
                "local_only": true,
            },
            "project_path": "P02",
        }))
    );

    let error = service
        .dashboard_open(
            Parameters(OpenDashboardRequest {
                path: Some("P99".into()),
            }),
            caller_metadata(&worktree_root),
        )
        .await
        .expect_err("unknown focus");
    assert_eq!(
        error.into_failure().message,
        "canonical project path is not registered"
    );
}

#[tokio::test]
async fn dashboard_open_preserves_bare_loopback_url_for_empty_plane() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let server = DashboardServer::bind(
        store.clone(),
        SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
    )
    .await
    .expect("dashboard");
    let dashboard = server.info();
    let service = CoordinationService::from_store(
        store,
        CoordinationServiceConfig {
            dashboard: dashboard.clone(),
        },
    )
    .expect("coordination service");

    let opened = service
        .dashboard_open(
            Parameters(OpenDashboardRequest { path: None }),
            caller_metadata(Path::new(env!("CARGO_MANIFEST_DIR"))),
        )
        .await
        .expect("dashboard output");
    assert_eq!(
        opened.structured_content,
        Some(json!({
            "dashboard": dashboard,
            "project_path": null,
        }))
    );
}

#[tokio::test]
async fn service_rejects_non_loopback_dashboard_url() {
    let error = CoordinationService::open_memory_isolated(CoordinationServiceConfig {
        dashboard: DashboardInfo {
            dashboard_url: "http://example.com/dashboard".into(),
            binding: "127.0.0.1:4317".into(),
            local_only: true,
        },
    })
    .await
    .expect_err("non-loopback dashboard URL must be rejected");
    assert_eq!(
        error.to_string(),
        "dashboard information must be a canonical loopback binding"
    );
}

async fn publication_service() -> (CoordinationService, CallerWorkspace) {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let worktree_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .canonicalize()
        .expect("canonical worktree");
    let caller = caller_workspace(&worktree_root).await;
    let workspace_id = store
        .import_test_packet(
            crate::coordination::bootstrap_tests::strict_packet(
                "P02",
                vec![crate::coordination::bootstrap_tests::project_entry("P02")],
                vec![("P01", "archived")],
            ),
            caller.repository_directory().clone(),
        )
        .await
        .expect("publication project import");
    let project = HierarchyPath::parse("P02").expect("project");
    store
        .start_project_lifecycle(&workspace_id, &project)
        .await
        .expect("lifecycle");
    CoordinationCommandBoundary::new(store.clone())
        .edit(
            caller.workspace_key(),
            CoordinatorEditRequest {
                path: "P02".into(),
                expected_generation: 0,
                document_operations: vec![DocumentEditInput::Insert {
                    parent_section_id: None,
                    ordinal: 1,
                    heading: "Purpose".into(),
                    body: "Publication parity".into(),
                    section_kind: SectionKindInput::Purpose,
                }],
                dependency_operations: Vec::new(),
                sequence_operations: Vec::new(),
                expected_workspace_cursor: None,
            },
        )
        .await
        .expect("document edit");
    let service = CoordinationService::from_store(
        store,
        CoordinationServiceConfig {
            dashboard: DashboardInfo {
                dashboard_url: "http://127.0.0.1:1/dashboard".into(),
                binding: "127.0.0.1:1".into(),
                local_only: true,
            },
        },
    )
    .expect("coordination service");
    (service, caller)
}

async fn dashboard_publication(
    service: &CoordinationService,
    workspace_key: &str,
    expected_generation: u64,
) -> String {
    let server = DashboardServer::bind(
        service.store.clone(),
        SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
    )
    .await
    .expect("dashboard");
    let address: SocketAddr = server.info().binding.parse().expect("dashboard address");
    let body = serde_json::json!({
        "path": "P02",
        "expected_generation": expected_generation
    })
    .to_string();
    let raw = format!(
        "POST /api/coordinator/publish-revision?workspace={}&project=P02 HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        workspace_key,
        body.len()
    );
    let mut stream = TcpStream::connect(address).await.expect("connect");
    stream.write_all(raw.as_bytes()).await.expect("request");
    let mut response = Vec::new();
    stream.read_to_end(&mut response).await.expect("response");
    String::from_utf8(response).expect("UTF-8 response")
}

#[tokio::test]
async fn mcp_and_http_document_publication_have_exact_success_parity() {
    let (mcp_service, mcp_caller) = publication_service().await;
    let mcp_result = mcp_service
        .publish(
            CoordinatorPublishRequest {
                command: CoordinatorPublishOperation::DocumentRevision {
                    path: "P02".into(),
                    expected_generation: 1,
                },
            },
            &mcp_caller,
        )
        .await
        .expect("MCP publication");
    let (http_service, http_caller) = publication_service().await;
    let response = dashboard_publication(&http_service, http_caller.workspace_key(), 1).await;
    assert!(response.starts_with("HTTP/1.1 200 OK\r\n"));
    let body = response.split_once("\r\n\r\n").expect("HTTP response").1;
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(body).expect("HTTP result"),
        serde_json::to_value(mcp_result).expect("MCP result")
    );
}

#[tokio::test]
async fn mcp_and_http_document_publication_have_exact_stale_generation_parity() {
    let (mcp_service, mcp_caller) = publication_service().await;
    let mcp_failure = mcp_service
        .publish(
            CoordinatorPublishRequest {
                command: CoordinatorPublishOperation::DocumentRevision {
                    path: "P02".into(),
                    expected_generation: 0,
                },
            },
            &mcp_caller,
        )
        .await
        .expect_err("stale MCP publication")
        .into_failure();
    let (http_service, http_caller) = publication_service().await;
    let response = dashboard_publication(&http_service, http_caller.workspace_key(), 0).await;
    assert!(response.starts_with("HTTP/1.1 409 Conflict\r\n"));
    let body = response.split_once("\r\n\r\n").expect("HTTP response").1;
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(body).expect("HTTP failure"),
        serde_json::to_value(mcp_failure).expect("MCP failure")
    );
}
