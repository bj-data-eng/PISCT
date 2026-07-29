use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use super::{
    bootstrap::{BootstrapPacket, NormalizedBootstrapImport},
    check_policy::{CheckPolicy, CheckProvider, load_accepted_policy},
    domain::{
        AssignmentId, AuthoredCreateWorkspace, AuthoredRegisterProject, CanonicalRepositoryRoot,
        CommandId, ContextDigest, CoordinationRole, GitObjectId, LifecycleStage, NormalizedCommand,
        WorkspaceId, WorkspaceProvenanceKey,
    },
    lifecycle::{
        FrozenAssignmentContext, LifecycleError, StoredActionKind,
        assignment_authority_context_digest, dependency_edges_from_body,
    },
    mcp::CoordinationService,
    path::HierarchyPath,
    role::{LifecycleStageInput, RepositoryBasisView, StatusView, SubmissionOutcome},
    store::CoordinationStore,
    tool_registry::ToolName,
    verification::mapped_process,
};

#[test]
fn role_router_exposes_only_the_final_inventory() {
    let expected = [
        "admin_correct",
        "admin_import",
        "admin_purge",
        "commit_validate",
        "coordinator_create",
        "coordinator_edit",
        "coordinator_generate",
        "coordinator_next",
        "coordinator_prompt",
        "coordinator_publish",
        "coordinator_start",
        "coordinator_status",
        "coordinator_submit",
        "coordinator_verify",
        "dashboard_open",
        "document_read",
        "document_search",
        "git_evidence",
        "reviewer_prompt",
        "reviewer_verify",
        "tool_help",
        "worker_prompt",
        "worker_verify",
    ]
    .into_iter()
    .collect::<BTreeSet<_>>();

    assert_eq!(
        ToolName::ALL
            .iter()
            .map(|name| name.as_str())
            .collect::<BTreeSet<_>>(),
        expected
    );
    assert_eq!(
        CoordinationService::declared_tool_names()
            .into_iter()
            .collect::<BTreeSet<_>>(),
        expected
    );
}

#[test]
fn p04_c01_t06_role_inventory_grants_the_canonical_create_operation() {
    let expected = BTreeSet::from([
        "admin_correct",
        "admin_import",
        "admin_purge",
        "commit_validate",
        "coordinator_create",
        "coordinator_edit",
        "coordinator_generate",
        "coordinator_next",
        "coordinator_prompt",
        "coordinator_publish",
        "coordinator_start",
        "coordinator_status",
        "coordinator_submit",
        "coordinator_verify",
        "dashboard_open",
        "document_read",
        "document_search",
        "git_evidence",
        "reviewer_prompt",
        "reviewer_verify",
        "tool_help",
        "worker_prompt",
        "worker_verify",
    ]);

    assert_eq!(
        ToolName::ALL
            .iter()
            .map(|name| name.as_str())
            .collect::<BTreeSet<_>>(),
        expected
    );
    assert_eq!(
        CoordinationService::declared_tool_names()
            .into_iter()
            .collect::<BTreeSet<_>>(),
        expected
    );
}

fn status_stage(status: &StatusView) -> LifecycleStageInput {
    status
        .scope
        .as_ref()
        .expect("scoped lifecycle status")
        .lifecycle_stage
}

#[test]
fn committed_sequence_dependencies_are_parser_exact() {
    let body = include_str!(
        "../../plans/P02-coordination-plane/sequences/P02-I01-S01-coordination-plane-replacement.md"
    );
    let tasks = (1..=7)
        .map(|index| {
            HierarchyPath::parse(&format!("P02/I01/S01/C01/T{index:02}")).expect("canonical task")
        })
        .collect::<Vec<_>>();
    let task = |index: usize| tasks[index - 1].clone();

    assert_eq!(
        dependency_edges_from_body(body, &tasks),
        BTreeSet::from([
            (task(2), task(1)),
            (task(3), task(2)),
            (task(4), task(2)),
            (task(5), task(3)),
            (task(6), task(4)),
            (task(6), task(5)),
            (task(7), task(6)),
        ])
    );
}

