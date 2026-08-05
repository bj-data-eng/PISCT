use std::{
    collections::BTreeSet,
    error::Error as _,
    fs,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    process::Command,
    sync::Arc,
};

use super::*;

mod hierarchy_lifecycle;
mod router_schema;
mod support;
mod workspace_admission;

use support::*;

use crate::coordination::dashboard::DashboardServer;
use crate::coordination::document::NormalizedRecordFinding;
use crate::coordination::domain::{
    Body, CanonicalRepositoryRoot, FindingSeverity, ModelError, SectionId,
    WorkspaceAllocationCursor,
};
use crate::coordination::git_store::GitStoreError;
use crate::coordination::lifecycle::StoredActionKind;
use crate::coordination::role::{
    AssignmentStateInput, CoordinatorCreateKind, DocumentEditInput, LifecycleStageInput,
    ReadFormat, RoleInput, SectionKindInput,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    sync::Barrier,
};

fn failing_required_policy() -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "schema": 1,
        "checks": [{
            "id": "required-cargo-test",
            "provider": {
                "kind": "cargo",
                "operation": "test",
                "target": {
                    "kind": "library"
                },
                "profile": "dev",
                "offline": true,
                "locked": true,
                "deny_warnings": false,
                "forbid_unsafe": false,
                "lint_levels": []
            },
            "roles": ["worker"],
            "stages": ["implementation"],
            "disposition": "required",
            "working_directory": {
                "kind": "repository_root"
            },
            "timeout_ms": 1000,
            "output_limit_bytes": 4096
        }]
    }))
    .expect("failing required policy")
}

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

    let store = CoordinationStore::open_memory().await.expect("store");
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
            Parameters(OpenDashboardRequest {
                path: None,
                format: Some(ReadFormat::Json),
            }),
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

    let summary = service
        .dashboard_open(
            Parameters(OpenDashboardRequest {
                path: None,
                format: Some(ReadFormat::Summary),
            }),
            caller_metadata(&worktree_root),
        )
        .await
        .expect("summary dashboard output");
    assert_eq!(
        summary.content[0].as_text().expect("summary text").text,
        format!("[Open coordination dashboard]({expected_url})\nlocal_only=true project=P02\n")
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

#[tokio::test]
async fn dashboard_open_requires_unambiguous_exact_focus() {
    let store = CoordinationStore::open_memory().await.expect("store");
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
            Parameters(OpenDashboardRequest {
                path: None,
                format: Some(ReadFormat::Json),
            }),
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
                format: Some(ReadFormat::Json),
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
                format: Some(ReadFormat::Json),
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
    let store = CoordinationStore::open_memory().await.expect("store");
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
            Parameters(OpenDashboardRequest {
                path: None,
                format: Some(ReadFormat::Json),
            }),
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
    let error = CoordinationService::open_memory(CoordinationServiceConfig {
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
    let store = CoordinationStore::open_memory().await.expect("store");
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

#[tokio::test]
async fn newer_planning_snapshot_rejects_submit_before_role_or_git_mutation() {
    let (_repository, service, workspace_id, project, assignment) = stale_submit_fixture().await;
    let role_before = service
        .store
        .role_projection_bytes()
        .await
        .expect("role events before stale submit");
    let git_events_before = table_count(&service.store, "coordination_git_events").await;
    let spans_before = table_count(&service.store, "coordination_git_spans").await;
    publish_duplicate_snapshot(&service.store, &workspace_id, &project).await;
    let result = submit_outcome(&service, &assignment, SubmissionOutcome::Completed).await;
    assert!(result.is_err(), "stale assignment was submitted");
    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("role events after stale submit"),
        role_before
    );
    assert_eq!(
        table_count(&service.store, "coordination_git_events").await,
        git_events_before
    );
    assert_eq!(
        table_count(&service.store, "coordination_git_spans").await,
        spans_before
    );
    assert_eq!(
        service
            .store
            .current_action_for_request(
                &workspace_id,
                &HierarchyPath::parse(&assignment.path).expect("assignment path"),
                assignment.generation,
                &ContextDigest::parse(assignment.context_digest.clone()).expect("context"),
            )
            .await
            .expect("assignment remains current")
            .0
            .state,
        StoredAssignmentState::CheckedOut
    );
}

#[tokio::test]
async fn promotion_restarts_only_changed_assignment_and_dependency_closure() {
    let policy = required_git_policy(
        &["later-holistic-check"],
        &["reviewer"],
        &["holistic_cycle_review"],
    );
    let (repository, service, workspace_id, project) =
        submit_project_fixture_with_entries(&policy, independent_task_entries()).await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    accept_planning_actions(&service, &workspace_id, &project, &caller).await;

    let first = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("first implementation");
    assert_eq!(first.target_path.to_string(), "P02/I01/S01/C01/T01");
    let first_assignment = service
        .checkout_action(first, &caller)
        .await
        .expect("first checkout");
    repository.commit_source_change();
    submit_outcome(&service, &first_assignment, SubmissionOutcome::Completed)
        .await
        .expect("first completion");
    let first_review = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("first task review");
    let first_review_assignment = service
        .checkout_action(first_review, &caller)
        .await
        .expect("first review checkout");
    submit_outcome(
        &service,
        &first_review_assignment,
        SubmissionOutcome::Completed,
    )
    .await
    .expect("first review completion");
    submit_outcome(
        &service,
        &first_review_assignment,
        SubmissionOutcome::Accepted,
    )
    .await
    .expect("first review acceptance");

    let second = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("second implementation");
    let second_before = second.action_id.clone();
    let accepted_snapshot = second
        .planning_snapshot_id
        .as_ref()
        .expect("accepted planning basis")
        .to_string();
    let second_assignment = service
        .checkout_action(second, &caller)
        .await
        .expect("second checkout");
    let accepted_render = service
        .store
        .render_project_candidate(&workspace_id, &project)
        .await
        .expect("accepted project render");
    assert!(
        service
            .store
            .active_git_reservation(&workspace_id, &repository.canonical_path())
            .await
            .expect("second reservation")
            .is_some()
    );
    let accepted_first_before =
        accepted_action_ids(&service.store, &workspace_id, "P02/I01/S01/C01/T01").await;
    let snapshot = revise_document_and_publish_snapshot(
        &service,
        &caller,
        &workspace_id,
        &project,
        "P02/I01/S01/C01/T02",
        "Revised second task objective.",
    )
    .await;
    assert_eq!(
        service
            .store
            .render_project_candidate(&workspace_id, &project)
            .await
            .expect("candidate does not replace accepted render"),
        accepted_render
    );

    assert_eq!(
        service
            .store
            .lifecycle_status(&workspace_id, &project)
            .await
            .expect("interrupted status")
            .scope
            .expect("scoped status")
            .lifecycle_stage,
        LifecycleStageInput::PlanningReview
    );
    assert_eq!(
        accepted_action_ids(&service.store, &workspace_id, "P02/I01/S01/C01/T01").await,
        accepted_first_before
    );
    assert!(!action_is_invalidated(&service.store, &second_before).await);
    assert!(
        service
            .store
            .active_git_reservation(&workspace_id, &repository.canonical_path())
            .await
            .expect("preserved second reservation")
            .is_some()
    );
    service
        .worker_prompt(
            Parameters(PromptRequest {
                path: second_assignment.path.clone(),
                format: Some(ReadFormat::Json),
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect_err("candidate review freezes the accepted-basis worker prompt");
    let second_during_review = active_action(
        &service.store,
        &workspace_id,
        "P02/I01/S01/C01/T02",
        "implement",
    )
    .await;
    assert_eq!(second_during_review.0, 1);
    assert_eq!(second_during_review.1, "checked_out");
    assert_eq!(
        second_during_review.2.as_deref(),
        Some(accepted_snapshot.as_str())
    );

    let planning_review = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("replacement planning review");
    assert_eq!(planning_review.stage, LifecycleStage::PlanningReview);
    assert_eq!(planning_review.generation, 2);
    let review_worktree = repository.add_worktree();
    service
        .store
        .register_git_worktree(&workspace_id, &project, &review_worktree)
        .await
        .expect("review worktree registration");
    let review_caller = caller_workspace(&review_worktree).await;
    let planning_assignment = service
        .checkout_action(planning_review, &review_caller)
        .await
        .expect("replacement planning checkout");
    submit_outcome(&service, &planning_assignment, SubmissionOutcome::Completed)
        .await
        .expect("replacement planning completion");
    submit_outcome(&service, &planning_assignment, SubmissionOutcome::Accepted)
        .await
        .expect("replacement planning acceptance");
    assert!(action_is_invalidated(&service.store, &second_before).await);
    assert_eq!(
        service
            .store
            .active_git_reservation(&workspace_id, &repository.canonical_path())
            .await
            .expect("released second reservation"),
        None
    );
    assert!(
        service
            .worker_prompt(
                Parameters(PromptRequest {
                    path: second_assignment.path,
                    format: Some(ReadFormat::Json),
                }),
                CallerMetadata::without_turn_metadata(),
            )
            .await
            .is_err()
    );
    let second_after = active_action(
        &service.store,
        &workspace_id,
        "P02/I01/S01/C01/T02",
        "implement",
    )
    .await;
    assert_eq!(second_after.0, 2);
    assert_eq!(second_after.1, "pending");
    assert_eq!(second_after.2.as_deref(), Some(snapshot.as_str()));
    assert_ne!(
        service
            .store
            .render_project_candidate(&workspace_id, &project)
            .await
            .expect("promoted project render"),
        accepted_render
    );
    let resumed = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("resumed implementation");
    assert_eq!(resumed.target_path.to_string(), "P02/I01/S01/C01/T02");
    assert_eq!(resumed.generation, 2);

    let before_rebuild = service
        .store
        .role_projection_bytes()
        .await
        .expect("role projection before rebuild");
    service
        .store
        .rebuild_projections()
        .await
        .expect("rebuild projections");
    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection after rebuild"),
        before_rebuild
    );
    repository.remove_worktree(&review_worktree);
}

#[tokio::test]
async fn new_candidate_child_waits_for_clean_replacement_promotion() {
    let policy = required_git_policy(
        &["later-holistic-check"],
        &["reviewer"],
        &["holistic_cycle_review"],
    );
    let (repository, service, workspace_id, project) =
        submit_project_fixture_with_entries(&policy, bootstrap_entries()).await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    let (author, creation) =
        authoring_context_for(&service, &repository, &workspace_id, &project).await;

    let snapshot = create_task_and_publish_snapshot(
        &service,
        &caller,
        &workspace_id,
        &project,
        "P02/I01/S01/C01/T02",
        "Added Task",
        creation,
    )
    .await;

    assert!(
        !active_action_exists(
            &service.store,
            &workspace_id,
            "P02/I01/S01/C01/T02",
            "implement",
        )
        .await
    );
    submit_outcome(&service, &author, SubmissionOutcome::Completed)
        .await
        .expect("author completion");
    submit_outcome(&service, &author, SubmissionOutcome::Accepted)
        .await
        .expect("author acceptance");

    let review = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("new snapshot review");
    assert_eq!(review.stage, LifecycleStage::PlanningReview);
    let assignment = service
        .checkout_action(review, &caller)
        .await
        .expect("new snapshot review checkout");
    submit_outcome(&service, &assignment, SubmissionOutcome::Completed)
        .await
        .expect("new snapshot review completion");
    submit_outcome(&service, &assignment, SubmissionOutcome::Accepted)
        .await
        .expect("new snapshot review acceptance");
    let added = active_action(
        &service.store,
        &workspace_id,
        "P02/I01/S01/C01/T02",
        "implement",
    )
    .await;
    assert_eq!(added.0, 1);
    assert_eq!(added.1, "pending");
    assert_eq!(added.2.as_deref(), Some(snapshot.as_str()));
    let resumed = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("first existing task remains next");
    assert_eq!(resumed.target_path.to_string(), "P02/I01/S01/C01/T01");
    let role_before_rebuild = service
        .store
        .role_projection_bytes()
        .await
        .expect("role projection before post-candidate replay");
    service
        .store
        .rebuild_projections()
        .await
        .expect("post-candidate authoring replay");
    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection after post-candidate replay"),
        role_before_rebuild
    );
    assert!(
        !active_action_exists(
            &service.store,
            &workspace_id,
            "P02/I01/S01/C01/T03",
            "implement",
        )
        .await
    );
}

#[tokio::test]
async fn revised_snapshot_rolls_back_core_role_and_reservation_together() {
    let policy = required_git_policy(
        &["later-holistic-check"],
        &["reviewer"],
        &["holistic_cycle_review"],
    );
    let (repository, service, workspace_id, project) =
        submit_project_fixture_with_entries(&policy, bootstrap_entries()).await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    accept_planning_actions(&service, &workspace_id, &project, &caller).await;
    let worker = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("implementation");
    let action_id = worker.action_id.clone();
    let assignment = service
        .checkout_action(worker, &caller)
        .await
        .expect("implementation checkout");
    let revisions = prepare_revised_document_snapshot(
        &service,
        &caller,
        &workspace_id,
        &project,
        "P02/I01/S01/C01/T01",
        "A replacement objective that must roll back.",
    )
    .await;
    let prior_snapshot = service
        .store
        .latest_snapshot(&workspace_id, &project)
        .await
        .expect("prior snapshot")
        .snapshot_id()
        .to_string();
    let prior_role = service
        .store
        .role_projection_bytes()
        .await
        .expect("prior role projection");
    let prior_cursor = service
        .store
        .core_workspace_cursor(&workspace_id)
        .await
        .expect("prior core cursor");
    let prior_reservation = service
        .store
        .active_git_reservation(&workspace_id, &repository.canonical_path())
        .await
        .expect("prior reservation");
    let connection = service.store.database.connect().expect("connection");
    connection
        .sql_execute_batch(
            "CREATE TRIGGER fail_planning_proposal
             BEFORE INSERT ON coordination_role_events
             WHEN NEW.command_kind = 'planning_snapshot_proposed'
             BEGIN
                 SELECT RAISE(ABORT, 'forced planning proposal failure');
             END;",
        )
        .await
        .expect("failure trigger");

    let result = service
        .publish(
            CoordinatorPublishRequest {
                command: CoordinatorPublishOperation::PlanningSnapshot {
                    path: project.to_string(),
                    revisions: revisions.clone(),
                },
            },
            &caller,
        )
        .await;
    assert!(
        result.is_err(),
        "forced planning proposal unexpectedly succeeded"
    );
    connection
        .sql_execute_batch("DROP TRIGGER fail_planning_proposal;")
        .await
        .expect("drop failure trigger");
    assert_eq!(
        service
            .store
            .latest_snapshot(&workspace_id, &project)
            .await
            .expect("snapshot after rollback")
            .snapshot_id()
            .to_string(),
        prior_snapshot
    );
    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection after rollback"),
        prior_role
    );
    assert_eq!(
        service
            .store
            .core_workspace_cursor(&workspace_id)
            .await
            .expect("core cursor after rollback"),
        prior_cursor
    );
    assert_eq!(
        service
            .store
            .active_git_reservation(&workspace_id, &repository.canonical_path())
            .await
            .expect("reservation after rollback"),
        prior_reservation
    );
    assert!(!action_is_invalidated(&service.store, &action_id).await);
    assert!(
        service
            .worker_prompt(
                Parameters(PromptRequest {
                    path: assignment.path,
                    format: Some(ReadFormat::Json),
                }),
                CallerMetadata::without_turn_metadata(),
            )
            .await
            .is_ok()
    );

    service
        .publish(
            CoordinatorPublishRequest {
                command: CoordinatorPublishOperation::PlanningSnapshot {
                    path: project.to_string(),
                    revisions,
                },
            },
            &caller,
        )
        .await
        .expect("retry after rollback");
}

#[tokio::test]
async fn returned_candidate_preserves_accepted_execution_and_rejects_nested_publication() {
    let policy = required_git_policy(
        &["later-holistic-check"],
        &["reviewer"],
        &["holistic_cycle_review"],
    );
    let (repository, service, workspace_id, project) =
        submit_project_fixture_with_entries(&policy, three_independent_task_entries()).await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    accept_planning_actions(&service, &workspace_id, &project, &caller).await;
    let first_worker = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("accepted-basis implementation");
    let first_assignment = service
        .checkout_action(first_worker, &caller)
        .await
        .expect("first implementation checkout");
    repository.commit_source_change();
    submit_outcome(&service, &first_assignment, SubmissionOutcome::Completed)
        .await
        .expect("first implementation completion");
    let first_review = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("first task review");
    let first_review_assignment = service
        .checkout_action(first_review, &caller)
        .await
        .expect("first task review checkout");
    submit_outcome(
        &service,
        &first_review_assignment,
        SubmissionOutcome::Completed,
    )
    .await
    .expect("first task review completion");
    submit_outcome(
        &service,
        &first_review_assignment,
        SubmissionOutcome::Accepted,
    )
    .await
    .expect("first task review acceptance");

    let worker = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("second accepted-basis implementation");
    let worker_action_id = worker.action_id.clone();
    let worker_assignment = service
        .checkout_action(worker, &caller)
        .await
        .expect("second implementation checkout");
    let worker_reservation = service
        .store
        .active_git_reservation(&workspace_id, &repository.canonical_path())
        .await
        .expect("worker reservation")
        .expect("active worker reservation");
    let accepted_before = planning_basis(&service.store, &workspace_id, &project).await;
    let finding_id = record_planning_finding(
        &service.store,
        &workspace_id,
        &project,
        "P02/I01/S01/C01/T02",
    )
    .await;
    let protected_evidence_before = protected_evidence_bytes(&service.store, &workspace_id).await;
    let revisions = prepare_revised_document_snapshot(
        &service,
        &caller,
        &workspace_id,
        &project,
        "P02/I01/S01/C01/T02",
        "Candidate objective that will be returned.",
    )
    .await;
    service
        .publish(
            CoordinatorPublishRequest {
                command: CoordinatorPublishOperation::PlanningSnapshot {
                    path: project.to_string(),
                    revisions,
                },
            },
            &caller,
        )
        .await
        .expect("candidate proposal");
    let proposed = planning_basis(&service.store, &workspace_id, &project).await;
    assert_eq!(proposed.0, accepted_before.0);
    assert!(proposed.1.is_some());
    assert_eq!(proposed.2.as_deref(), Some("implementation"));
    assert!(!action_is_invalidated(&service.store, &worker_action_id).await);
    assert_eq!(
        service
            .store
            .active_git_reservation(&workspace_id, &repository.canonical_path())
            .await
            .expect("preserved worker reservation"),
        Some(worker_reservation.clone())
    );
    let review_before_rebuild = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("candidate review before rebuild");
    assert_eq!(review_before_rebuild.stage, LifecycleStage::PlanningReview);
    let role_before_rebuild = service
        .store
        .role_projection_bytes()
        .await
        .expect("active candidate projection before rebuild");
    service
        .store
        .rebuild_projections()
        .await
        .expect("active candidate replay");
    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("active candidate projection after rebuild"),
        role_before_rebuild
    );
    assert_eq!(
        planning_basis(&service.store, &workspace_id, &project).await,
        proposed
    );
    assert_eq!(
        service
            .store
            .active_git_reservation(&workspace_id, &repository.canonical_path())
            .await
            .expect("worker reservation after active candidate replay"),
        Some(worker_reservation.clone())
    );
    assert_eq!(
        service
            .store
            .next_action(&workspace_id, &project)
            .await
            .expect("candidate review after rebuild"),
        review_before_rebuild
    );
    let frozen_role = service
        .store
        .role_projection_bytes()
        .await
        .expect("role projection before frozen worker submissions");
    let verification_count = table_count(&service.store, "coordination_verification_runs").await;
    for outcome in [SubmissionOutcome::Returned, SubmissionOutcome::Completed] {
        let failure = submit_outcome(&service, &worker_assignment, outcome)
            .await
            .expect_err("accepted-basis submission must freeze during candidate review")
            .into_failure();
        assert!(
            failure.message.contains("planning candidate under review"),
            "unexpected frozen-submission failure: {}",
            failure.message
        );
    }
    let verification_failure = service
        .coordinator_verify(
            Parameters(VerifyRequest {
                path: worker_assignment.path.clone(),
                generation: worker_assignment.generation,
                context_digest: worker_assignment.context_digest.clone(),
                check_ids: None,
                format: Some(ReadFormat::Json),
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect_err("persisted worker verification must freeze during candidate review")
        .into_failure();
    assert!(
        verification_failure
            .message
            .contains("planning candidate under review"),
        "unexpected frozen-verification failure: {}",
        verification_failure.message
    );
    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection after frozen worker submissions"),
        frozen_role
    );
    assert_eq!(
        table_count(&service.store, "coordination_verification_runs").await,
        verification_count
    );
    assert_eq!(
        service
            .store
            .active_git_reservation(&workspace_id, &repository.canonical_path())
            .await
            .expect("worker reservation after frozen submissions"),
        Some(worker_reservation.clone())
    );
    assert_eq!(
        protected_evidence_bytes(&service.store, &workspace_id).await,
        protected_evidence_before
    );
    let accepted_before_guards =
        accepted_action_ids(&service.store, &workspace_id, "P02/I01/S01/C01/T01").await;
    let third_dependencies_before =
        action_dependencies(&service.store, &workspace_id, "P02/I01/S01/C01/T03").await;
    let role_before_guards = service
        .store
        .role_projection_bytes()
        .await
        .expect("role projection before candidate mutation guards");
    let dependency_error = service
        .store
        .edit_action_dependencies(
            &workspace_id,
            &HierarchyPath::parse("P02/I01/S01/C01/T03").expect("third task path"),
            1,
            vec![HierarchyPath::parse("P02/I01/S01/C01/T01").expect("dependency task path")],
            Vec::new(),
        )
        .await
        .expect_err("candidate review must freeze dependency edits");
    assert!(matches!(
        dependency_error,
        LifecycleError::PlanningCandidateActive(_)
    ));
    let reopen_error = service
        .admin_correct(
            Parameters(AdminCorrectionRequest {
                correction: AdminCorrectionOperation::ReopenAccepted {
                    path: first_review_assignment.path.clone(),
                    generation: first_review_assignment.generation,
                    context_digest: first_review_assignment.context_digest.clone(),
                    reason: "candidate review must freeze accepted correction".into(),
                },
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .err()
        .expect("candidate review must freeze accepted reopening")
        .into_failure();
    assert!(
        reopen_error.message.contains("planning candidate"),
        "unexpected candidate correction failure: {}",
        reopen_error.message
    );
    let finding_error = service
        .admin_correct(
            Parameters(AdminCorrectionRequest {
                correction: AdminCorrectionOperation::ResolveFinding {
                    path: worker_assignment.path.clone(),
                    generation: worker_assignment.generation,
                    context_digest: worker_assignment.context_digest.clone(),
                    finding_id: finding_id.clone(),
                    reason: "candidate review must freeze accepted finding resolution".into(),
                },
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .err()
        .expect("candidate review must freeze accepted finding resolution")
        .into_failure();
    assert!(
        finding_error.message.contains("planning candidate"),
        "unexpected candidate finding failure: {}",
        finding_error.message
    );
    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection after candidate mutation guards"),
        role_before_guards
    );
    assert_eq!(
        accepted_action_ids(&service.store, &workspace_id, "P02/I01/S01/C01/T01",).await,
        accepted_before_guards
    );
    assert_eq!(
        action_dependencies(&service.store, &workspace_id, "P02/I01/S01/C01/T03",).await,
        third_dependencies_before
    );

    let nested_revisions = prepare_revised_document_snapshot(
        &service,
        &caller,
        &workspace_id,
        &project,
        "P02/I01/S01/C01/T02",
        "A second candidate must not replace the active candidate.",
    )
    .await;
    let core_before_nested = service
        .store
        .core_workspace_cursor(&workspace_id)
        .await
        .expect("core cursor before nested proposal");
    let role_before_nested = service
        .store
        .role_projection_bytes()
        .await
        .expect("role projection before nested proposal");
    let nested = service
        .publish(
            CoordinatorPublishRequest {
                command: CoordinatorPublishOperation::PlanningSnapshot {
                    path: project.to_string(),
                    revisions: nested_revisions,
                },
            },
            &caller,
        )
        .await
        .expect_err("nested planning candidate must be rejected");
    let nested = nested.into_failure();
    assert!(
        nested.message.contains("already has a planning candidate"),
        "unexpected nested-candidate failure: {}",
        nested.message
    );
    assert_eq!(
        service
            .store
            .core_workspace_cursor(&workspace_id)
            .await
            .expect("core cursor after nested proposal"),
        core_before_nested
    );
    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection after nested proposal"),
        role_before_nested
    );

    let review = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("candidate review");
    let review_worktree = repository.add_worktree();
    service
        .store
        .register_git_worktree(&workspace_id, &project, &review_worktree)
        .await
        .expect("candidate review worktree");
    let review_caller = caller_workspace(&review_worktree).await;
    let review_assignment = service
        .checkout_action(review, &review_caller)
        .await
        .expect("candidate review checkout");
    let review_reservation = service
        .store
        .active_git_reservation(&workspace_id, &review_worktree)
        .await
        .expect("review reservation")
        .expect("active review reservation");
    let role_before_return_failure = service
        .store
        .role_projection_bytes()
        .await
        .expect("role projection before return failure");
    let basis_before_return_failure = planning_basis(&service.store, &workspace_id, &project).await;
    let connection = service.store.database.connect().expect("connection");
    connection
        .sql_execute_batch(
            "CREATE TRIGGER fail_planning_return
             BEFORE INSERT ON coordination_role_events
             WHEN NEW.command_kind = 'planning_snapshot_returned'
             BEGIN
                 SELECT RAISE(ABORT, 'forced planning return failure');
             END;",
        )
        .await
        .expect("return failure trigger");
    submit_outcome(&service, &review_assignment, SubmissionOutcome::Returned)
        .await
        .expect_err("forced planning return must fail");
    connection
        .sql_execute_batch("DROP TRIGGER fail_planning_return;")
        .await
        .expect("drop return failure trigger");
    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection after return failure"),
        role_before_return_failure
    );
    assert_eq!(
        planning_basis(&service.store, &workspace_id, &project).await,
        basis_before_return_failure
    );
    assert_eq!(
        service
            .store
            .active_git_reservation(&workspace_id, &review_worktree)
            .await
            .expect("review reservation after return failure"),
        Some(review_reservation)
    );
    let review_path = HierarchyPath::parse(&review_assignment.path).expect("review path");
    let review_context =
        ContextDigest::parse(review_assignment.context_digest.clone()).expect("review context");
    assert_eq!(
        service
            .store
            .current_action_for_request(
                &workspace_id,
                &review_path,
                review_assignment.generation,
                &review_context,
            )
            .await
            .expect("review remains current after return failure")
            .0
            .state,
        StoredAssignmentState::CheckedOut
    );
    submit_outcome(&service, &review_assignment, SubmissionOutcome::Returned)
        .await
        .expect("candidate review return");
    assert_eq!(
        service
            .store
            .active_git_reservation(&workspace_id, &review_worktree)
            .await
            .expect("review reservation after return"),
        None
    );

    assert_eq!(
        service
            .store
            .lifecycle_status(&workspace_id, &project)
            .await
            .expect("resumed lifecycle")
            .scope
            .expect("scoped status")
            .lifecycle_stage,
        LifecycleStageInput::Implementation
    );
    let returned = planning_basis(&service.store, &workspace_id, &project).await;
    assert_eq!(returned.0, accepted_before.0);
    assert_eq!(returned.1, None);
    assert_eq!(returned.2, None);
    assert!(!action_is_invalidated(&service.store, &worker_action_id).await);
    assert_eq!(
        active_action(
            &service.store,
            &workspace_id,
            "P02/I01/S01/C01/T02",
            "implement",
        )
        .await
        .1,
        "checked_out"
    );
    assert_eq!(
        service
            .store
            .active_git_reservation(&workspace_id, &repository.canonical_path())
            .await
            .expect("worker reservation after return"),
        Some(worker_reservation)
    );
    assert_eq!(
        protected_evidence_bytes(&service.store, &workspace_id).await,
        protected_evidence_before
    );
    assert!(finding_is_current(&service.store, &finding_id).await);
    assert_eq!(
        accepted_action_ids(&service.store, &workspace_id, "P02/I01/S01/C01/T01",).await,
        accepted_before_guards
    );
    assert_eq!(
        action_dependencies(&service.store, &workspace_id, "P02/I01/S01/C01/T03",).await,
        third_dependencies_before
    );
    service
        .worker_prompt(
            Parameters(PromptRequest {
                path: worker_assignment.path,
                format: Some(ReadFormat::Json),
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("accepted-basis worker remains valid");
    submit_outcome(&service, &review_assignment, SubmissionOutcome::Returned)
        .await
        .expect_err("returned candidate result must be stale");

    let before_rebuild = service
        .store
        .role_projection_bytes()
        .await
        .expect("role projection before returned replay");
    service
        .store
        .rebuild_projections()
        .await
        .expect("returned candidate replay");
    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection after returned replay"),
        before_rebuild
    );
    let assignments_before_corrupt_rebuild = service
        .store
        .assignment_projection_bytes()
        .await
        .expect("assignments before corrupt return replay");
    let basis_before_corrupt_rebuild =
        planning_basis(&service.store, &workspace_id, &project).await;
    tamper_role_event_payload(&service.store, "planning_snapshot_returned", |payload| {
        payload["discarded_action_ids"]
            .as_array_mut()
            .expect("discarded action array")
            .push(serde_json::json!(worker_action_id));
    })
    .await;
    let replay_error = service
        .store
        .rebuild_projections()
        .await
        .expect_err("tampered return closure must fail replay");
    assert!(
        replay_error
            .to_string()
            .contains("returned planning candidate discard set is invalid"),
        "unexpected corrupt-return replay error: {replay_error}"
    );
    assert_eq!(
        service
            .store
            .assignment_projection_bytes()
            .await
            .expect("assignments after corrupt return replay"),
        assignments_before_corrupt_rebuild
    );
    assert_eq!(
        planning_basis(&service.store, &workspace_id, &project).await,
        basis_before_corrupt_rebuild
    );
    assert!(!action_is_invalidated(&service.store, &worker_action_id).await);
    repository.remove_worktree(&review_worktree);
}

#[tokio::test]
async fn candidate_acceptance_rolls_back_invalidation_and_reservation_together() {
    let policy = required_git_policy(
        &["later-holistic-check"],
        &["reviewer"],
        &["holistic_cycle_review"],
    );
    let (repository, service, workspace_id, project) =
        submit_project_fixture_with_entries(&policy, bootstrap_entries()).await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    accept_planning_actions(&service, &workspace_id, &project, &caller).await;
    let worker = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("implementation");
    let worker_action_id = worker.action_id.clone();
    let worker_assignment = service
        .checkout_action(worker, &caller)
        .await
        .expect("implementation checkout");
    let worker_reservation = service
        .store
        .active_git_reservation(&workspace_id, &repository.canonical_path())
        .await
        .expect("worker reservation")
        .expect("active worker reservation");
    let finding_id = record_planning_finding(
        &service.store,
        &workspace_id,
        &project,
        "P02/I01/S01/C01/T01",
    )
    .await;
    revise_document_and_publish_snapshot(
        &service,
        &caller,
        &workspace_id,
        &project,
        "P02/I01/S01/C01/T01",
        "Candidate objective for atomic promotion.",
    )
    .await;
    let review = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("candidate review");
    let review_worktree = repository.add_worktree();
    service
        .store
        .register_git_worktree(&workspace_id, &project, &review_worktree)
        .await
        .expect("review worktree");
    let review_caller = caller_workspace(&review_worktree).await;
    let review_assignment = service
        .checkout_action(review, &review_caller)
        .await
        .expect("candidate review checkout");
    submit_outcome(&service, &review_assignment, SubmissionOutcome::Completed)
        .await
        .expect("candidate review completion");

    let role_before = service
        .store
        .role_projection_bytes()
        .await
        .expect("role projection before promotion failure");
    let basis_before = planning_basis(&service.store, &workspace_id, &project).await;
    let connection = service.store.database.connect().expect("connection");
    connection
        .sql_execute_batch(
            "CREATE TRIGGER fail_planning_promotion
             BEFORE INSERT ON coordination_role_events
             WHEN NEW.command_kind = 'planning_snapshot_accepted'
             BEGIN
                 SELECT RAISE(ABORT, 'forced planning promotion failure');
             END;",
        )
        .await
        .expect("promotion failure trigger");
    submit_outcome(&service, &review_assignment, SubmissionOutcome::Accepted)
        .await
        .expect_err("forced planning promotion must fail");
    connection
        .sql_execute_batch("DROP TRIGGER fail_planning_promotion;")
        .await
        .expect("drop promotion failure trigger");

    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection after promotion failure"),
        role_before
    );
    assert_eq!(
        planning_basis(&service.store, &workspace_id, &project).await,
        basis_before
    );
    assert!(!action_is_invalidated(&service.store, &worker_action_id).await);
    assert!(finding_is_current(&service.store, &finding_id).await);
    assert_eq!(
        service
            .store
            .active_git_reservation(&workspace_id, &repository.canonical_path())
            .await
            .expect("worker reservation after failed promotion"),
        Some(worker_reservation)
    );
    assert_eq!(
        service
            .store
            .current_action_for_request(
                &workspace_id,
                &project,
                review_assignment.generation,
                &ContextDigest::parse(review_assignment.context_digest.clone())
                    .expect("review context"),
            )
            .await
            .expect("review remains completed")
            .0
            .state,
        StoredAssignmentState::Completed
    );
    service
        .worker_prompt(
            Parameters(PromptRequest {
                path: worker_assignment.path,
                format: Some(ReadFormat::Json),
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect_err("candidate freeze remains active after failed promotion");

    submit_outcome(&service, &review_assignment, SubmissionOutcome::Accepted)
        .await
        .expect("promotion retry");
    assert!(action_is_invalidated(&service.store, &worker_action_id).await);
    assert!(!finding_is_current(&service.store, &finding_id).await);
    let assignments_before_corrupt_rebuild = service
        .store
        .assignment_projection_bytes()
        .await
        .expect("assignments before corrupt promotion replay");
    let basis_before_corrupt_rebuild =
        planning_basis(&service.store, &workspace_id, &project).await;
    tamper_role_event_payload(&service.store, "planning_snapshot_accepted", |payload| {
        payload["invalidated_action_ids"] = serde_json::Value::Array(Vec::new());
    })
    .await;
    let replay_error = service
        .store
        .rebuild_projections()
        .await
        .expect_err("tampered promotion closure must fail replay");
    assert!(
        replay_error
            .to_string()
            .contains("planning promotion does not match its derived reconciliation"),
        "unexpected corrupt-promotion replay error: {replay_error}"
    );
    assert_eq!(
        service
            .store
            .assignment_projection_bytes()
            .await
            .expect("assignments after corrupt promotion replay"),
        assignments_before_corrupt_rebuild
    );
    assert_eq!(
        planning_basis(&service.store, &workspace_id, &project).await,
        basis_before_corrupt_rebuild
    );
    assert!(action_is_invalidated(&service.store, &worker_action_id).await);
    assert!(!finding_is_current(&service.store, &finding_id).await);
    repository.remove_worktree(&review_worktree);
}

#[tokio::test]
async fn accepted_candidate_invalidates_ancestor_and_dependency_closures() {
    let policy = required_git_policy(
        &["later-holistic-check"],
        &["reviewer"],
        &["holistic_cycle_review"],
    );
    let (ancestor_repository, ancestor_service, ancestor_workspace, ancestor_project) =
        submit_project_fixture_with_entries(&policy, independent_task_entries()).await;
    let ancestor_caller = caller_workspace(&ancestor_repository.canonical_path()).await;
    accept_planning_actions(
        &ancestor_service,
        &ancestor_workspace,
        &ancestor_project,
        &ancestor_caller,
    )
    .await;
    let ancestor_first = active_action_identifier(
        &ancestor_service.store,
        &ancestor_workspace,
        "P02/I01/S01/C01/T01",
        "implement",
    )
    .await;
    let ancestor_second = active_action_identifier(
        &ancestor_service.store,
        &ancestor_workspace,
        "P02/I01/S01/C01/T02",
        "implement",
    )
    .await;
    revise_document_and_publish_snapshot(
        &ancestor_service,
        &ancestor_caller,
        &ancestor_workspace,
        &ancestor_project,
        "P02/I01/S01/C01",
        "Revised cycle objective.",
    )
    .await;
    accept_current_planning_review(
        &ancestor_service,
        &ancestor_workspace,
        &ancestor_project,
        &ancestor_caller,
    )
    .await;
    assert!(action_is_invalidated(&ancestor_service.store, &ancestor_first).await);
    assert!(action_is_invalidated(&ancestor_service.store, &ancestor_second).await);
    assert_eq!(
        active_action(
            &ancestor_service.store,
            &ancestor_workspace,
            "P02/I01/S01/C01/T01",
            "implement",
        )
        .await
        .0,
        2
    );
    assert_eq!(
        active_action(
            &ancestor_service.store,
            &ancestor_workspace,
            "P02/I01/S01/C01/T02",
            "implement",
        )
        .await
        .0,
        2
    );

    let (dependency_repository, dependency_service, dependency_workspace, dependency_project) =
        submit_project_fixture_with_entries(&policy, dependency_prompt_entries()).await;
    let dependency_caller = caller_workspace(&dependency_repository.canonical_path()).await;
    accept_planning_actions(
        &dependency_service,
        &dependency_workspace,
        &dependency_project,
        &dependency_caller,
    )
    .await;
    let dependency_source = active_action_identifier(
        &dependency_service.store,
        &dependency_workspace,
        "P02/I01/S01/C01/T01",
        "implement",
    )
    .await;
    let dependency_target = active_action_identifier(
        &dependency_service.store,
        &dependency_workspace,
        "P02/I01/S01/C01/T02",
        "implement",
    )
    .await;
    revise_document_and_publish_snapshot(
        &dependency_service,
        &dependency_caller,
        &dependency_workspace,
        &dependency_project,
        "P02/I01/S01/C01/T01",
        "Revised dependency objective.",
    )
    .await;
    accept_current_planning_review(
        &dependency_service,
        &dependency_workspace,
        &dependency_project,
        &dependency_caller,
    )
    .await;
    assert!(action_is_invalidated(&dependency_service.store, &dependency_source).await);
    assert!(action_is_invalidated(&dependency_service.store, &dependency_target).await);
}

#[tokio::test]
async fn authored_planning_accepts_the_snapshot_published_by_its_own_checkout() {
    let (repository, service, workspace_id, project) =
        submit_project_fixture(include_bytes!("../../../.surgeist/checks.json")).await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    let author =
        return_imported_candidate_for_authoring(&service, &workspace_id, &project, &caller).await;
    let assignment = service
        .checkout_action(author, &caller)
        .await
        .expect("author checkout");
    let boundary = CoordinationCommandBoundary::new(service.store.clone());
    let prompt = service
        .coordinator_prompt(
            Parameters(CoordinatorPromptRequest {
                path: assignment.path.clone(),
                format: Some(ReadFormat::Json),
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("authoring creation context")
        .structured_content
        .expect("authoring prompt JSON");
    let authorization = serde_json::from_value::<CoordinatorCreateReference>(
        prompt["creation_context"]["authorization"].clone(),
    )
    .expect("authoring authorization");
    let expected_cursor = prompt["creation_context"]["expected_workspace_cursor"]
        .as_u64()
        .expect("authoring target cursor");
    let created = create_hierarchy_item(
        &service,
        &repository,
        Some("P02"),
        "Shared Codex Runtime",
        expected_cursor,
        Some(authorization),
    )
    .await
    .expect("initiative creation");
    assert_eq!(created.path, "P02/I02");
    boundary
        .edit(
            caller.workspace_key(),
            CoordinatorEditRequest {
                path: "P02/I02".into(),
                expected_generation: 0,
                document_operations: vec![DocumentEditInput::Insert {
                    parent_section_id: None,
                    ordinal: 1,
                    heading: "Objective".into(),
                    body: "One Codex-started runtime owns the database.".into(),
                    section_kind: SectionKindInput::Objective,
                }],
                dependency_operations: Vec::new(),
            },
        )
        .await
        .expect("initiative authoring");
    boundary
        .publish_revision(
            caller.workspace_key(),
            PublishDocumentRevision::new("P02/I02".into(), 1),
        )
        .await
        .expect("initiative revision");

    let prior = service
        .store
        .latest_snapshot(&workspace_id, &project)
        .await
        .expect("prior snapshot");
    let mut revisions = prior
        .revisions()
        .iter()
        .map(|(_, revision)| revision.clone())
        .collect::<Vec<_>>();
    revisions.push(RevisionPath::parse("P02/I02/V01").expect("initiative revision path"));
    service
        .publish(
            CoordinatorPublishRequest {
                command: CoordinatorPublishOperation::PlanningSnapshot {
                    path: project.to_string(),
                    revisions: revisions.iter().map(ToString::to_string).collect(),
                },
            },
            &caller,
        )
        .await
        .expect("new planning snapshot");

    submit_outcome(&service, &assignment, SubmissionOutcome::Completed)
        .await
        .expect("author completion");
    submit_outcome(&service, &assignment, SubmissionOutcome::Accepted)
        .await
        .expect("author acceptance");
    assert_eq!(
        service
            .store
            .lifecycle_status(&workspace_id, &project)
            .await
            .expect("planning review status")
            .scope
            .expect("scoped status")
            .lifecycle_stage,
        LifecycleStageInput::PlanningReview
    );
}

#[tokio::test]
async fn worker_completion_without_required_gate_is_rejected_before_role_or_git_mutation() {
    let policy = required_git_policy(&["required-ancestry"], &["worker"], &["implementation"]);
    let (repository, service, workspace_id, _project, assignment) =
        stale_submit_fixture_with_policy(&policy).await;
    repository.commit_source_change();
    let role_before = service
        .store
        .role_projection_bytes()
        .await
        .expect("role events before ungated submit");
    let git_events_before = table_count(&service.store, "coordination_git_events").await;
    let spans_before = table_count(&service.store, "coordination_git_spans").await;

    let result = submit_outcome(&service, &assignment, SubmissionOutcome::Completed).await;

    assert_required_gate_error(result);
    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("role events after ungated submit"),
        role_before
    );
    assert_eq!(
        table_count(&service.store, "coordination_git_events").await,
        git_events_before
    );
    assert_eq!(
        table_count(&service.store, "coordination_git_spans").await,
        spans_before
    );
    assert_eq!(
        service
            .store
            .current_action_for_request(
                &workspace_id,
                &HierarchyPath::parse(&assignment.path).expect("assignment path"),
                assignment.generation,
                &ContextDigest::parse(assignment.context_digest.clone()).expect("context"),
            )
            .await
            .expect("assignment remains current")
            .0
            .state,
        StoredAssignmentState::CheckedOut
    );
}

#[tokio::test]
async fn direct_state_writer_rejects_worker_completion_without_required_gate() {
    let policy = required_git_policy(&["required-ancestry"], &["worker"], &["implementation"]);
    let (_repository, service, workspace_id, _project, assignment) =
        stale_submit_fixture_with_policy(&policy).await;
    let path = HierarchyPath::parse(&assignment.path).expect("assignment path");
    let context =
        ContextDigest::parse(assignment.context_digest.clone()).expect("assignment context");
    let role_before = service
        .store
        .role_projection_bytes()
        .await
        .expect("role events before direct transition");
    let git_events_before = table_count(&service.store, "coordination_git_events").await;

    assert!(matches!(
        service
            .store
            .transition_assignment(
                &workspace_id,
                &path,
                assignment.generation,
                &context,
                SubmissionOutcome::Completed,
            )
            .await,
        Err(LifecycleError::IncompleteVerificationGate)
    ));
    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("role events after direct transition"),
        role_before
    );
    assert_eq!(
        table_count(&service.store, "coordination_git_events").await,
        git_events_before
    );
    assert_eq!(
        service
            .store
            .current_action_for_request(&workspace_id, &path, assignment.generation, &context,)
            .await
            .expect("assignment remains current")
            .0
            .state,
        StoredAssignmentState::CheckedOut
    );
}

#[tokio::test]
async fn prompt_includes_only_direct_dependency_sections_and_frozen_revision() {
    let policy = required_git_policy(&["future-review"], &["worker"], &["task_review"]);
    let (repository, service, workspace_id, project) =
        submit_project_fixture_with_entries(&policy, dependency_prompt_entries()).await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    accept_planning_actions(&service, &workspace_id, &project, &caller).await;
    let snapshot = service
        .store
        .latest_snapshot(&workspace_id, &project)
        .await
        .expect("planning snapshot");
    let document = service
        .document_read(
            Parameters(DocumentReadRequest {
                path: "P02/I01/S01/C01/T02".into(),
                offset: None,
                limit: None,
                body_limit_bytes: None,
                format: Some(ReadFormat::Json),
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("planning readback")
        .structured_content
        .expect("structured planning readback");
    assert_eq!(
        document["planning"]["selected_snapshot"]["snapshot_digest"],
        snapshot.digest().as_str()
    );
    assert_eq!(
        document["planning"]["dependencies"],
        json!([{
            "path": "P02/I01/S01/C01/T02",
            "depends_on": "P02/I01/S01/C01/T01",
        }])
    );
    let connection = service.store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT action_id FROM coordination_action_projection
             WHERE workspace_id = ? AND target_path = ? AND action_kind = 'implement'",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text("P02/I01/S01/C01/T02".into()),
            ],
        )
        .await
        .expect("target action query");
    let action_id = rows
        .next()
        .await
        .expect("target action row")
        .expect("target action")
        .get::<String>(0)
        .expect("target action identity");
    let target = HierarchyPath::parse("P02/I01/S01/C01/T02").expect("target");
    let direct = HierarchyPath::parse("P02/I01/S01/C01/T01").expect("direct dependency");
    let action = ActionRecord {
        action_id,
        workspace_id: workspace_id.clone(),
        project_path: project.clone(),
        target_path: target.clone(),
        generation: 1,
        role: CoordinationRole::Worker,
        action: super::super::lifecycle::StoredActionKind::Implement,
        stage: LifecycleStage::Implementation,
        state: StoredAssignmentState::Pending,
        precedence: 4,
        assignment_id: None,
        planning_snapshot_id: Some(snapshot.snapshot_id().clone()),
        planning_snapshot_digest: Some(snapshot.digest().clone()),
        dependencies: vec![direct],
    };
    let assignment = service
        .checkout_action(action, &caller)
        .await
        .expect("target checkout");
    let context =
        ContextDigest::parse(assignment.context_digest.clone()).expect("assignment context");
    let (_, frozen) = service
        .store
        .current_action_for_request(&workspace_id, &target, assignment.generation, &context)
        .await
        .expect("frozen target");
    let prompt: PromptEnvelope = serde_json::from_str(&frozen.prompt_json).expect("frozen prompt");
    assert_direct_dependency_prompt(&prompt);

    let repeated: PromptEnvelope =
        serde_json::from_str(&frozen.prompt_json).expect("repeated frozen prompt");
    assert_eq!(repeated, prompt);

    assert_unaccepted_snapshots_preserve_frozen_prompt(
        &service,
        &workspace_id,
        &project,
        &assignment,
        &prompt,
        snapshot.snapshot_id().as_str(),
    )
    .await;
    drop(repository);
}

#[tokio::test]
async fn fresh_checkout_accepts_publicly_edited_dependency_basis() {
    let policy = required_git_policy(&["future-review"], &["worker"], &["task_review"]);
    let (repository, service, workspace_id, project) =
        submit_project_fixture_with_entries(&policy, independent_task_entries()).await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    accept_planning_actions(&service, &workspace_id, &project, &caller).await;
    let target = HierarchyPath::parse("P02/I01/S01/C01/T02").expect("target");
    let prerequisite = HierarchyPath::parse("P02/I01/S01/C01/T01").expect("prerequisite");
    service
        .store
        .edit_action_dependencies(
            &workspace_id,
            &target,
            1,
            vec![prerequisite.clone()],
            Vec::new(),
        )
        .await
        .expect("public dependency edit");
    let snapshot = service
        .store
        .latest_snapshot(&workspace_id, &project)
        .await
        .expect("accepted snapshot");
    let connection = service.store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT action_id FROM coordination_action_projection
             WHERE workspace_id = ? AND target_path = ? AND action_kind = 'implement'",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(target.to_string()),
            ],
        )
        .await
        .expect("target action query");
    let action_id = rows
        .next()
        .await
        .expect("target action row")
        .expect("target action")
        .get::<String>(0)
        .expect("target action identity");
    let action = ActionRecord {
        action_id,
        workspace_id: workspace_id.clone(),
        project_path: project.clone(),
        target_path: target.clone(),
        generation: 1,
        role: CoordinationRole::Worker,
        action: StoredActionKind::Implement,
        stage: LifecycleStage::Implementation,
        state: StoredAssignmentState::Pending,
        precedence: 4,
        assignment_id: None,
        planning_snapshot_id: Some(snapshot.snapshot_id().clone()),
        planning_snapshot_digest: Some(snapshot.digest().clone()),
        dependencies: vec![prerequisite.clone()],
    };
    let assignment = service
        .checkout_action(action, &caller)
        .await
        .expect("fresh edited-dependency checkout");

    service
        .role_prompt(
            PromptRequest {
                path: target.to_string(),
                format: Some(ReadFormat::Json),
            },
            CoordinationRole::Worker,
            Some(&caller),
        )
        .await
        .expect("fresh checkout prompt keeps its edited dependency authority");
    let context = ContextDigest::parse(assignment.context_digest).expect("assignment context");
    let (current, frozen) = service
        .store
        .current_action_for_request(&workspace_id, &target, 1, &context)
        .await
        .expect("current edited-dependency assignment");
    assert_eq!(current.dependencies, [prerequisite]);
    service
        .store
        .validate_frozen_planning_basis(&current, &frozen)
        .await
        .expect("runtime dependency edit remains a valid frozen basis");
    drop(repository);
}

#[tokio::test]
async fn planning_review_prompt_includes_the_complete_snapshot_subtree() {
    let policy = required_git_policy(&["future-review"], &["worker"], &["task_review"]);
    let (repository, service, workspace_id, project) =
        submit_project_fixture_with_entries(&policy, planning_review_prompt_entries()).await;
    let caller = caller_workspace(&repository.canonical_path()).await;

    let review = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("planning review action");
    assert_eq!(review.stage, LifecycleStage::PlanningReview);
    let review_assignment = service
        .checkout_action(review, &caller)
        .await
        .expect("planning review checkout");
    let context = ContextDigest::parse(review_assignment.context_digest.clone())
        .expect("planning review context");
    let (_, frozen) = service
        .store
        .current_action_for_request(
            &workspace_id,
            &project,
            review_assignment.generation,
            &context,
        )
        .await
        .expect("frozen planning review");
    let prompt: PromptEnvelope =
        serde_json::from_str(&frozen.prompt_json).expect("planning review prompt");
    assert_eq!(
        prompt
            .relevant_sections
            .iter()
            .map(|section| section.document_path.as_str())
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([
            "P02",
            "P02/I01",
            "P02/I01/S01",
            "P02/I01/S01/C01",
            "P02/I01/S01/C01/T01",
        ])
    );
    assert!(prompt.relevant_sections.iter().any(|section| {
        section.kind == SectionKindInput::Narrative && section.body == "PLANNING_NARRATIVE"
    }));

    submit_outcome(&service, &review_assignment, SubmissionOutcome::Returned)
        .await
        .expect("planning review return");
    let retry_assignment = service
        .coordinator_next(
            Parameters(PathRequest {
                path: project.to_string(),
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("planning review retry")
        .0;
    assert_eq!(retry_assignment.generation, 1);
    assert_eq!(retry_assignment.role, RoleInput::Coordinator);
    assert_eq!(
        retry_assignment.stage,
        LifecycleStageInput::AuthoredPlanning
    );
    assert_ne!(
        retry_assignment.context_digest,
        review_assignment.context_digest
    );
    assert!(
        !active_action_exists(
            &service.store,
            &workspace_id,
            "P02/I01/S01/C01/T01",
            "implement",
        )
        .await
    );

    revise_document_and_publish_snapshot(
        &service,
        &caller,
        &workspace_id,
        &project,
        "P02/I01/S01/C01/T01",
        "Changed descendant task objective.",
    )
    .await;
    submit_outcome(&service, &retry_assignment, SubmissionOutcome::Completed)
        .await
        .expect("replacement author completion");
    submit_outcome(&service, &retry_assignment, SubmissionOutcome::Accepted)
        .await
        .expect("replacement author acceptance");
    let replacement_review = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("replacement planning review");
    assert_eq!(replacement_review.stage, LifecycleStage::PlanningReview);
    assert_eq!(
        replacement_review.generation,
        review_assignment.generation + 1
    );
    let replacement_assignment = service
        .checkout_action(replacement_review, &caller)
        .await
        .expect("replacement review checkout");
    let replacement_prompt = service
        .reviewer_prompt(
            Parameters(PromptRequest {
                path: replacement_assignment.path,
                format: Some(ReadFormat::Json),
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("replacement planning review prompt")
        .structured_content
        .expect("structured replacement prompt");
    let replacement_prompt: PromptEnvelope =
        serde_json::from_value(replacement_prompt).expect("replacement prompt");
    assert!(
        replacement_prompt
            .relevant_sections
            .iter()
            .any(|section| { section.body == "Changed descendant task objective." })
    );
}

#[tokio::test]
async fn unaccepted_ancestor_revision_does_not_invalidate_frozen_prompt() {
    let policy = required_git_policy(&["required-ancestry"], &["worker"], &["implementation"]);
    let (repository, service, workspace_id, project, assignment) =
        stale_submit_fixture_with_policy(&policy).await;
    let snapshot = service
        .store
        .latest_snapshot(&workspace_id, &project)
        .await
        .expect("planning snapshot");

    publish_changed_selection_snapshot(
        &service.store,
        &workspace_id,
        &project,
        snapshot.snapshot_id().as_str(),
        SnapshotReplacement {
            entity_path: "P02/I01/S01/C01",
            prior_revision_path: "P02/I01/S01/C01/V01",
            replacement_revision_path: "P02/I01/S01/C01/V02",
            replacement_objective: "Changed cycle ancestor objective.",
        },
    )
    .await;

    service
        .worker_prompt(
            Parameters(PromptRequest {
                path: assignment.path,
                format: Some(ReadFormat::Json),
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("unaccepted ancestor revision must preserve the frozen prompt");
}

#[tokio::test]
async fn task_reviewer_prompt_and_git_read_use_typed_direct_and_recursive_evidence() {
    let policy = required_git_policy(
        &["required-ancestry"],
        &["worker", "reviewer"],
        &["implementation", "task_review"],
    );
    let (repository, service, workspace_id, project, worker_assignment) =
        stale_submit_fixture_with_policy(&policy).await;
    repository.commit_source_change();
    assert_eq!(
        verify_outcome(&service, &worker_assignment, None).await["required_gate"],
        "passed"
    );
    submit_outcome(&service, &worker_assignment, SubmissionOutcome::Completed)
        .await
        .expect("worker completion");

    let reviewer = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("task review action");
    let reviewer_assignment = service
        .checkout_action(
            reviewer,
            &caller_workspace(&repository.canonical_path()).await,
        )
        .await
        .expect("task review checkout");
    let prompt = service
        .reviewer_prompt(
            Parameters(PromptRequest {
                path: reviewer_assignment.path.clone(),
                format: Some(ReadFormat::Json),
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("reviewer prompt")
        .structured_content
        .expect("structured reviewer prompt");
    assert_eq!(prompt["git_evidence"]["aggregation"], "direct");
    assert_eq!(
        prompt["git_evidence"]["spans"][0]["path"],
        reviewer_assignment.path
    );
    assert_eq!(
        prompt["git_evidence"]["commits"]
            .as_array()
            .expect("review commits")
            .len(),
        1
    );
    assert_eq!(
        prompt["git_evidence"]["commits"][0]["changed_paths"],
        json!(["src/lib.rs"])
    );
    assert_eq!(
        prompt["git_evidence"]["spans"][0]["repository_basis"]["worktree_root"],
        repository
            .canonical_path()
            .to_str()
            .expect("UTF-8 repository")
    );

    for scope in ["P02/I01/S01/C01", "P02/I01/S01", "P02/I01", "P02"] {
        let evidence = service
            .git_evidence(
                Parameters(GitEvidenceRequest {
                    path: scope.into(),
                    format: Some(ReadFormat::Json),
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("aggregate evidence")
            .structured_content
            .expect("structured aggregate evidence");
        assert_eq!(
            evidence["direct"]["commits"]
                .as_array()
                .expect("aggregate direct commits")
                .len(),
            0,
            "{scope}"
        );
        assert_eq!(
            evidence["recursive"]["commits"]
                .as_array()
                .expect("aggregate recursive commits")
                .len(),
            1,
            "{scope}"
        );
    }
}

#[tokio::test]
async fn scoped_status_exposes_recovery_state_without_full_hierarchy_reads() {
    let fixture = accepted_recovery_fixture().await;
    let read_status = || async {
        fixture
            .service
            .coordinator_status(
                Parameters(StatusRequest {
                    path: Some(fixture.assignment.path.clone()),
                    format: Some(ReadFormat::Json),
                }),
                caller_metadata(&fixture.repository.canonical_path()),
            )
            .await
            .expect("scoped status")
            .structured_content
            .expect("structured status")
    };

    let before = read_status().await;
    let compact = fixture
        .service
        .coordinator_status(
            Parameters(StatusRequest {
                path: Some(fixture.assignment.path.clone()),
                format: None,
            }),
            caller_metadata(&fixture.repository.canonical_path()),
        )
        .await
        .expect("compact status")
        .content
        .first()
        .and_then(|content| content.as_text())
        .expect("compact status text")
        .text
        .clone();
    let complete_size = serde_json::to_vec(&before).expect("status JSON").len();
    assert!(
        compact.len().saturating_mul(2) < complete_size,
        "compact status is {} bytes and complete JSON is {complete_size} bytes",
        compact.len()
    );
    assert!(
        compact.contains(
            before["workspace"]["workspace_key"]
                .as_str()
                .expect("registered workspace provenance")
        )
    );
    assert_eq!(before["workspace"]["registered"], true);
    assert!(before["scope"]["planning"]["accepted"].is_object());
    assert_eq!(
        before["scope"]["findings"][0]["finding_id"],
        fixture.finding_id
    );
    assert_eq!(before["scope"]["findings"][0]["disposition"], "open");
    assert_eq!(
        before["scope"]["git_evidence"]["direct"]["commits"]
            .as_array()
            .expect("direct commits")
            .len(),
        1
    );
    let actions = before["scope"]["actions"]
        .as_array()
        .expect("status actions");
    assert!(actions.iter().all(|action| {
        action["reservation"]["active"] == false
            && action["persisted_gate"]["bundle_digest"].is_string()
    }));

    resolve_fixture_finding(&fixture, &fixture.finding_id)
        .await
        .expect("resolve finding");
    let after = read_status().await;
    assert_eq!(after["scope"]["findings"][0]["disposition"], "resolved");
    assert_eq!(
        after["scope"]["findings"][0]["finding_id"],
        fixture.finding_id
    );
}

#[tokio::test]
async fn status_and_planning_reject_action_overflow_before_building_views() {
    let fixture = accepted_recovery_fixture().await;
    let connection = fixture
        .service
        .store
        .database
        .connect()
        .expect("connection");
    seed_action_overflow(&connection, &fixture.workspace_id, &fixture.assignment.path).await;

    assert_observability_bound(&fixture, "scope exceeds the 256-action observability bound").await;
}

#[tokio::test]
async fn status_and_planning_reject_dependency_overflow_before_building_views() {
    let fixture = accepted_recovery_fixture().await;
    let connection = fixture
        .service
        .store
        .database
        .connect()
        .expect("connection");
    connection
        .sql_execute(
            "INSERT INTO coordination_action_projection (
                 action_id, workspace_id, project_path, target_path, generation,
                 role, action_kind, lifecycle_stage, state, precedence, assignment_id,
                 planning_snapshot_id, planning_snapshot_digest, invalidated_sequence,
                 last_sequence
             ) VALUES (
                 'observability-dependency-action', ?, 'P02', ?, 10000,
                 'reviewer', 'review', 'task_review', 'pending', 4, NULL,
                 NULL, NULL, NULL, 1
             )",
            vec![
                Value::Text(fixture.workspace_id.to_string()),
                Value::Text(fixture.assignment.path.clone()),
            ],
        )
        .await
        .expect("seed dependency action");
    seed_dependency_overflow(&connection).await;

    assert_observability_bound(
        &fixture,
        "scope exceeds the 1024-dependency observability bound",
    )
    .await;
}

#[tokio::test]
async fn workspace_and_scoped_status_reject_project_overflow_before_building_views() {
    let fixture = accepted_recovery_fixture().await;
    let connection = fixture
        .service
        .store
        .database
        .connect()
        .expect("connection");
    seed_project_overflow(&connection, &fixture.workspace_id).await;
    let expected = "coordination lifecycle projection is corrupt: workspace exceeds the \
                    99-project observability bound";

    for path in [None, Some(fixture.assignment.path.clone())] {
        let error = fixture
            .service
            .coordinator_status(
                Parameters(StatusRequest {
                    path,
                    format: Some(ReadFormat::Json),
                }),
                caller_metadata(&fixture.repository.canonical_path()),
            )
            .await
            .expect_err("project overflow must fail before status construction");
        assert_eq!(error.into_failure().message, expected);
    }
}

#[tokio::test]
async fn scoped_status_maps_generation_and_publication_recovery_states() {
    let fixture = accepted_recovery_fixture().await;
    let generated_operation = insert_status_operation(
        &fixture,
        "generated_plans",
        "git_committed",
        Some(r#"{"candidate_digest":"internal"}"#),
    )
    .await;
    let publication_operation = insert_status_operation(
        &fixture,
        "publication",
        "prepared",
        Some(r#"{"target":"fsck"}"#),
    )
    .await;

    let status = status_json(&fixture).await;
    assert_eq!(status["scope"]["generated_operation"]["recovery"], "resume");
    assert!(status["scope"]["generated_operation"]["target"].is_null());
    assert_eq!(
        status["scope"]["publication"]["recovery"],
        "await_attestation"
    );
    assert_eq!(
        status["scope"]["publication"]["target"],
        json!({"target": "fsck"})
    );

    insert_status_attestation(&fixture, &publication_operation, "available").await;
    let status = status_json(&fixture).await;
    assert_eq!(status["scope"]["publication"]["recovery"], "resume");
    assert_eq!(
        status["scope"]["publication"]["attestation_state"],
        "available"
    );

    update_status_operation(&fixture, &generated_operation, "recorded", None).await;
    update_status_operation(
        &fixture,
        &publication_operation,
        "recorded",
        Some("consumed"),
    )
    .await;
    let status = status_json(&fixture).await;
    assert_eq!(
        status["scope"]["generated_operation"]["recovery"],
        "complete"
    );
    assert_eq!(status["scope"]["publication"]["recovery"], "complete");
    assert_eq!(
        status["scope"]["publication"]["attestation_state"],
        "consumed"
    );
}

#[tokio::test]
async fn direct_publication_attestation_rejects_a_non_frozen_snapshot_without_writing() {
    let policy = include_bytes!("../../../.surgeist/checks.json");
    let (repository, service, workspace_id, project) = submit_project_fixture(policy).await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    accept_planning_actions(&service, &workspace_id, &project, &caller).await;
    let connection = service.store.database.connect().expect("connection");
    connection
        .sql_execute(
            "UPDATE coordination_action_projection
             SET state = CASE WHEN action_kind = 'publish' THEN 'pending' ELSE 'accepted' END,
                 assignment_id = NULL
             WHERE workspace_id = ? AND invalidated_sequence IS NULL",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await
        .expect("seed publication prerequisites");
    connection
        .sql_execute(
            "INSERT INTO coordination_lifecycle_decisions (
                 decision_id, workspace_id, project_path, from_stage, to_stage,
                 basis_digest, recorded_sequence
             ) VALUES (
                 'publication-attestation-stage', ?, ?, 'generated_planning_snapshot',
                 'authorized_publication', ?, 10000
             )",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(project.to_string()),
                Value::Text(format!("sha256:{}", "a".repeat(64))),
            ],
        )
        .await
        .expect("seed publication lifecycle stage");
    let publication = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("publication action");
    assert_eq!(publication.action, StoredActionKind::Publish);
    let assignment = service
        .checkout_action(publication, &caller)
        .await
        .expect("publication checkout");
    let wrong_snapshot = format!("sha256:{}", "b".repeat(64));
    assert_ne!(wrong_snapshot, assignment.planning_snapshot_digest);
    let before = table_count(&service.store, "coordination_git_operations").await;

    let error = service
        .publish(
            CoordinatorPublishRequest {
                command: CoordinatorPublishOperation::PublicationAttestation {
                    path: project.to_string(),
                    target: PublicationTargetInput::Fsck,
                    snapshot_digest: wrong_snapshot,
                    expected_head: repository.head(),
                    prepared_operation_digest: format!("sha256:{}", "c".repeat(64)),
                    one_use_proof: "proof-must-not-be-consumed".into(),
                },
            },
            &caller,
        )
        .await
        .expect_err("non-frozen publication snapshot must fail");
    assert_eq!(
        error.into_failure().message,
        "publication snapshot digest does not match the frozen assignment"
    );
    assert_eq!(
        table_count(&service.store, "coordination_git_operations").await,
        before
    );
}

#[tokio::test]
async fn finding_recovery_is_path_scoped_for_planning_and_implementation() {
    let fixture = accepted_recovery_fixture().await;
    let planning_in_scope = format!("finding-{}", uuid::Uuid::now_v7());
    let planning_out_of_scope = format!("finding-{}", uuid::Uuid::now_v7());
    let implementation_out_of_scope = format!("finding-{}", uuid::Uuid::now_v7());
    insert_planning_finding(
        &fixture.service.store,
        &fixture.workspace_id,
        &fixture.assignment.path,
        &planning_in_scope,
    )
    .await;
    insert_planning_finding(
        &fixture.service.store,
        &fixture.workspace_id,
        "P02",
        &planning_out_of_scope,
    )
    .await;
    insert_out_of_scope_implementation_finding(
        &fixture.service.store,
        &fixture.workspace_id,
        &fixture.assignment.path,
        &implementation_out_of_scope,
    )
    .await;

    for finding_id in [&planning_out_of_scope, &implementation_out_of_scope] {
        let error = resolve_fixture_finding(&fixture, finding_id)
            .await
            .err()
            .expect("out-of-scope finding must be rejected");
        assert_eq!(
            error.into_failure().message,
            format!("finding '{finding_id}' does not exist or is closed")
        );
        assert_eq!(
            finding_disposition(&fixture.service.store, finding_id).await,
            "open"
        );
    }

    for finding_id in [&planning_in_scope, &fixture.finding_id] {
        resolve_fixture_finding(&fixture, finding_id)
            .await
            .expect("in-scope finding must resolve");
        assert_eq!(
            finding_disposition(&fixture.service.store, finding_id).await,
            "resolved"
        );
    }
}

#[tokio::test]
async fn resolving_reserved_planning_finding_requests_authored_correction() {
    let (repository, service, workspace_id, project) =
        submit_project_fixture(include_bytes!("../../../.surgeist/checks.json")).await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    let review = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("initial planning review");
    let assignment = service
        .checkout_action(review, &caller)
        .await
        .expect("planning review checkout");
    let finding_id = record_planning_finding(
        &service.store,
        &workspace_id,
        &project,
        "P02/I01/S01/C01/T01",
    )
    .await;

    service
        .admin_correct(
            Parameters(AdminCorrectionRequest {
                correction: AdminCorrectionOperation::ResolveFinding {
                    path: assignment.path.clone(),
                    generation: assignment.generation,
                    context_digest: assignment.context_digest.clone(),
                    finding_id: finding_id.clone(),
                    reason: "request authored correction".into(),
                },
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("resolve planning finding");

    let status = service
        .coordinator_status(
            Parameters(StatusRequest {
                path: Some(project.to_string()),
                format: Some(ReadFormat::Json),
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("correction status")
        .structured_content
        .expect("structured correction status");
    assert_eq!(status["scope"]["lifecycle_stage"], "authored_planning");
    assert_eq!(status["scope"]["findings"][0]["finding_id"], finding_id);
    assert_eq!(status["scope"]["findings"][0]["disposition"], "resolved");
    assert!(
        status["scope"]["actions"]
            .as_array()
            .is_some_and(|actions| {
                actions.iter().any(|action| {
                    action["path"] == project.to_string()
                        && action["role"] == "coordinator"
                        && action["action"] == "author"
                        && action["stage"] == "authored_planning"
                        && action["state"] == "pending"
                })
            })
    );
    let committed = service
        .store
        .role_projection_bytes()
        .await
        .expect("committed correction projection");
    service
        .store
        .rebuild_projections()
        .await
        .expect("replay correction projection");
    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("replayed correction projection"),
        committed
    );
}

async fn status_json(fixture: &AcceptedRecoveryFixture) -> serde_json::Value {
    fixture
        .service
        .coordinator_status(
            Parameters(StatusRequest {
                path: Some(fixture.assignment.path.clone()),
                format: Some(ReadFormat::Json),
            }),
            caller_metadata(&fixture.repository.canonical_path()),
        )
        .await
        .expect("scoped operation status")
        .structured_content
        .expect("structured operation status")
}

async fn assert_observability_bound(fixture: &AcceptedRecoveryFixture, expected: &str) {
    let path = HierarchyPath::parse(&fixture.assignment.path).expect("assignment path");
    let expected = format!("coordination lifecycle projection is corrupt: {expected}");
    let status_error = fixture
        .service
        .store
        .lifecycle_status(&fixture.workspace_id, &path)
        .await
        .expect_err("status must fail closed at its observability bound");
    assert_eq!(status_error.to_string(), expected);

    let planning_error = fixture
        .service
        .store
        .planning_readback(&fixture.workspace_id, &path)
        .await
        .expect_err("planning readback must fail closed at its observability bound");
    assert_eq!(planning_error.to_string(), expected);
}

async fn seed_action_overflow(
    connection: &turso::Connection,
    workspace_id: &WorkspaceId,
    path: &str,
) {
    let rows = (1..=257)
        .map(|value| {
            format!(
                "('observability-overflow-action-{value}', ?, 'P02', ?, {}, \
                 'reviewer', 'review', 'task_review', 'pending', 4, NULL, NULL, \
                 NULL, NULL, 1)",
                10_000 + value
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let values = (1..=257)
        .flat_map(|_| {
            [
                Value::Text(workspace_id.to_string()),
                Value::Text(path.to_owned()),
            ]
        })
        .collect::<Vec<_>>();
    connection
        .sql_execute(
            &format!(
                "INSERT INTO coordination_action_projection (
                     action_id, workspace_id, project_path, target_path, generation,
                     role, action_kind, lifecycle_stage, state, precedence, assignment_id,
                     planning_snapshot_id, planning_snapshot_digest, invalidated_sequence,
                     last_sequence
                 ) VALUES {rows}"
            ),
            values,
        )
        .await
        .expect("seed action overflow");
}

async fn seed_dependency_overflow(connection: &turso::Connection) {
    for start in (1..=1_025).step_by(400) {
        let end = (start + 399).min(1_025);
        let rows = (start..=end)
            .map(|value| {
                let initiative = ((value - 1) / 99) + 1;
                let sequence = ((value - 1) % 99) + 1;
                format!(
                    "('observability-dependency-action', \
                     'P02/I{initiative:02}/S{sequence:02}')"
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        connection
            .sql_execute(
                &format!(
                    "INSERT INTO coordination_action_dependencies (
                         action_id, dependency_path
                     ) VALUES {rows}"
                ),
                Vec::<Value>::new(),
            )
            .await
            .expect("seed dependency overflow");
    }
}

async fn seed_project_overflow(connection: &turso::Connection, workspace_id: &WorkspaceId) {
    let rows = (1..=99)
        .map(|value| {
            format!(
                "('observability-overflow-project-{value}', ?, 'project', NULL, 'workspace', \
                 'overflow-project-{value}', {}, 'Overflow Project', 0, 1)",
                1_000 + value
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    connection
        .sql_execute(
            &format!(
                "INSERT INTO coordination_entity_projection (
                     entity_id, workspace_id, kind, parent_entity_id, owner_key,
                     canonical_path, numeric_code, title, archived, last_sequence
                 ) VALUES {rows}"
            ),
            (1..=99)
                .map(|_| Value::Text(workspace_id.to_string()))
                .collect::<Vec<_>>(),
        )
        .await
        .expect("seed project overflow");
}

async fn insert_status_operation(
    fixture: &AcceptedRecoveryFixture,
    kind: &str,
    state: &str,
    target_json: Option<&str>,
) -> String {
    let operation_id = format!("operation-{}", uuid::Uuid::now_v7());
    let project = HierarchyPath::parse(&fixture.assignment.path)
        .expect("assignment path")
        .parent()
        .and_then(|path| path.parent())
        .and_then(|path| path.parent())
        .and_then(|path| path.parent())
        .expect("project path");
    let connection = fixture
        .service
        .store
        .database
        .connect()
        .expect("connection");
    connection
        .sql_execute(
            "INSERT INTO coordination_git_operations (
                operation_id, workspace_id, assignment_id, project_path, operation_kind,
                state, prepared_digest, expected_head, resulting_commit, worktree_root,
                git_directory, head_reference, snapshot_digest, project_folder,
                target_json, failure
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'refs/heads/main', ?, NULL, ?, NULL)",
            vec![
                Value::Text(operation_id.clone()),
                Value::Text(fixture.workspace_id.to_string()),
                Value::Text(fixture.assignment_id.to_string()),
                Value::Text(project.to_string()),
                Value::Text(kind.to_owned()),
                Value::Text(state.to_owned()),
                Value::Text(format!("sha256:{}", "a".repeat(64))),
                Value::Text(fixture.repository.head()),
                Value::Null,
                Value::Text(
                    fixture
                        .repository
                        .canonical_path()
                        .to_string_lossy()
                        .into_owned(),
                ),
                Value::Text(
                    fixture
                        .repository
                        .canonical_path()
                        .join(".git")
                        .to_string_lossy()
                        .into_owned(),
                ),
                Value::Text(fixture.assignment.planning_snapshot_digest.clone()),
                target_json.map_or(Value::Null, |target| Value::Text(target.to_owned())),
            ],
        )
        .await
        .expect("status operation");
    operation_id
}

async fn insert_status_attestation(
    fixture: &AcceptedRecoveryFixture,
    operation_id: &str,
    state: &str,
) {
    let connection = fixture
        .service
        .store
        .database
        .connect()
        .expect("connection");
    connection
        .sql_execute(
            "INSERT INTO coordination_publication_attestations (
                attestation_digest, operation_id, project_path, publication_kind,
                target_json, snapshot_digest, expected_head, prepared_operation_digest, state
             ) VALUES (?, ?, 'P02', 'fsck', '{\"target\":\"fsck\"}', ?, ?, ?, ?)",
            vec![
                Value::Text(format!("sha256:{}", "b".repeat(64))),
                Value::Text(operation_id.to_owned()),
                Value::Text(fixture.assignment.planning_snapshot_digest.clone()),
                Value::Text(fixture.repository.head()),
                Value::Text(format!("sha256:{}", "a".repeat(64))),
                Value::Text(state.to_owned()),
            ],
        )
        .await
        .expect("status attestation");
}

async fn update_status_operation(
    fixture: &AcceptedRecoveryFixture,
    operation_id: &str,
    state: &str,
    attestation_state: Option<&str>,
) {
    let connection = fixture
        .service
        .store
        .database
        .connect()
        .expect("connection");
    connection
        .sql_execute(
            "UPDATE coordination_git_operations SET state = ? WHERE operation_id = ?",
            vec![
                Value::Text(state.to_owned()),
                Value::Text(operation_id.to_owned()),
            ],
        )
        .await
        .expect("update status operation");
    if let Some(attestation_state) = attestation_state {
        connection
            .sql_execute(
                "UPDATE coordination_publication_attestations
                 SET state = ? WHERE operation_id = ?",
                vec![
                    Value::Text(attestation_state.to_owned()),
                    Value::Text(operation_id.to_owned()),
                ],
            )
            .await
            .expect("update status attestation");
    }
}

async fn insert_implementation_finding(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    frozen: &FrozenAssignmentContext,
    finding_id: &str,
) {
    let connection = store.database.connect().expect("connection");
    connection
        .sql_execute(
            "INSERT INTO coordination_findings (
                finding_id, workspace_id, finding_kind, snapshot_id, revision_id,
                section_id, assignment_id, severity, summary, detail, disposition,
                recorded_sequence, invalidated_sequence
             ) VALUES (?, ?, 'implementation', NULL, NULL, NULL, ?, 'high',
                       'review finding', 'review detail', 'open', 1, NULL)",
            vec![
                Value::Text(finding_id.to_owned()),
                Value::Text(workspace_id.to_string()),
                Value::Text(frozen.assignment_id.to_string()),
            ],
        )
        .await
        .expect("implementation finding");
}

async fn insert_planning_finding(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    entity_path: &str,
    finding_id: &str,
) {
    let connection = store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT revision.revision_id, section.section_id, selection.snapshot_id
             FROM coordination_document_revisions revision
             JOIN coordination_revision_sections section
               ON section.revision_id = revision.revision_id
             JOIN coordination_snapshot_revisions selection
               ON selection.revision_id = revision.revision_id
             WHERE revision.workspace_id = ? AND revision.entity_path = ?
             ORDER BY revision.revision_number DESC, section.ordinal
             LIMIT 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(entity_path.to_owned()),
            ],
        )
        .await
        .expect("planning finding revision query");
    let row = rows
        .next()
        .await
        .expect("planning finding revision row")
        .expect("planning finding revision exists");
    connection
        .sql_execute(
            "INSERT INTO coordination_findings (
                finding_id, workspace_id, finding_kind, snapshot_id, revision_id,
                section_id, assignment_id, severity, summary, detail, disposition,
                recorded_sequence, invalidated_sequence
             ) VALUES (?, ?, 'planning', ?, ?, ?, NULL, 'high',
                       'planning finding', 'planning detail', 'open', 1, NULL)",
            vec![
                Value::Text(finding_id.to_owned()),
                Value::Text(workspace_id.to_string()),
                Value::Text(row.get::<String>(2).expect("planning snapshot")),
                Value::Text(row.get::<String>(0).expect("planning revision")),
                Value::Text(row.get::<String>(1).expect("planning section")),
            ],
        )
        .await
        .expect("planning finding");
}

async fn insert_out_of_scope_implementation_finding(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    guarded_path: &str,
    finding_id: &str,
) {
    let connection = store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT assignment_id FROM coordination_assignments
             WHERE workspace_id = ? AND target_path <> ?
               AND target_path NOT LIKE ? || '/%'
             ORDER BY target_path, generation, assignment_id LIMIT 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(guarded_path.to_owned()),
                Value::Text(guarded_path.to_owned()),
            ],
        )
        .await
        .expect("out-of-scope assignment query");
    let assignment_id = rows
        .next()
        .await
        .expect("out-of-scope assignment row")
        .expect("out-of-scope assignment exists")
        .get::<String>(0)
        .expect("out-of-scope assignment ID");
    insert_implementation_finding_by_assignment(store, workspace_id, &assignment_id, finding_id)
        .await;
}

async fn insert_implementation_finding_by_assignment(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    assignment_id: &str,
    finding_id: &str,
) {
    let connection = store.database.connect().expect("connection");
    connection
        .sql_execute(
            "INSERT INTO coordination_findings (
                finding_id, workspace_id, finding_kind, snapshot_id, revision_id,
                section_id, assignment_id, severity, summary, detail, disposition,
                recorded_sequence, invalidated_sequence
             ) VALUES (?, ?, 'implementation', NULL, NULL, NULL, ?, 'high',
                       'review finding', 'review detail', 'open', 1, NULL)",
            vec![
                Value::Text(finding_id.to_owned()),
                Value::Text(workspace_id.to_string()),
                Value::Text(assignment_id.to_owned()),
            ],
        )
        .await
        .expect("implementation finding by assignment");
}

async fn resolve_fixture_finding(
    fixture: &AcceptedRecoveryFixture,
    finding_id: &str,
) -> Result<Json<OperationResult>, ToolError> {
    fixture
        .service
        .admin_correct(
            Parameters(AdminCorrectionRequest {
                correction: AdminCorrectionOperation::ResolveFinding {
                    path: fixture.assignment.path.clone(),
                    generation: fixture.assignment.generation,
                    context_digest: fixture.assignment.context_digest.clone(),
                    finding_id: finding_id.to_owned(),
                    reason: "resolve scoped finding".into(),
                },
            }),
            caller_metadata(&fixture.repository.canonical_path()),
        )
        .await
}

#[tokio::test]
async fn complete_passed_required_bundle_advances_worker_completion_and_replays() {
    let policy = required_git_policy(&["required-ancestry"], &["worker"], &["implementation"]);
    let (repository, service, workspace_id, project, assignment) =
        stale_submit_fixture_with_policy(&policy).await;
    repository.commit_source_change();

    let verification = verify_outcome(&service, &assignment, None).await;
    assert_eq!(verification["required_gate"], "passed");
    assert_eq!(verification["required_check_count"], 1);
    submit_outcome(&service, &assignment, SubmissionOutcome::Completed)
        .await
        .expect("gated worker completion");

    let role_before = service
        .store
        .role_projection_bytes()
        .await
        .expect("role projection before replay");
    let status_before = service
        .store
        .lifecycle_status(&workspace_id, &project)
        .await
        .expect("status before replay");
    assert_eq!(
        table_count(&service.store, "coordination_verification_runs").await,
        1
    );
    assert_eq!(
        table_count(&service.store, "coordination_git_spans").await,
        1
    );

    service
        .store
        .rebuild_projections()
        .await
        .expect("gated completion replay");

    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection after replay"),
        role_before
    );
    assert_eq!(
        service
            .store
            .lifecycle_status(&workspace_id, &project)
            .await
            .expect("status after replay"),
        status_before
    );
    assert_eq!(
        table_count(&service.store, "coordination_verification_runs").await,
        1
    );
    assert_eq!(
        table_count(&service.store, "coordination_git_spans").await,
        1
    );
}

#[tokio::test]
async fn passed_verification_rejects_committed_source_change_before_submission() {
    let policy = required_git_policy(&["required-ancestry"], &["worker"], &["implementation"]);
    let (repository, service, workspace_id, _project, assignment) =
        stale_submit_fixture_with_policy(&policy).await;
    repository.commit_source_change();
    assert_eq!(
        verify_outcome(&service, &assignment, None).await["required_gate"],
        "passed"
    );
    repository.commit_followup_source_change();
    let role_before = service
        .store
        .role_projection_bytes()
        .await
        .expect("role events before changed submission");
    let git_events_before = table_count(&service.store, "coordination_git_events").await;
    let spans_before = table_count(&service.store, "coordination_git_spans").await;

    assert_required_gate_error(
        submit_outcome(&service, &assignment, SubmissionOutcome::Completed).await,
    );

    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("role events after changed submission"),
        role_before
    );
    assert_eq!(
        table_count(&service.store, "coordination_git_events").await,
        git_events_before
    );
    assert_eq!(
        table_count(&service.store, "coordination_git_spans").await,
        spans_before
    );
    let path = HierarchyPath::parse(&assignment.path).expect("assignment path");
    let context =
        ContextDigest::parse(assignment.context_digest.clone()).expect("assignment context");
    assert_eq!(
        service
            .store
            .current_action_for_request(&workspace_id, &path, assignment.generation, &context,)
            .await
            .expect("assignment remains checked out")
            .0
            .state,
        StoredAssignmentState::CheckedOut
    );
}

#[tokio::test]
async fn passed_verification_rejects_uncommitted_source_change_before_submission() {
    let policy = required_git_policy(&["required-ancestry"], &["worker"], &["implementation"]);
    let (repository, service, _workspace_id, _project, assignment) =
        stale_submit_fixture_with_policy(&policy).await;
    repository.commit_source_change();
    assert_eq!(
        verify_outcome(&service, &assignment, None).await["required_gate"],
        "passed"
    );
    repository.write_followup_source_change();
    let role_before = service
        .store
        .role_projection_bytes()
        .await
        .expect("role events before dirty submission");
    let git_events_before = table_count(&service.store, "coordination_git_events").await;
    let spans_before = table_count(&service.store, "coordination_git_spans").await;

    assert_required_gate_error(
        submit_outcome(&service, &assignment, SubmissionOutcome::Completed).await,
    );

    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("role events after dirty submission"),
        role_before
    );
    assert_eq!(
        table_count(&service.store, "coordination_git_events").await,
        git_events_before
    );
    assert_eq!(
        table_count(&service.store, "coordination_git_spans").await,
        spans_before
    );
}

#[tokio::test]
async fn partial_required_bundle_rejects_worker_completion() {
    let policy = required_git_policy(
        &["required-ancestry-one", "required-ancestry-two"],
        &["worker"],
        &["implementation"],
    );
    let (repository, service, _workspace_id, _project, assignment) =
        stale_submit_fixture_with_policy(&policy).await;
    repository.commit_source_change();

    let verification = verify_outcome(
        &service,
        &assignment,
        Some(vec!["required-ancestry-one".into()]),
    )
    .await;
    assert_eq!(verification["required_gate"], "incomplete");
    assert_eq!(
        table_count(&service.store, "coordination_verification_runs").await,
        0
    );

    let role_before = service
        .store
        .role_projection_bytes()
        .await
        .expect("role projection before partial submit");
    let git_events_before = table_count(&service.store, "coordination_git_events").await;
    assert_required_gate_error(
        submit_outcome(&service, &assignment, SubmissionOutcome::Completed).await,
    );
    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection after partial submit"),
        role_before
    );
    assert_eq!(
        table_count(&service.store, "coordination_git_events").await,
        git_events_before
    );
}

#[tokio::test]
async fn failed_required_bundle_rejects_worker_completion() {
    let policy = failing_required_policy();
    let (repository, service, _workspace_id, _project, assignment) =
        stale_submit_fixture_with_policy(&policy).await;
    repository.commit_source_change();

    let verification = verify_outcome(&service, &assignment, None).await;
    assert_eq!(verification["required_gate"], "failed");
    assert_eq!(
        table_count(&service.store, "coordination_verification_runs").await,
        1
    );

    let role_before = service
        .store
        .role_projection_bytes()
        .await
        .expect("role projection before failed submit");
    let git_events_before = table_count(&service.store, "coordination_git_events").await;
    assert_required_gate_error(
        submit_outcome(&service, &assignment, SubmissionOutcome::Completed).await,
    );
    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection after failed submit"),
        role_before
    );
    assert_eq!(
        table_count(&service.store, "coordination_git_events").await,
        git_events_before
    );
}

#[tokio::test]
async fn stale_persisted_bundle_rejects_worker_completion() {
    let policy = required_git_policy(&["required-ancestry"], &["worker"], &["implementation"]);
    let (repository, service, _workspace_id, _project, assignment) =
        stale_submit_fixture_with_policy(&policy).await;
    repository.commit_source_change();
    assert_eq!(
        verify_outcome(&service, &assignment, None).await["required_gate"],
        "passed"
    );
    let connection = service.store.database.connect().expect("connection");
    connection
        .sql_execute(
            "UPDATE coordination_verification_runs SET context_digest = ?",
            vec![Value::Text("stale-context".into())],
        )
        .await
        .expect("stale verification projection");

    let role_before = service
        .store
        .role_projection_bytes()
        .await
        .expect("role projection before stale evidence submit");
    let git_events_before = table_count(&service.store, "coordination_git_events").await;
    assert_required_gate_error(
        submit_outcome(&service, &assignment, SubmissionOutcome::Completed).await,
    );
    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection after stale evidence submit"),
        role_before
    );
    assert_eq!(
        table_count(&service.store, "coordination_git_events").await,
        git_events_before
    );
}

#[tokio::test]
async fn frozen_git_basis_rejects_advertised_write_scope_drift() {
    let (_repository, service, workspace_id, _project, assignment) = stale_submit_fixture().await;
    let path = HierarchyPath::parse(&assignment.path).expect("assignment path");
    let context = ContextDigest::parse(assignment.context_digest).expect("assignment context");
    let (action, frozen) = service
        .store
        .current_action_for_request(&workspace_id, &path, assignment.generation, &context)
        .await
        .expect("frozen assignment");
    let assignment_id = action.assignment_id.expect("assignment Git basis");
    service
        .store
        .validate_frozen_git_basis(&assignment_id, &frozen.repository_basis)
        .await
        .expect("unchanged frozen basis");

    let mut drifted = frozen.repository_basis;
    drifted.authorized_write_paths = vec!["src".into()];
    let error = service
        .store
        .validate_frozen_git_basis(&assignment_id, &drifted)
        .await
        .expect_err("write-scope drift must fail");
    assert!(matches!(
        error,
        GitStoreError::WorktreeIdentityMismatch("frozen assignment basis")
    ));
}

#[tokio::test]
async fn direct_state_writer_rejects_every_wrong_verification_binding() {
    let policy = required_git_policy(&["required-ancestry"], &["worker"], &["implementation"]);
    let (_repository, service, workspace_id, _project, assignment) =
        stale_submit_fixture_with_policy(&policy).await;
    assert_eq!(
        verify_outcome(&service, &assignment, None).await["required_gate"],
        "passed"
    );
    let path = HierarchyPath::parse(&assignment.path).expect("assignment path");
    let context =
        ContextDigest::parse(assignment.context_digest.clone()).expect("assignment context");
    let connection = service.store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT bundle_json FROM coordination_verification_runs",
            Vec::<Value>::new(),
        )
        .await
        .expect("verification row query");
    let original: VerificationBundle = serde_json::from_str(
        &rows
            .next()
            .await
            .expect("verification row")
            .expect("verification exists")
            .get::<String>(0)
            .expect("verification JSON"),
    )
    .expect("verification bundle");
    let role_before = service
        .store
        .role_projection_bytes()
        .await
        .expect("role events before wrong bindings");
    let git_events_before = table_count(&service.store, "coordination_git_events").await;

    for wrong in 0..7 {
        let mut bundle = original.clone();
        match wrong {
            0 => bundle.workspace_id = "wrong-workspace".into(),
            1 => bundle.path = "P02/I01/S01/C01/T99".into(),
            2 => bundle.generation += 1,
            3 => bundle.context_digest = "sha256:wrong-context".into(),
            4 => bundle.policy_blob = "wrong-policy-blob".into(),
            5 => bundle.policy_digest = "sha256:wrong-policy".into(),
            6 => bundle.repository_basis.base_commit = "wrong-git-basis".into(),
            _ => unreachable!("bounded wrong binding"),
        }
        bundle.bundle_digest = super::super::verification::verification_bundle_digest(&bundle)
            .expect("wrong bundle digest");
        connection
            .sql_execute(
                "UPDATE coordination_verification_runs
                 SET bundle_digest = ?, bundle_json = ?",
                vec![
                    Value::Text(bundle.bundle_digest.clone()),
                    Value::Text(serde_json::to_string(&bundle).expect("wrong bundle JSON")),
                ],
            )
            .await
            .expect("seed wrong verification binding");
        assert!(matches!(
            service
                .store
                .transition_assignment(
                    &workspace_id,
                    &path,
                    assignment.generation,
                    &context,
                    SubmissionOutcome::Completed,
                )
                .await,
            Err(LifecycleError::IncompleteVerificationGate)
        ));
    }

    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("role events after wrong bindings"),
        role_before
    );
    assert_eq!(
        table_count(&service.store, "coordination_git_events").await,
        git_events_before
    );
    assert_eq!(
        service
            .store
            .current_action_for_request(&workspace_id, &path, assignment.generation, &context,)
            .await
            .expect("assignment remains checked out")
            .0
            .state,
        StoredAssignmentState::CheckedOut
    );
}

#[tokio::test]
async fn zero_required_stage_advances_without_verification_evidence() {
    let policy = required_git_policy(&["required-ancestry"], &["worker"], &["implementation"]);
    let (repository, service, workspace_id, project) = submit_project_fixture(&policy).await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    let action = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("imported planning review action");
    assert_eq!(action.role, CoordinationRole::Reviewer);
    let assignment = service
        .checkout_action(action, &caller)
        .await
        .expect("imported planning review checkout");

    submit_outcome(&service, &assignment, SubmissionOutcome::Completed)
        .await
        .expect("zero-required completion");
    submit_outcome(&service, &assignment, SubmissionOutcome::Accepted)
        .await
        .expect("zero-required acceptance");

    assert_eq!(
        table_count(&service.store, "coordination_verification_runs").await,
        0
    );
    assert_eq!(
        service
            .store
            .lifecycle_status(&workspace_id, &project)
            .await
            .expect("planning-review status")
            .scope
            .expect("scoped status")
            .lifecycle_stage,
        LifecycleStageInput::Implementation
    );
}

#[tokio::test]
async fn blocked_and_returned_outcomes_do_not_require_verification_evidence() {
    let policy = required_git_policy(&["required-ancestry"], &["worker"], &["implementation"]);
    let (repository, service, _workspace_id, _project, assignment) =
        stale_submit_fixture_with_policy(&policy).await;

    submit_outcome(&service, &assignment, SubmissionOutcome::Blocked)
        .await
        .expect("ungated blocked outcome");
    submit_outcome(&service, &assignment, SubmissionOutcome::Returned)
        .await
        .expect("ungated returned outcome");

    assert_eq!(
        table_count(&service.store, "coordination_verification_runs").await,
        0
    );
    let retry = service
        .coordinator_next(
            Parameters(PathRequest {
                path: assignment.path.clone(),
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("returned assignment retry")
        .0;
    assert_eq!(retry.generation, assignment.generation + 1);
    assert_ne!(retry.context_digest, assignment.context_digest);
    assert_eq!(retry.state, AssignmentStateInput::CheckedOut);
}

#[tokio::test]
async fn reviewer_acceptance_requires_its_own_applicable_passed_bundle() {
    let policy = required_git_policy(
        &["required-ancestry"],
        &["worker", "reviewer"],
        &["implementation", "task_review"],
    );
    let (repository, service, workspace_id, project, worker_assignment) =
        stale_submit_fixture_with_policy(&policy).await;
    repository.commit_source_change();
    assert_eq!(
        verify_outcome(&service, &worker_assignment, None).await["required_gate"],
        "passed"
    );
    submit_outcome(&service, &worker_assignment, SubmissionOutcome::Completed)
        .await
        .expect("worker completion");

    let reviewer = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("review action");
    assert_eq!(reviewer.role, CoordinationRole::Reviewer);
    let reviewer_assignment = service
        .checkout_action(
            reviewer.clone(),
            &caller_workspace(&repository.canonical_path()).await,
        )
        .await
        .expect("review checkout");
    let reviewer_context =
        ContextDigest::parse(reviewer_assignment.context_digest.clone()).expect("context");
    let connection = service.store.database.connect().expect("connection");
    connection
        .sql_execute(
            "UPDATE coordination_action_projection SET state = 'completed' WHERE action_id = ?",
            vec![Value::Text(reviewer.action_id.clone())],
        )
        .await
        .expect("seed completed reviewer fixture");
    let role_before = service
        .store
        .role_projection_bytes()
        .await
        .expect("role events before direct acceptance");
    let git_events_before = table_count(&service.store, "coordination_git_events").await;
    assert!(matches!(
        service
            .store
            .transition_assignment(
                &workspace_id,
                &reviewer.target_path,
                reviewer.generation,
                &reviewer_context,
                SubmissionOutcome::Accepted,
            )
            .await,
        Err(LifecycleError::IncompleteVerificationGate)
    ));
    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("role events after direct acceptance"),
        role_before
    );
    assert_eq!(
        table_count(&service.store, "coordination_git_events").await,
        git_events_before
    );
    connection
        .sql_execute(
            "UPDATE coordination_action_projection SET state = 'checked_out' WHERE action_id = ?",
            vec![Value::Text(reviewer.action_id.clone())],
        )
        .await
        .expect("restore checked-out reviewer fixture");

    assert_eq!(
        verify_outcome(&service, &reviewer_assignment, None).await["required_gate"],
        "passed"
    );
    submit_outcome(&service, &reviewer_assignment, SubmissionOutcome::Completed)
        .await
        .expect("gated reviewer completion");
    let completed_reviewer = service
        .store
        .current_action_for_request(
            &workspace_id,
            &reviewer.target_path,
            reviewer.generation,
            &reviewer_context,
        )
        .await
        .expect("completed review action")
        .0;
    assert_eq!(completed_reviewer.state, StoredAssignmentState::Completed);
    submit_outcome(&service, &reviewer_assignment, SubmissionOutcome::Accepted)
        .await
        .expect("gated reviewer acceptance");
}

async fn accept_planning_actions(
    service: &CoordinationService,
    workspace_id: &WorkspaceId,
    project: &HierarchyPath,
    caller: &CallerWorkspace,
) {
    let action = service
        .store
        .next_action(workspace_id, project)
        .await
        .expect("initial imported planning review");
    assert_eq!(action.role, CoordinationRole::Reviewer);
    assert_eq!(action.stage, LifecycleStage::PlanningReview);
    let assignment = service
        .checkout_action(action, caller)
        .await
        .expect("planning review checkout");
    let verification = service
        .coordinator_verify(
            Parameters(VerifyRequest {
                path: assignment.path.clone(),
                generation: assignment.generation,
                context_digest: assignment.context_digest.clone(),
                check_ids: None,
                format: Some(ReadFormat::Json),
            }),
            caller_metadata(caller.worktree_root()),
        )
        .await
        .expect("not-applicable verification output");
    assert_eq!(
        verification
            .structured_content
            .expect("structured verification")["required_gate"],
        "not_applicable"
    );
    submit_outcome(service, &assignment, SubmissionOutcome::Completed)
        .await
        .expect("planning review completion");
    submit_outcome(service, &assignment, SubmissionOutcome::Accepted)
        .await
        .expect("planning review acceptance");
    assert_eq!(
        table_count(&service.store, "coordination_verification_runs").await,
        0,
        "stages without required checks must advance without persisted gate evidence"
    );
}

async fn publish_duplicate_snapshot(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    project: &HierarchyPath,
) {
    let snapshot = store
        .latest_snapshot(workspace_id, project)
        .await
        .expect("current snapshot");
    let revisions = snapshot
        .revisions()
        .iter()
        .map(|(_, revision)| revision.clone())
        .collect::<Vec<_>>();
    let cursor = store
        .core_workspace_cursor(workspace_id)
        .await
        .expect("core cursor");
    store
        .execute(&NormalizedCommand::PublishSnapshot(
            NormalizedPublishSnapshot::new(
                CommandId::generate(),
                workspace_id.clone(),
                cursor,
                project.clone(),
                revisions,
            )
            .expect("new snapshot command"),
        ))
        .await
        .expect("new snapshot");
}

async fn revise_document_and_publish_snapshot(
    service: &CoordinationService,
    caller: &CallerWorkspace,
    workspace_id: &WorkspaceId,
    project: &HierarchyPath,
    path: &str,
    objective: &str,
) -> String {
    let revisions =
        prepare_revised_document_snapshot(service, caller, workspace_id, project, path, objective)
            .await;
    service
        .publish(
            CoordinatorPublishRequest {
                command: CoordinatorPublishOperation::PlanningSnapshot {
                    path: project.to_string(),
                    revisions,
                },
            },
            caller,
        )
        .await
        .expect("publish reconciled snapshot");
    service
        .store
        .latest_snapshot(workspace_id, project)
        .await
        .expect("replacement planning snapshot")
        .snapshot_id()
        .to_string()
}

async fn create_task_and_publish_snapshot(
    service: &CoordinationService,
    caller: &CallerWorkspace,
    workspace_id: &WorkspaceId,
    project: &HierarchyPath,
    path: &str,
    title: &str,
    creation: CoordinatorCreationContext,
) -> String {
    create_task_revision(service, caller, path, title, creation).await;
    let prior = service
        .store
        .latest_snapshot(workspace_id, project)
        .await
        .expect("prior planning snapshot");
    let mut revisions = prior
        .revisions()
        .iter()
        .map(|(_, revision)| revision.clone())
        .collect::<Vec<_>>();
    revisions.push(RevisionPath::parse(&format!("{path}/V01")).expect("new task revision"));
    revisions.sort();
    service
        .publish(
            CoordinatorPublishRequest {
                command: CoordinatorPublishOperation::PlanningSnapshot {
                    path: project.to_string(),
                    revisions: revisions.iter().map(ToString::to_string).collect(),
                },
            },
            caller,
        )
        .await
        .expect("publish snapshot with new task");
    service
        .store
        .latest_snapshot(workspace_id, project)
        .await
        .expect("snapshot with new task")
        .snapshot_id()
        .to_string()
}

async fn create_task_revision(
    service: &CoordinationService,
    caller: &CallerWorkspace,
    path: &str,
    title: &str,
    creation: CoordinatorCreationContext,
) {
    let path = HierarchyPath::parse(path).expect("canonical task path");
    let created = service
        .coordinator_create(
            Parameters(CoordinatorCreateRequest {
                parent: path.parent().map(|parent| parent.to_string()),
                title: title.to_owned(),
                expected_workspace_cursor: creation.expected_workspace_cursor,
                authorization: Some(creation.authorization),
            }),
            CallerMetadata::for_worktree(Path::new(caller.observation().worktree_root().as_str())),
        )
        .await
        .expect("canonical task creation")
        .0;
    assert_eq!(created.path, path.to_string());
    let boundary = CoordinationCommandBoundary::new(service.store.clone());
    boundary
        .edit(
            caller.workspace_key(),
            CoordinatorEditRequest {
                path: path.to_string(),
                expected_generation: 0,
                document_operations: vec![DocumentEditInput::Insert {
                    parent_section_id: None,
                    ordinal: 1,
                    heading: "Objective".into(),
                    body: "Implement the newly planned task.".into(),
                    section_kind: SectionKindInput::Objective,
                }],
                dependency_operations: Vec::new(),
            },
        )
        .await
        .expect("author task");
    boundary
        .publish_revision(
            caller.workspace_key(),
            PublishDocumentRevision::new(path.to_string(), 1),
        )
        .await
        .expect("publish task revision");
}

async fn active_action_identifier(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    path: &str,
    action_kind: &str,
) -> String {
    let connection = store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT action_id FROM coordination_action_projection
             WHERE workspace_id = ? AND target_path = ? AND action_kind = ?
               AND invalidated_sequence IS NULL
             ORDER BY generation DESC LIMIT 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(path.to_owned()),
                Value::Text(action_kind.to_owned()),
            ],
        )
        .await
        .expect("active action identifier query");
    rows.next()
        .await
        .expect("active action identifier row")
        .expect("active action identifier exists")
        .get::<String>(0)
        .expect("active action identifier")
}

async fn active_action(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    path: &str,
    action_kind: &str,
) -> (u64, String, Option<String>) {
    let connection = store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT generation, state, planning_snapshot_id
             FROM coordination_action_projection
             WHERE workspace_id = ? AND target_path = ? AND action_kind = ?
               AND invalidated_sequence IS NULL
             ORDER BY generation DESC LIMIT 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(path.to_owned()),
                Value::Text(action_kind.to_owned()),
            ],
        )
        .await
        .expect("active action query");
    let row = rows
        .next()
        .await
        .expect("active action row")
        .expect("active action exists");
    (
        u64::try_from(row.get::<i64>(0).expect("generation")).expect("nonnegative generation"),
        row.get::<String>(1).expect("state"),
        row.get::<Option<String>>(2).expect("snapshot"),
    )
}

async fn accept_current_planning_review(
    service: &CoordinationService,
    workspace_id: &WorkspaceId,
    project: &HierarchyPath,
    caller: &CallerWorkspace,
) {
    let review = service
        .store
        .next_action(workspace_id, project)
        .await
        .expect("planning review");
    assert_eq!(review.stage, LifecycleStage::PlanningReview);
    let assignment = service
        .checkout_action(review, caller)
        .await
        .expect("planning review checkout");
    submit_outcome(service, &assignment, SubmissionOutcome::Completed)
        .await
        .expect("planning review completion");
    submit_outcome(service, &assignment, SubmissionOutcome::Accepted)
        .await
        .expect("planning review acceptance");
}

async fn protected_evidence_bytes(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
) -> Vec<u8> {
    let connection = store.database.connect().expect("connection");
    let mut evidence = Vec::new();
    for (tag, query) in [
        (
            "findings",
            "SELECT json_array(
                finding_id, snapshot_id, revision_id, section_id, assignment_id,
                severity, summary, detail, disposition, recorded_sequence,
                invalidated_sequence
             ) FROM coordination_findings
             WHERE workspace_id = ? ORDER BY finding_id",
        ),
        (
            "git_spans",
            "SELECT json_array(
                git_span_id, git_basis_id, assignment_id, target_path, head_commit
             ) FROM coordination_git_spans
             WHERE workspace_id = ? ORDER BY git_span_id",
        ),
        (
            "git_commits",
            "SELECT json_array(
                span.git_span_id, span_commit.ordinal, span_commit.commit_id,
                span_commit.tree_id, span_commit.parents_json,
                span_commit.changed_paths_json
             ) FROM coordination_git_spans span
             JOIN coordination_git_span_commits span_commit
               ON span_commit.git_span_id = span.git_span_id
             WHERE span.workspace_id = ?
             ORDER BY span.git_span_id, span_commit.ordinal",
        ),
    ] {
        let mut rows = connection
            .sql_query(query, vec![Value::Text(workspace_id.to_string())])
            .await
            .expect("protected evidence query");
        while let Some(row) = rows.next().await.expect("protected evidence row") {
            evidence.push((tag, row.get::<String>(0).expect("protected evidence")));
        }
    }
    serde_json::to_vec(&evidence).expect("protected evidence serialization")
}

async fn action_dependencies(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    path: &str,
) -> Vec<String> {
    let connection = store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT dependency_path
             FROM coordination_action_dependencies
             WHERE action_id = (
                SELECT action_id FROM coordination_action_projection
                WHERE workspace_id = ? AND target_path = ?
                  AND invalidated_sequence IS NULL
                ORDER BY generation DESC LIMIT 1
             )
             ORDER BY dependency_path",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(path.to_owned()),
            ],
        )
        .await
        .expect("action dependency query");
    let mut dependencies = Vec::new();
    while let Some(row) = rows.next().await.expect("action dependency row") {
        dependencies.push(row.get::<String>(0).expect("dependency path"));
    }
    dependencies
}

async fn record_planning_finding(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    project: &HierarchyPath,
    target: &str,
) -> String {
    let snapshot = store
        .latest_snapshot(workspace_id, project)
        .await
        .expect("planning snapshot for finding");
    let revision = snapshot
        .revisions()
        .iter()
        .find_map(|(path, revision)| (path.to_string() == target).then_some(revision.clone()))
        .expect("target revision for finding");
    let connection = store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT section.section_id
             FROM coordination_document_revisions revision
             JOIN coordination_revision_sections section
               ON section.revision_id = revision.revision_id
             WHERE revision.workspace_id = ? AND revision.revision_path = ?
               AND section.archived = 0
             ORDER BY section.ordinal, section.section_id LIMIT 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(revision.to_string()),
            ],
        )
        .await
        .expect("finding section query");
    let section_id = SectionId::parse(
        rows.next()
            .await
            .expect("finding section row")
            .expect("finding section exists")
            .get::<String>(0)
            .expect("finding section"),
    )
    .expect("finding section identity");
    let cursor = store
        .core_workspace_cursor(workspace_id)
        .await
        .expect("finding cursor");
    store
        .execute(&NormalizedCommand::RecordFinding(
            NormalizedRecordFinding::new(
                CommandId::generate(),
                workspace_id.clone(),
                cursor,
                snapshot.snapshot_id().clone(),
                revision,
                section_id.clone(),
                FindingSeverity::Medium,
                Title::normalize("Candidate isolation finding").expect("finding summary"),
                Body::normalize("Must survive an unaccepted planning candidate.")
                    .expect("finding detail"),
            ),
        ))
        .await
        .expect("record planning finding");
    let connection = store.database.connect().expect("finding read connection");
    let mut rows = connection
        .sql_query(
            "SELECT finding_id FROM coordination_findings
             WHERE workspace_id = ? AND section_id = ?
             ORDER BY recorded_sequence DESC LIMIT 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(section_id.to_string()),
            ],
        )
        .await
        .expect("recorded finding query");
    rows.next()
        .await
        .expect("recorded finding row")
        .expect("recorded finding exists")
        .get::<String>(0)
        .expect("recorded finding identity")
}

async fn finding_is_current(store: &CoordinationStore, finding_id: &str) -> bool {
    let connection = store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT invalidated_sequence IS NULL FROM coordination_findings
             WHERE finding_id = ? LIMIT 1",
            vec![Value::Text(finding_id.to_owned())],
        )
        .await
        .expect("finding state query");
    rows.next()
        .await
        .expect("finding state row")
        .expect("finding exists")
        .get::<i64>(0)
        .expect("finding state")
        != 0
}

async fn accepted_action_ids(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    path: &str,
) -> Vec<String> {
    let connection = store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT action_id FROM coordination_action_projection
             WHERE workspace_id = ? AND target_path = ? AND state = 'accepted'
               AND invalidated_sequence IS NULL
             ORDER BY action_kind, action_id",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(path.to_owned()),
            ],
        )
        .await
        .expect("accepted actions query");
    let mut ids = Vec::new();
    while let Some(row) = rows.next().await.expect("accepted action row") {
        ids.push(row.get::<String>(0).expect("accepted action id"));
    }
    ids
}

async fn action_is_invalidated(store: &CoordinationStore, action_id: &str) -> bool {
    let connection = store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT invalidated_sequence IS NOT NULL FROM coordination_action_projection
             WHERE action_id = ? LIMIT 1",
            vec![Value::Text(action_id.to_owned())],
        )
        .await
        .expect("invalidated action query");
    rows.next()
        .await
        .expect("invalidated action row")
        .expect("invalidated action exists")
        .get::<i64>(0)
        .expect("invalidation flag")
        != 0
}

struct SnapshotReplacement<'a> {
    entity_path: &'a str,
    prior_revision_path: &'a str,
    replacement_revision_path: &'a str,
    replacement_objective: &'a str,
}

async fn assert_unaccepted_snapshots_preserve_frozen_prompt(
    service: &CoordinationService,
    workspace_id: &WorkspaceId,
    project: &HierarchyPath,
    assignment: &AssignmentView,
    prompt: &PromptEnvelope,
    snapshot_id: &str,
) {
    let sibling_snapshot_id = publish_changed_selection_snapshot(
        &service.store,
        workspace_id,
        project,
        snapshot_id,
        SnapshotReplacement {
            entity_path: "P02/I01/S01/C01/T03",
            prior_revision_path: "P02/I01/S01/C01/T03/V01",
            replacement_revision_path: "P02/I01/S01/C01/T03/V02",
            replacement_objective: "Changed unrelated sibling objective.",
        },
    )
    .await;
    let still_valid = service
        .worker_prompt(
            Parameters(PromptRequest {
                path: assignment.path.clone(),
                format: Some(ReadFormat::Json),
            }),
            caller_metadata(Path::new(&assignment.repository.worktree_root)),
        )
        .await
        .expect("unrelated sibling revision must not invalidate the frozen prompt")
        .structured_content
        .expect("structured prompt");
    assert_eq!(
        serde_json::from_value::<PromptEnvelope>(still_valid).expect("current prompt"),
        *prompt
    );

    publish_changed_selection_snapshot(
        &service.store,
        workspace_id,
        project,
        &sibling_snapshot_id,
        SnapshotReplacement {
            entity_path: "P02/I01/S01/C01/T01",
            prior_revision_path: "P02/I01/S01/C01/T01/V01",
            replacement_revision_path: "P02/I01/S01/C01/T01/V02",
            replacement_objective: "Changed direct dependency objective.",
        },
    )
    .await;
    let unchanged = service
        .worker_prompt(
            Parameters(PromptRequest {
                path: assignment.path.clone(),
                format: Some(ReadFormat::Json),
            }),
            caller_metadata(Path::new(&assignment.repository.worktree_root)),
        )
        .await
        .expect("unaccepted dependency revision must preserve the frozen prompt")
        .structured_content
        .expect("structured prompt");
    assert_eq!(
        serde_json::from_value::<PromptEnvelope>(unchanged).expect("current prompt"),
        *prompt
    );
}

async fn publish_changed_selection_snapshot(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    project: &HierarchyPath,
    prior_snapshot_id: &str,
    replacement: SnapshotReplacement<'_>,
) -> String {
    let revision_id = super::super::domain::DocumentRevisionId::generate().to_string();
    let snapshot_id = super::super::domain::PlanningSnapshotId::generate().to_string();
    let revision_digest = super::super::sha256::digest_hex(
        format!(
            "changed revision:{}:{}",
            replacement.entity_path, replacement.replacement_revision_path
        )
        .as_bytes(),
    );
    let snapshot_digest = super::super::sha256::digest_hex(
        format!(
            "changed snapshot:{prior_snapshot_id}:{}",
            replacement.replacement_revision_path
        )
        .as_bytes(),
    );
    let connection = store.database.connect().expect("connection");
    connection
        .sql_execute(
            "INSERT INTO coordination_document_revisions (
                revision_id, workspace_id, document_id, revision_number, revision_path,
                entity_path, title, content_digest, published_sequence
             )
             SELECT ?, workspace_id, document_id, 2, ?, entity_path, title, ?, 10000
             FROM coordination_document_revisions
             WHERE workspace_id = ? AND revision_path = ?",
            vec![
                Value::Text(revision_id.clone()),
                Value::Text(replacement.replacement_revision_path.to_owned()),
                Value::Text(revision_digest),
                Value::Text(workspace_id.to_string()),
                Value::Text(replacement.prior_revision_path.to_owned()),
            ],
        )
        .await
        .expect("changed selected revision");
    connection
        .sql_execute(
            "INSERT INTO coordination_revision_sections (
                revision_id, section_id, parent_section_id, ordinal, heading, body,
                section_kind, archived
             )
             SELECT ?, section_id, parent_section_id, ordinal, heading,
                    CASE WHEN section_kind = 'objective' THEN ?
                         ELSE body END,
                    section_kind, archived
             FROM coordination_revision_sections
             WHERE revision_id = (
                SELECT revision_id FROM coordination_document_revisions
                WHERE workspace_id = ? AND revision_path = ?
             )",
            vec![
                Value::Text(revision_id.clone()),
                Value::Text(replacement.replacement_objective.to_owned()),
                Value::Text(workspace_id.to_string()),
                Value::Text(replacement.prior_revision_path.to_owned()),
            ],
        )
        .await
        .expect("changed selected sections");
    connection
        .sql_execute(
            "INSERT INTO coordination_planning_snapshots (
                snapshot_id, workspace_id, scope_path, content_digest, published_sequence
             )
             SELECT ?, ?, ?, ?, COALESCE(MAX(published_sequence), 0) + 1
             FROM coordination_planning_snapshots",
            vec![
                Value::Text(snapshot_id.clone()),
                Value::Text(workspace_id.to_string()),
                Value::Text(project.to_string()),
                Value::Text(snapshot_digest),
            ],
        )
        .await
        .expect("changed dependency snapshot");
    connection
        .sql_execute(
            "INSERT INTO coordination_snapshot_revisions (snapshot_id, revision_id, entity_path)
             SELECT ?, CASE WHEN entity_path = ? THEN ? ELSE revision_id END, entity_path
             FROM coordination_snapshot_revisions WHERE snapshot_id = ?",
            vec![
                Value::Text(snapshot_id.clone()),
                Value::Text(replacement.entity_path.to_owned()),
                Value::Text(revision_id),
                Value::Text(prior_snapshot_id.to_owned()),
            ],
        )
        .await
        .expect("changed snapshot selections");
    snapshot_id
}

async fn verify_outcome(
    service: &CoordinationService,
    assignment: &AssignmentView,
    check_ids: Option<Vec<String>>,
) -> serde_json::Value {
    service
        .coordinator_verify(
            Parameters(VerifyRequest {
                path: assignment.path.clone(),
                generation: assignment.generation,
                context_digest: assignment.context_digest.clone(),
                check_ids,
                format: Some(ReadFormat::Json),
            }),
            caller_metadata(Path::new(&assignment.repository.worktree_root)),
        )
        .await
        .expect("verification")
        .structured_content
        .expect("structured verification")
}

fn assert_required_gate_error(result: Result<OperationResult, ToolError>) {
    let error = result.expect_err("ungated terminal outcome was submitted");
    match error {
        ToolError::Domain(failure) => assert_eq!(
            failure.message,
            "assignment has no complete passing required verification gate"
        ),
        ToolError::Authority(failure) => {
            panic!("unexpected authority error: {}", failure.failure.message)
        }
        ToolError::Protocol(error) => panic!("unexpected protocol error: {error}"),
    }
}

fn independent_task_entries() -> Vec<(String, Vec<u8>)> {
    let mut entries = bootstrap_entries();
    entries.push((
        "tasks/P02-I01-S01-C01-T02-second.md".into(),
        b"# P02/I01/S01/C01/T02 Second\n\n## 01. Objective\n\nComplete the second task.\n".to_vec(),
    ));
    entries
}

fn three_independent_task_entries() -> Vec<(String, Vec<u8>)> {
    let mut entries = independent_task_entries();
    entries.push((
        "tasks/P02-I01-S01-C01-T03-third.md".into(),
        b"# P02/I01/S01/C01/T03 Third\n\n## 01. Objective\n\nComplete the third task.\n".to_vec(),
    ));
    entries
}

fn dependency_prompt_entries() -> Vec<(String, Vec<u8>)> {
    [
        (
            "P02-coordination-plane-directive.md",
            "# P02 Coordination Plane\n\n## 01. Objective\n\nProject objective.\n",
        ),
        (
            "initiatives/P02-I01-path-driven.md",
            "# P02/I01 Path Driven\n\n## 01. Objective\n\nInitiative objective.\n",
        ),
        (
            "sequences/P02-I01-S01-replacement.md",
            "# P02/I01/S01 Replacement\n\n## 01. Objective\n\nSequence objective.\n\n## 02. Dependencies\n\nT03 -> T01 -> T02\n",
        ),
        (
            "cycles/P02-I01-S01-C01-replacement.md",
            "# P02/I01/S01/C01 Replacement\n\n## 01. Objective\n\nCycle objective.\n",
        ),
        (
            "tasks/P02-I01-S01-C01-T01-direct-dependency.md",
            concat!(
                "# P02/I01/S01/C01/T01 Direct Dependency\n\n",
                "## 01. Objective\n\nDirect dependency objective.\n\n",
                "## 02. Constraints\n\nDirect dependency constraint.\n\n",
                "## 03. Acceptance\n\nDirect dependency acceptance.\n\n",
                "## 04. Return Contract\n\nDirect dependency return.\n\n",
                "## 05. Dependencies\n\nT03 -> T01 TRANSITIVE_DEPENDENCY\n",
            ),
        ),
        (
            "tasks/P02-I01-S01-C01-T02-target.md",
            concat!(
                "# P02/I01/S01/C01/T02 Target\n\n",
                "## 01. Objective\n\nTarget objective.\n\n",
                "## 02. Acceptance\n\nTarget acceptance.\n",
            ),
        ),
        (
            "tasks/P02-I01-S01-C01-T03-unrelated.md",
            "# P02/I01/S01/C01/T03 Unrelated\n\n## 01. Objective\n\nUNRELATED_SIBLING\n",
        ),
    ]
    .into_iter()
    .map(|(path, body)| (path.into(), body.as_bytes().to_vec()))
    .collect()
}

fn planning_review_prompt_entries() -> Vec<(String, Vec<u8>)> {
    [
        (
            "P02-coordination-plane-directive.md",
            concat!(
                "# P02 Coordination Plane\n\n",
                "## 01. Purpose\n\nProject purpose.\n\n",
                "## 02. Design\n\nPLANNING_NARRATIVE\n\n",
                "## 03. Acceptance\n\nProject acceptance.\n",
            ),
        ),
        (
            "initiatives/P02-I01-path-driven.md",
            "# P02/I01 Path Driven\n\n## 01. Objective\n\nInitiative objective.\n",
        ),
        (
            "sequences/P02-I01-S01-replacement.md",
            "# P02/I01/S01 Replacement\n\n## 01. Objective\n\nSequence objective.\n",
        ),
        (
            "cycles/P02-I01-S01-C01-replacement.md",
            "# P02/I01/S01/C01 Replacement\n\n## 01. Objective\n\nCycle objective.\n",
        ),
        (
            "tasks/P02-I01-S01-C01-T01-implementation.md",
            "# P02/I01/S01/C01/T01 Implementation\n\n## 01. Objective\n\nTask objective.\n",
        ),
    ]
    .into_iter()
    .map(|(path, body)| (path.into(), body.as_bytes().to_vec()))
    .collect()
}

fn assert_direct_dependency_prompt(prompt: &PromptEnvelope) {
    assert_eq!(
        prompt.dependencies,
        ["P02/I01/S01/C01/T01 @ P02/I01/S01/C01/T01/V01"]
    );
    let direct_sections = prompt
        .relevant_sections
        .iter()
        .filter(|section| section.document_path == "P02/I01/S01/C01/T01")
        .collect::<Vec<_>>();
    assert_eq!(
        direct_sections
            .iter()
            .map(|section| section.revision_path.as_str())
            .collect::<BTreeSet<_>>(),
        BTreeSet::from(["P02/I01/S01/C01/T01/V01"])
    );
    assert_eq!(
        direct_sections
            .iter()
            .map(|section| section.kind)
            .collect::<Vec<_>>(),
        [
            SectionKindInput::Objective,
            SectionKindInput::Constraint,
            SectionKindInput::Acceptance,
            SectionKindInput::ReturnContract,
        ]
    );
    let serialized = serde_json::to_string(prompt).expect("serialized prompt");
    assert!(!serialized.contains("UNRELATED_SIBLING"));
    assert!(!serialized.contains("TRANSITIVE_DEPENDENCY"));
    assert!(!serialized.contains("T03"));
}