#[test]
fn check_policy_denies_unknown_fields_and_duplicate_ids() {
    let unknown = br#"{
        "schema": 1,
        "checks": [],
        "command": "cargo test"
    }"#;
    CheckPolicy::parse(unknown).expect_err("unknown top-level field");

    let duplicate = br#"{
        "schema": 1,
        "checks": [
            {
                "id": "test",
                "provider": {
                    "kind": "git_integrity",
                    "operation": "ancestry"
                },
                "roles": ["worker"],
                "stages": ["implementation"],
                "disposition": "required",
                "working_directory": {"kind": "repository_root"},
                "timeout_ms": 1000,
                "output_limit_bytes": 1024
            },
            {
                "id": "test",
                "provider": {
                    "kind": "git_integrity",
                    "operation": "ancestry"
                },
                "roles": ["worker"],
                "stages": ["implementation"],
                "disposition": "required",
                "working_directory": {"kind": "repository_root"},
                "timeout_ms": 1000,
                "output_limit_bytes": 1024
            }
        ]
    }"#;
    CheckPolicy::parse(duplicate).expect_err("duplicate check ID");
}

fn cargo_policy_with_lint_levels(
    operation: &str,
    deny_warnings: bool,
    disposition: &str,
    lint_levels: serde_json::Value,
) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "schema": 1,
        "checks": [{
            "id": "lint",
            "provider": {
                "kind": "cargo",
                "operation": operation,
                "target": {"kind": "all_targets"},
                "profile": "dev",
                "offline": true,
                "locked": true,
                "deny_warnings": deny_warnings,
                "forbid_unsafe": false,
                "lint_levels": lint_levels
            },
            "roles": ["reviewer"],
            "stages": ["initiative_sprawl_review"],
            "disposition": disposition,
            "working_directory": {"kind": "repository_root"},
            "timeout_ms": 1000,
            "output_limit_bytes": 1024
        }]
    }))
    .expect("lint policy fixture")
}

#[test]
fn check_policy_validates_typed_clippy_levels() {
    let valid = cargo_policy_with_lint_levels(
        "clippy",
        false,
        "advisory",
        serde_json::json!([
            {"lint": "warnings", "level": "allow"},
            {"lint": "clippy::pedantic", "level": "warn"}
        ]),
    );
    CheckPolicy::parse(&valid).expect("valid typed Clippy levels");

    for invalid in [
        cargo_policy_with_lint_levels(
            "test",
            false,
            "advisory",
            serde_json::json!([{"lint": "clippy::pedantic", "level": "warn"}]),
        ),
        cargo_policy_with_lint_levels(
            "clippy",
            false,
            "advisory",
            serde_json::json!([
                {"lint": "clippy::pedantic", "level": "warn"},
                {"lint": "clippy::pedantic", "level": "allow"}
            ]),
        ),
        cargo_policy_with_lint_levels(
            "clippy",
            true,
            "advisory",
            serde_json::json!([{"lint": "warnings", "level": "allow"}]),
        ),
        cargo_policy_with_lint_levels(
            "clippy",
            false,
            "advisory",
            serde_json::json!([{"lint": "-Dwarnings", "level": "warn"}]),
        ),
        cargo_policy_with_lint_levels(
            "clippy",
            false,
            "required",
            serde_json::json!([{"lint": "clippy::pedantic", "level": "warn"}]),
        ),
        cargo_policy_with_lint_levels(
            "clippy",
            false,
            "advisory",
            serde_json::json!([{"lint": "clippy::pedantic", "level": "deny"}]),
        ),
        cargo_policy_with_lint_levels(
            "clippy",
            false,
            "advisory",
            serde_json::json!([{"lint": "clippy::pedantic::nested", "level": "warn"}]),
        ),
    ] {
        CheckPolicy::parse(&invalid).expect_err("invalid Clippy levels");
    }
}

#[tokio::test]
async fn accepted_tree_policy_is_immune_to_worktree_edits() {
    let repository = PolicyRepository::new();
    let policy = include_bytes!("../../.surgeist/checks.json");
    repository.write_policy(policy);
    repository.commit("accepted policy");
    let head = repository.head();

    let accepted = load_accepted_policy(repository.path(), head.clone())
        .await
        .expect("accepted policy");
    repository.write_policy(br#"{"schema":1,"checks":[]}"#);
    let after_edit = load_accepted_policy(repository.path(), head)
        .await
        .expect("accepted policy after worktree edit");

    assert_eq!(accepted.blob_id(), after_edit.blob_id());
    assert_eq!(accepted.digest(), after_edit.digest());
    assert_eq!(accepted.policy(), after_edit.policy());
}

#[cfg(unix)]
#[test]
fn every_process_provider_maps_to_fixed_non_shell_arguments() {
    use std::os::unix::fs::PermissionsExt;

    let policy = CheckPolicy::parse(include_bytes!("../../.surgeist/checks.json"))
        .expect("repository check policy");
    let repository = PolicyRepository::new();
    repository.write_policy(include_bytes!("../../.surgeist/checks.json"));
    fs::create_dir_all(repository.path().join("checks")).expect("checks directory");
    for (path, bytes) in [
        (
            "checks/node-tests",
            include_bytes!("../../checks/node-tests").as_slice(),
        ),
        (
            "checks/plugin-validation",
            include_bytes!("../../checks/plugin-validation").as_slice(),
        ),
    ] {
        let path = repository.path().join(path);
        fs::write(&path, bytes).expect("repository task");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755))
            .expect("repository task mode");
    }
    git(repository.path(), &["add", "--", "."]);
    git(repository.path(), &["commit", "-m", "accepted checks"]);
    let head = repository.head();
    let mut commands = BTreeMap::new();
    for check in policy.checks() {
        if matches!(check.provider(), CheckProvider::GeneratedPlans { .. }) {
            continue;
        }
        let invocation = mapped_process(check.provider(), repository.path(), head.as_str())
            .expect("fixed provider mapping");
        assert!(!matches!(
            invocation.executable.as_str(),
            "sh" | "bash" | "zsh" | "/bin/sh" | "/bin/bash" | "/bin/zsh"
        ));
        commands.insert(check.id(), invocation);
    }
    assert_eq!(
        commands["rust-format"].arguments,
        ["fmt", "--all", "--", "--check"]
    );
    assert_eq!(
        commands["rust-clippy-required"].arguments,
        [
            "clippy",
            "--offline",
            "--locked",
            "--all-targets",
            "--",
            "-F",
            "unsafe-code",
            "-D",
            "warnings"
        ]
    );
    assert_eq!(
        commands["rust-clippy-advisory"].arguments,
        [
            "clippy",
            "--offline",
            "--locked",
            "--all-targets",
            "--",
            "-A",
            "warnings",
            "-W",
            "clippy::pedantic",
            "-W",
            "clippy::nursery"
        ]
    );
    assert_eq!(
        commands["rust-test-all-targets"].arguments,
        ["test", "--offline", "--locked", "--all-targets"]
    );
    assert_eq!(
        commands["release-mcp-build"].arguments,
        [
            "build",
            "--offline",
            "--locked",
            "--bin",
            "surgeist-agent-mcp",
            "--release"
        ]
    );
    assert_eq!(
        commands["git-integrity"].arguments,
        ["fsck", "--no-dangling"]
    );
    assert_eq!(
        commands["node-tests"].executable,
        repository
            .path()
            .join("checks/node-tests")
            .to_string_lossy()
    );
    assert!(commands["node-tests"].arguments.is_empty());
    assert_eq!(
        commands["plugin-validation"].executable,
        repository
            .path()
            .join("checks/plugin-validation")
            .to_string_lossy()
    );
    assert!(commands["plugin-validation"].arguments.is_empty());
}

#[tokio::test]
async fn role_lifecycle_rebuild_selects_the_same_action() {
    let store = CoordinationStore::open_memory()
        .await
        .expect("coordination store");
    let workspace_id = WorkspaceId::generate();
    store
        .execute(&NormalizedCommand::CreateWorkspace(
            AuthoredCreateWorkspace::for_test_repository(
                &CommandId::generate(),
                &workspace_id,
                "Role replay",
                "role-replay",
                "/tmp/p02-role-replay",
            )
            .normalize()
            .expect("workspace command"),
        ))
        .await
        .expect("workspace");
    store
        .execute(&NormalizedCommand::RegisterProject(
            AuthoredRegisterProject {
                command_id: CommandId::generate().to_string(),
                workspace_id: workspace_id.to_string(),
                expected_workspace_sequence: 1,
                path: "P02".into(),
                title: "Coordination Plane".into(),
                repository_root: "/tmp/p02-role-replay".into(),
            }
            .normalize()
            .expect("project command"),
        ))
        .await
        .expect("project");
    let project = HierarchyPath::parse("P02").expect("project path");
    store
        .start_project_lifecycle(&workspace_id, &project)
        .await
        .expect("lifecycle");
    let before = store
        .next_action(&workspace_id, &project)
        .await
        .expect("action before rebuild");

    store
        .rebuild_projections()
        .await
        .expect("projection rebuild");
    let after = store
        .next_action(&workspace_id, &project)
        .await
        .expect("action after rebuild");
    assert_eq!(after, before);
    assert!(matches!(
        store
            .next_action(
                &workspace_id,
                &HierarchyPath::parse("P03").expect("other project")
            )
            .await,
        Err(LifecycleError::NotStarted(_))
    ));
    store
        .purge_workspace(&workspace_id)
        .await
        .expect("whole-workspace purge");
    let provenance = WorkspaceProvenanceKey::for_repository(
        &CanonicalRepositoryRoot::normalize("/tmp/p02-role-replay").expect("canonical repository"),
    );
    assert!(
        store
            .workspace_for_key(provenance.as_str())
            .await
            .expect("workspace lookup")
            .is_none()
    );
    assert!(
        store
            .snapshot()
            .await
            .expect("post-purge snapshot")
            .workspaces()
            .is_empty()
    );
}

#[derive(Clone, Copy)]
struct LifecycleStep {
    project_stage: LifecycleStage,
    action_stage: LifecycleStage,
    role: CoordinationRole,
    action: StoredActionKind,
    target: &'static str,
    next: LifecycleStage,
    accept: bool,
}

const LIFECYCLE_STEPS: [LifecycleStep; 8] = [
    LifecycleStep {
        project_stage: LifecycleStage::PlanningReview,
        action_stage: LifecycleStage::PlanningReview,
        role: CoordinationRole::Reviewer,
        action: StoredActionKind::Review,
        target: "P02",
        next: LifecycleStage::Implementation,
        accept: true,
    },
    LifecycleStep {
        project_stage: LifecycleStage::Implementation,
        action_stage: LifecycleStage::Implementation,
        role: CoordinationRole::Worker,
        action: StoredActionKind::Implement,
        target: "P02/I01/S01/C01/T01",
        next: LifecycleStage::Implementation,
        accept: false,
    },
    LifecycleStep {
        project_stage: LifecycleStage::Implementation,
        action_stage: LifecycleStage::TaskReview,
        role: CoordinationRole::Reviewer,
        action: StoredActionKind::Review,
        target: "P02/I01/S01/C01/T01",
        next: LifecycleStage::HolisticCycleReview,
        accept: true,
    },
    LifecycleStep {
        project_stage: LifecycleStage::HolisticCycleReview,
        action_stage: LifecycleStage::HolisticCycleReview,
        role: CoordinationRole::Reviewer,
        action: StoredActionKind::Review,
        target: "P02/I01/S01/C01",
        next: LifecycleStage::InitiativeSprawlReview,
        accept: true,
    },
    LifecycleStep {
        project_stage: LifecycleStage::InitiativeSprawlReview,
        action_stage: LifecycleStage::InitiativeSprawlReview,
        role: CoordinationRole::Reviewer,
        action: StoredActionKind::Review,
        target: "P02/I01",
        next: LifecycleStage::SemverClassification,
        accept: true,
    },
    LifecycleStep {
        project_stage: LifecycleStage::SemverClassification,
        action_stage: LifecycleStage::SemverClassification,
        role: CoordinationRole::Coordinator,
        action: StoredActionKind::Verify,
        target: "P02/I01",
        next: LifecycleStage::GeneratedPlanningSnapshot,
        accept: true,
    },
    LifecycleStep {
        project_stage: LifecycleStage::GeneratedPlanningSnapshot,
        action_stage: LifecycleStage::GeneratedPlanningSnapshot,
        role: CoordinationRole::Coordinator,
        action: StoredActionKind::Generate,
        target: "P02",
        next: LifecycleStage::AuthorizedPublication,
        accept: true,
    },
    LifecycleStep {
        project_stage: LifecycleStage::AuthorizedPublication,
        action_stage: LifecycleStage::AuthorizedPublication,
        role: CoordinationRole::Coordinator,
        action: StoredActionKind::Publish,
        target: "P02",
        next: LifecycleStage::Complete,
        accept: true,
    },
];

#[tokio::test]
async fn lifecycle_stage_table_advances_once_and_replays_identically() {
    let (store, workspace_id, project, repository) = lifecycle_store().await;
    for (index, step) in LIFECYCLE_STEPS.into_iter().enumerate() {
        let status = store
            .lifecycle_status(&workspace_id, &project)
            .await
            .expect("status before step");
        assert_eq!(
            status_stage(&status),
            step.project_stage.into(),
            "step {index}"
        );
        let action = store
            .next_action(&workspace_id, &project)
            .await
            .expect("next lifecycle action");
        assert_eq!(action.stage, step.action_stage, "step {index}");
        assert_eq!(action.role, step.role, "step {index}");
        assert_eq!(action.action, step.action, "step {index}");
        assert_eq!(action.target_path.to_string(), step.target, "step {index}");
        let context = checkout_lifecycle_action(&store, &repository, action.clone(), index).await;
        store
            .transition_assignment(
                &workspace_id,
                &action.target_path,
                action.generation,
                &context,
                SubmissionOutcome::Completed,
            )
            .await
            .expect("action completion");
        if step.accept {
            assert_eq!(
                status_stage(
                    &store
                        .lifecycle_status(&workspace_id, &project)
                        .await
                        .expect("status before acceptance"),
                ),
                step.project_stage.into(),
                "completion skipped acceptance at step {index}"
            );
            store
                .transition_assignment(
                    &workspace_id,
                    &action.target_path,
                    action.generation,
                    &context,
                    SubmissionOutcome::Accepted,
                )
                .await
                .expect("action acceptance");
        }
        assert_eq!(
            status_stage(
                &store
                    .lifecycle_status(&workspace_id, &project)
                    .await
                    .expect("status after step"),
            ),
            step.next.into(),
            "step {index}"
        );
    }

    let before = store
        .lifecycle_status(&workspace_id, &project)
        .await
        .expect("complete status");
    assert_eq!(status_stage(&before), LifecycleStageInput::Complete);
    assert!(matches!(
        store.next_action(&workspace_id, &project).await,
        Err(LifecycleError::NoEligibleAction(_))
    ));
    store.rebuild_projections().await.expect("lifecycle replay");
    let after = store
        .lifecycle_status(&workspace_id, &project)
        .await
        .expect("replayed status");
    assert_eq!(after, before);
    assert!(matches!(
        store.next_action(&workspace_id, &project).await,
        Err(LifecycleError::NoEligibleAction(_))
    ));
}

#[tokio::test]
async fn p04_c01_t05_completed_tasks_review_immediately_before_dependencies_or_holistic_review() {
    let (store, workspace_id, project, repository) = lifecycle_store_with_task_count(2).await;
    accept_initial_imported_planning(&store, &workspace_id, &project, &repository).await;
    for index in 0..2 {
        let implementation = store
            .next_action(&workspace_id, &project)
            .await
            .expect("implementation");
        assert_eq!(implementation.action, StoredActionKind::Implement);
        assert_eq!(
            implementation.target_path.to_string(),
            format!("P02/I01/S01/C01/T{:02}", index + 1)
        );
        let implementation_context =
            checkout_lifecycle_action(&store, &repository, implementation.clone(), index * 2 + 2)
                .await;
        store
            .transition_assignment(
                &workspace_id,
                &implementation.target_path,
                implementation.generation,
                &implementation_context,
                SubmissionOutcome::Completed,
            )
            .await
            .expect("implementation completion");
        assert_eq!(
            status_stage(
                &store
                    .lifecycle_status(&workspace_id, &project)
                    .await
                    .expect("implementation status"),
            ),
            LifecycleStageInput::Implementation
        );

        let review = store
            .next_action(&workspace_id, &project)
            .await
            .expect("task review");
        assert_eq!(review.action, StoredActionKind::Review);
        assert_eq!(review.stage, LifecycleStage::TaskReview);
        assert_eq!(review.target_path, implementation.target_path);
        let review_context =
            checkout_lifecycle_action(&store, &repository, review.clone(), index * 2 + 3).await;
        store
            .transition_assignment(
                &workspace_id,
                &review.target_path,
                review.generation,
                &review_context,
                SubmissionOutcome::Completed,
            )
            .await
            .expect("review completion");
        if index == 0 {
            assert!(matches!(
                store.next_action(&workspace_id, &project).await,
                Err(LifecycleError::NoEligibleAction(_))
            ));
        }
        store
            .transition_assignment(
                &workspace_id,
                &review.target_path,
                review.generation,
                &review_context,
                SubmissionOutcome::Accepted,
            )
            .await
            .expect("review acceptance");
        assert_eq!(
            status_stage(
                &store
                    .lifecycle_status(&workspace_id, &project)
                    .await
                    .expect("review status"),
            ),
            if index == 0 {
                LifecycleStageInput::Implementation
            } else {
                LifecycleStageInput::HolisticCycleReview
            }
        );
    }
}

#[tokio::test]
async fn reopening_accepted_task_rewinds_its_recursive_dependency_closure() {
    let (store, workspace_id, project, repository) = lifecycle_store_with_task_count(2).await;
    accept_initial_imported_planning(&store, &workspace_id, &project, &repository).await;
    for index in 0..2 {
        let implementation = store
            .next_action(&workspace_id, &project)
            .await
            .expect("implementation");
        let implementation_context =
            checkout_lifecycle_action(&store, &repository, implementation.clone(), index * 2 + 2)
                .await;
        store
            .transition_assignment(
                &workspace_id,
                &implementation.target_path,
                implementation.generation,
                &implementation_context,
                SubmissionOutcome::Completed,
            )
            .await
            .expect("implementation completion");
        let review = store
            .next_action(&workspace_id, &project)
            .await
            .expect("task review");
        let review_context =
            checkout_lifecycle_action(&store, &repository, review.clone(), index * 2 + 3).await;
        store
            .transition_assignment(
                &workspace_id,
                &review.target_path,
                review.generation,
                &review_context,
                SubmissionOutcome::Completed,
            )
            .await
            .expect("review completion");
        store
            .transition_assignment(
                &workspace_id,
                &review.target_path,
                review.generation,
                &review_context,
                SubmissionOutcome::Accepted,
            )
            .await
            .expect("review acceptance");
    }
    assert_eq!(
        status_stage(
            &store
                .lifecycle_status(&workspace_id, &project)
                .await
                .expect("holistic stage"),
        ),
        LifecycleStageInput::HolisticCycleReview
    );

    let first_task = HierarchyPath::parse("P02/I01/S01/C01/T01").expect("first task");
    store
        .reopen_accepted(
            &workspace_id,
            &first_task,
            1,
            "correct accepted implementation".into(),
        )
        .await
        .expect("reopen first task");
    assert_eq!(
        status_stage(
            &store
                .lifecycle_status(&workspace_id, &project)
                .await
                .expect("rewound stage"),
        ),
        LifecycleStageInput::Implementation
    );
    let first_replacement = store
        .next_action(&workspace_id, &project)
        .await
        .expect("first replacement");
    assert_eq!(first_replacement.target_path, first_task);
    assert_eq!(first_replacement.action, StoredActionKind::Implement);
    assert_eq!(first_replacement.generation, 2);
    let first_context =
        checkout_lifecycle_action(&store, &repository, first_replacement.clone(), 6).await;
    store
        .transition_assignment(
            &workspace_id,
            &first_replacement.target_path,
            first_replacement.generation,
            &first_context,
            SubmissionOutcome::Completed,
        )
        .await
        .expect("first replacement completion");
    let first_review = store
        .next_action(&workspace_id, &project)
        .await
        .expect("first replacement review");
    let first_review_context =
        checkout_lifecycle_action(&store, &repository, first_review.clone(), 7).await;
    store
        .transition_assignment(
            &workspace_id,
            &first_review.target_path,
            first_review.generation,
            &first_review_context,
            SubmissionOutcome::Completed,
        )
        .await
        .expect("first replacement review completion");
    store
        .transition_assignment(
            &workspace_id,
            &first_review.target_path,
            first_review.generation,
            &first_review_context,
            SubmissionOutcome::Accepted,
        )
        .await
        .expect("first replacement review acceptance");
    let second_replacement = store
        .next_action(&workspace_id, &project)
        .await
        .expect("dependent replacement");
    assert_eq!(
        second_replacement.target_path.to_string(),
        "P02/I01/S01/C01/T02"
    );
    assert_eq!(second_replacement.action, StoredActionKind::Implement);
    assert_eq!(second_replacement.generation, 2);
}

struct PolicyRepository {
    root: PathBuf,
}

impl PolicyRepository {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "surgeist-agent-t04-policy-{}",
            uuid::Uuid::now_v7()
        ));
        fs::create_dir_all(root.join(".surgeist")).expect("policy test directory");
        git(&root, &["init", "-b", "main"]);
        git(&root, &["config", "user.name", "Surgeist Test"]);
        git(&root, &["config", "user.email", "surgeist@example.invalid"]);
        Self { root }
    }

    fn path(&self) -> &Path {
        &self.root
    }

    fn write_policy(&self, bytes: &[u8]) {
        fs::write(self.root.join(".surgeist/checks.json"), bytes).expect("write policy");
    }

    fn commit(&self, message: &str) {
        git(&self.root, &["add", "--", ".surgeist/checks.json"]);
        git(&self.root, &["commit", "-m", message]);
    }

    fn head(&self) -> GitObjectId {
        GitObjectId::parse(git(&self.root, &["rev-parse", "HEAD"])).expect("Git object identity")
    }
}

impl Drop for PolicyRepository {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn git(root: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .args(arguments)
        .current_dir(root)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("run Git");
    assert!(
        output.status.success(),
        "git {arguments:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .expect("Git UTF-8")
        .trim()
        .to_owned()
}

fn repository_basis(repository: &PolicyRepository) -> RepositoryBasisView {
    RepositoryBasisView {
        repository_root: repository
            .path()
            .join(".git")
            .canonicalize()
            .expect("canonical Git directory")
            .to_string_lossy()
            .into_owned(),
        worktree_root: repository
            .path()
            .canonicalize()
            .expect("canonical worktree")
            .to_string_lossy()
            .into_owned(),
        branch: git(repository.path(), &["symbolic-ref", "HEAD"]),
        base_commit: git(repository.path(), &["rev-parse", "HEAD"]),
        base_tree: git(repository.path(), &["rev-parse", "HEAD^{tree}"]),
        status_digest: super::sha256::digest_hex(b"status"),
        authorized_write_paths: vec!["src".into()],
    }
}

fn zero_applicable_lifecycle_policy() -> &'static [u8] {
    br#"{
        "schema": 1,
        "checks": [{
            "id": "worker-task-review-only",
            "provider": {
                "kind": "git_integrity",
                "operation": "ancestry"
            },
            "roles": ["worker"],
            "stages": ["task_review"],
            "disposition": "required",
            "working_directory": {"kind": "repository_root"},
            "timeout_ms": 1000,
            "output_limit_bytes": 1024
        }]
    }"#
}

async fn lifecycle_store() -> (
    CoordinationStore,
    WorkspaceId,
    HierarchyPath,
    PolicyRepository,
) {
    lifecycle_store_with_task_count(1).await
}

async fn lifecycle_store_with_task_count(
    task_count: usize,
) -> (
    CoordinationStore,
    WorkspaceId,
    HierarchyPath,
    PolicyRepository,
) {
    let repository = PolicyRepository::new();
    repository.write_policy(zero_applicable_lifecycle_policy());
    repository.commit("lifecycle policy");
    let store = CoordinationStore::open_memory()
        .await
        .expect("coordination store");
    let workspace_id = WorkspaceId::generate();
    let canonical_repository = repository
        .path()
        .join(".git")
        .canonicalize()
        .expect("canonical repository identity");
    store
        .execute(&NormalizedCommand::CreateWorkspace(
            AuthoredCreateWorkspace::for_test_repository(
                &CommandId::generate(),
                &workspace_id,
                "Lifecycle table",
                "lifecycle-table",
                canonical_repository.to_string_lossy(),
            )
            .normalize()
            .expect("workspace command"),
        ))
        .await
        .expect("workspace");
    let sequence_body = if task_count > 1 {
        "# P02/I01/S01 Replacement\n\n## 01. Objective\n\nComplete P02/I01/S01.\n\n## 02. Dependencies\n\nT01 -> T02\n"
    } else {
        "# P02/I01/S01 Replacement\n\n## 01. Objective\n\nComplete P02/I01/S01.\n"
    };
    let mut entries = [
        (
            "P02-coordination-plane-directive.md",
            "P02",
            "Coordination Plane",
        ),
        (
            "initiatives/P02-I01-path-driven.md",
            "P02/I01",
            "Path Driven",
        ),
        (
            "cycles/P02-I01-S01-C01-replacement.md",
            "P02/I01/S01/C01",
            "Replacement",
        ),
    ]
    .into_iter()
    .map(|(relative, path, title)| {
        (
            relative.to_owned(),
            format!("# {path} {title}\n\n## 01. Objective\n\nComplete {path}.\n").into_bytes(),
        )
    })
    .collect::<Vec<_>>();
    entries.push((
        "sequences/P02-I01-S01-replacement.md".to_owned(),
        sequence_body.as_bytes().to_vec(),
    ));
    for task in 1..=task_count {
        let path = format!("P02/I01/S01/C01/T{task:02}");
        entries.push((
            format!("tasks/P02-I01-S01-C01-T{task:02}-role-operations.md"),
            format!("# {path} Role Operations\n\n## 01. Objective\n\nComplete {path}.\n")
                .into_bytes(),
        ));
    }
    let packet = BootstrapPacket::from_entries(
        "P02-coordination-plane".into(),
        HierarchyPath::parse("P02").expect("project"),
        entries,
    )
    .expect("bootstrap packet");
    store
        .execute(&NormalizedCommand::BootstrapImport(
            NormalizedBootstrapImport::for_test(
                CommandId::generate(),
                workspace_id.clone(),
                1,
                packet,
            ),
        ))
        .await
        .expect("bootstrap import");
    let project = HierarchyPath::parse("P02").expect("project");
    store
        .start_project_lifecycle(&workspace_id, &project)
        .await
        .expect("lifecycle start");
    (store, workspace_id, project, repository)
}

async fn accept_initial_imported_planning(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    project: &HierarchyPath,
    repository: &PolicyRepository,
) {
    let action = store
        .next_action(workspace_id, project)
        .await
        .expect("initial imported planning review");
    assert_eq!(action.role, CoordinationRole::Reviewer);
    assert_eq!(action.action, StoredActionKind::Review);
    assert_eq!(action.stage, LifecycleStage::PlanningReview);
    let context = checkout_lifecycle_action(store, repository, action.clone(), 0).await;
    store
        .transition_assignment(
            workspace_id,
            &action.target_path,
            action.generation,
            &context,
            SubmissionOutcome::Completed,
        )
        .await
        .expect("planning review completion");
    store
        .transition_assignment(
            workspace_id,
            &action.target_path,
            action.generation,
            &context,
            SubmissionOutcome::Accepted,
        )
        .await
        .expect("planning review acceptance");
}

async fn checkout_lifecycle_action(
    store: &CoordinationStore,
    repository: &PolicyRepository,
    action: super::lifecycle::ActionRecord,
    index: usize,
) -> ContextDigest {
    let prompt_basis_digest = ContextDigest::parse(super::sha256::digest_hex(
        format!("lifecycle-step-{index}").as_bytes(),
    ))
    .expect("context digest");
    let accepted = load_accepted_policy(repository.path(), repository.head())
        .await
        .expect("accepted lifecycle policy");
    let assignment_id = AssignmentId::generate();
    let repository_basis = repository_basis(repository);
    let authority = store
        .freeze_assignment_authority(
            &action,
            &assignment_id,
            &repository_basis,
            &prompt_basis_digest,
        )
        .await
        .expect("frozen assignment authority");
    let context = assignment_authority_context_digest(&authority).expect("authority digest");
    store
        .record_assignment_checkout(
            action.clone(),
            FrozenAssignmentContext {
                assignment_id,
                context_digest: context.clone(),
                policy_blob_id: accepted.blob_id().as_str().to_owned(),
                policy_digest: accepted.digest().clone(),
                snapshot_digest: action
                    .planning_snapshot_digest
                    .clone()
                    .expect("snapshot digest"),
                planning_context_digest: prompt_basis_digest,
                prompt_json: "{}".into(),
                repository_basis,
            },
            authority,
        )
        .await
        .expect("assignment checkout");
    context
}
