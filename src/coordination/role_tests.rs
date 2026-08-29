use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use super::{
    bootstrap::{BootstrapPacket, NormalizedBootstrapImport},
    bootstrap_tests::canonical_projects,
    check_policy::{CheckPolicy, CheckProvider, load_accepted_policy},
    document::{
        DocumentEditBatch, DocumentEditOperation, NormalizedEditDocument,
        NormalizedPublishRevision, NormalizedPublishSnapshot, SectionContent, SectionKind,
        SectionPlacement,
    },
    domain::{
        ActionKind, AssignmentId, Body, CanonicalRepositoryRoot, CommandId, ContentDigest,
        ContextDigest, CoordinationRole, FrozenCoordinatorAuthority, GitObjectId, LifecycleStage,
        NormalizedCommand, RepositoryRelativePath, SectionId, Title, WorkspaceId,
        WorkspaceProvenanceKey,
    },
    git_adapter::inspect_worktree,
    git_span::AuthorizedWriteSet,
    git_store::GitCheckoutRequest,
    lifecycle::{
        FrozenAssignmentContext, LifecycleError, StoredActionKind,
        assignment_authority_context_digest, corrupt_latest_dependency_event_for_test,
        read_role_events,
    },
    mcp::{CoordinationService, lifecycle_error},
    path::{HierarchyPath, RevisionPath},
    role::{
        CheckDispositionInput, CheckResult, CheckResultClass, DependencyEdgeView,
        LifecycleStageInput, OmittedCheck, ProcessInvocation, RepositoryBasisView,
        RequiredGateOutcome, StatusView, SubmissionOutcome, VerificationBundle,
        VerificationCleanupState,
    },
    store::CoordinationStore,
    tool_registry::ToolName,
    transaction_boundary::{
        InterruptionPoint, MutationClassification, StoreSql as _, with_interruption,
    },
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
        "coordinator_reopen",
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
        "issue_create",
        "issue_read",
        "issue_search",
        "issue_update",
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
fn role_inventory_grants_the_canonical_create_operation() {
    let expected = BTreeSet::from([
        "admin_correct",
        "admin_import",
        "admin_purge",
        "commit_validate",
        "coordinator_create",
        "coordinator_reopen",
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
        "issue_create",
        "issue_read",
        "issue_search",
        "issue_update",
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

#[tokio::test]
async fn dependency_validation_is_order_independent_and_has_no_rejected_effect() {
    let task = |index: u8| {
        HierarchyPath::parse(&format!("P02/I01/S01/C01/T{index:02}")).expect("canonical task path")
    };
    let permutations = [vec![task(2), task(3)], vec![task(3), task(2)]];
    let mut errors = Vec::new();
    for additions in permutations {
        let (store, workspace_id, project, repository) = lifecycle_store_with_task_count(3).await;
        accept_initial_imported_planning(&store, &workspace_id, &project, &repository).await;
        let action = store
            .next_action(&workspace_id, &project)
            .await
            .expect("pending first implementation");
        assert_eq!(action.target_path, task(1));
        let status_before = store
            .lifecycle_status(&workspace_id, &project)
            .await
            .expect("status before rejected cycle");
        let event_count_before = role_event_count(&store).await;
        let error = store
            .edit_action_dependencies(
                &workspace_id,
                &action.target_path,
                action.generation,
                additions,
                Vec::new(),
            )
            .await
            .expect_err("cycle must be rejected");
        assert!(matches!(error, LifecycleError::InvalidDependencyEdit(_)));
        errors.push(error.to_string());
        assert_eq!(role_event_count(&store).await, event_count_before);
        assert_eq!(
            store
                .lifecycle_status(&workspace_id, &project)
                .await
                .expect("status after rejected cycle"),
            status_before
        );
    }
    assert_eq!(errors[0], errors[1]);
}

#[tokio::test]
async fn dependency_replay_accepts_valid_events_and_rejects_corrupt_graphs() {
    let (store, workspace_id, project, repository) = lifecycle_store_with_task_count(3).await;
    accept_initial_imported_planning(&store, &workspace_id, &project, &repository).await;
    let target = HierarchyPath::parse("P02/I01/S01/C01/T03").expect("target task");
    let prerequisite = HierarchyPath::parse("P02/I01/S01/C01/T01").expect("prerequisite task");
    store
        .edit_action_dependencies(&workspace_id, &target, 1, vec![prerequisite], Vec::new())
        .await
        .expect("valid dependency event");
    let valid_status = store
        .lifecycle_status(&workspace_id, &project)
        .await
        .expect("status after valid dependency event");
    store
        .rebuild_projections()
        .await
        .expect("valid dependency event replay");
    assert_eq!(
        store
            .lifecycle_status(&workspace_id, &project)
            .await
            .expect("status after valid replay"),
        valid_status
    );

    corrupt_latest_dependency_event_for_test(&store.database)
        .await
        .expect("semantic dependency-event corruption");
    let error = store
        .rebuild_projections()
        .await
        .expect_err("self-dependent persisted graph must fail replay");
    assert!(
        error.to_string().contains("cannot depend on itself"),
        "unexpected replay error: {error}"
    );
    assert_eq!(
        store
            .lifecycle_status(&workspace_id, &project)
            .await
            .expect("failed replay rolls back projection changes"),
        valid_status
    );
}

#[tokio::test]
async fn dependency_display_matches_eligibility_topological_waves() {
    let (store, workspace_id, project, repository) =
        lifecycle_store_with_task_count_and_dependencies(4, true).await;
    accept_initial_imported_planning(&store, &workspace_id, &project, &repository).await;
    let task = |index: u8| {
        HierarchyPath::parse(&format!("P02/I01/S01/C01/T{index:02}")).expect("canonical task path")
    };
    store
        .edit_action_dependencies(&workspace_id, &task(3), 1, vec![task(1)], Vec::new())
        .await
        .expect("parallel second-wave dependency");
    store
        .edit_action_dependencies(
            &workspace_id,
            &task(4),
            1,
            vec![task(2), task(3)],
            Vec::new(),
        )
        .await
        .expect("third-wave dependencies");

    let planning = store
        .planning_readback(&workspace_id, &project)
        .await
        .expect("validated dependency display");
    let lines = planning
        .dependencies
        .iter()
        .map(|edge| {
            edge.precedent.as_ref().map_or_else(
                || edge.dependent.clone(),
                |precedent| format!("{precedent} -> {}", edge.dependent),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        lines,
        [
            "P02/I01/S01/C01/T01",
            "P02/I01/S01/C01/T01 -> P02/I01/S01/C01/T02",
            "P02/I01/S01/C01/T01 -> P02/I01/S01/C01/T03",
            "P02/I01/S01/C01/T02 -> P02/I01/S01/C01/T04",
            "P02/I01/S01/C01/T03 -> P02/I01/S01/C01/T04",
        ]
    );
    assert_eq!(
        store
            .next_action(&workspace_id, &project)
            .await
            .expect("first eligible topological root")
            .target_path,
        task(1)
    );
}

#[tokio::test]
async fn dependency_independent_roots_are_check_outable_while_dependent_is_blocked() {
    let (store, workspace_id, project, repository) =
        lifecycle_store_with_task_count_and_dependencies(3, false).await;
    accept_initial_imported_planning(&store, &workspace_id, &project, &repository).await;
    let task = |index: u8| {
        HierarchyPath::parse(&format!("P02/I01/S01/C01/T{index:02}")).expect("canonical task path")
    };
    store
        .edit_action_dependencies(&workspace_id, &task(3), 1, vec![task(1)], Vec::new())
        .await
        .expect("dependent task edge");

    let first_root = store
        .next_action(&workspace_id, &task(1))
        .await
        .expect("first independent root is eligible");
    let initially_eligible_second_root = store
        .next_action(&workspace_id, &task(2))
        .await
        .expect("second independent root is simultaneously eligible");
    assert_eq!(first_root.target_path, task(1));
    assert_eq!(initially_eligible_second_root.target_path, task(2));
    assert!(matches!(
        store.next_action(&workspace_id, &task(3)).await,
        Err(LifecycleError::NoEligibleAction(_))
    ));

    let first_context = checkout_verified_lifecycle_action(
        &store,
        &workspace_id,
        &repository,
        first_root.clone(),
        201,
    )
    .await;
    store
        .transition_assignment(
            &workspace_id,
            &first_root.target_path,
            first_root.generation,
            &first_context,
            SubmissionOutcome::Completed,
        )
        .await
        .expect("complete first independent root");
    let pending_review = store
        .next_action(&workspace_id, &project)
        .await
        .expect("completed root review has deterministic project priority");
    assert_eq!(pending_review.action, StoredActionKind::Review);
    assert_eq!(pending_review.target_path, task(1));

    let second_root = store
        .next_action(&workspace_id, &task(2))
        .await
        .expect("independent root remains eligible during peer review");
    assert_eq!(
        second_root.action_id,
        initially_eligible_second_root.action_id
    );
    checkout_lifecycle_action(&store, &repository, second_root, 202).await;
    assert_eq!(
        store
            .next_action(&workspace_id, &project)
            .await
            .expect("current checkout remains session authority")
            .target_path,
        task(2)
    );
    assert!(matches!(
        store.next_action(&workspace_id, &task(3)).await,
        Err(LifecycleError::NoEligibleAction(_))
    ));

    let planning = store
        .planning_readback(&workspace_id, &project)
        .await
        .expect("validated dependency display");
    assert_eq!(
        planning.dependencies,
        [
            DependencyEdgeView {
                precedent: None,
                dependent: task(1).to_string(),
            },
            DependencyEdgeView {
                precedent: None,
                dependent: task(2).to_string(),
            },
            DependencyEdgeView {
                precedent: Some(task(1).to_string()),
                dependent: task(3).to_string(),
            },
        ]
    );
}

mod dependency {
    use super::*;

    #[tokio::test]
    async fn task_dependency_waits_for_accepted_review_not_completion() {
        let (store, workspace_id, project, repository) =
            lifecycle_store_with_task_count_and_dependencies(2, true).await;
        accept_initial_imported_planning(&store, &workspace_id, &project, &repository).await;
        let first = HierarchyPath::parse("P02/I01/S01/C01/T01").expect("first task");
        let second = HierarchyPath::parse("P02/I01/S01/C01/T02").expect("dependent task");

        let implementation = store
            .next_action(&workspace_id, &first)
            .await
            .expect("first implementation");
        let implementation_context = checkout_verified_lifecycle_action(
            &store,
            &workspace_id,
            &repository,
            implementation.clone(),
            301,
        )
        .await;
        store
            .transition_assignment(
                &workspace_id,
                &first,
                implementation.generation,
                &implementation_context,
                SubmissionOutcome::Completed,
            )
            .await
            .expect("implementation completion");
        assert!(matches!(
            store.next_action(&workspace_id, &second).await,
            Err(LifecycleError::NoEligibleAction(_))
        ));

        let review = store
            .next_action(&workspace_id, &first)
            .await
            .expect("task review");
        let review_context = checkout_verified_lifecycle_action(
            &store,
            &workspace_id,
            &repository,
            review.clone(),
            302,
        )
        .await;
        store
            .transition_assignment(
                &workspace_id,
                &first,
                review.generation,
                &review_context,
                SubmissionOutcome::Completed,
            )
            .await
            .expect("review completion");
        assert!(matches!(
            store.next_action(&workspace_id, &second).await,
            Err(LifecycleError::NoEligibleAction(_))
        ));

        store
            .transition_assignment(
                &workspace_id,
                &first,
                review.generation,
                &review_context,
                SubmissionOutcome::Accepted,
            )
            .await
            .expect("accepted task review");
        assert_eq!(
            store
                .next_action(&workspace_id, &second)
                .await
                .expect("dependent implementation after accepted review")
                .target_path,
            second
        );
    }
}

#[tokio::test]
async fn dependency_display_rejects_projection_disagreement() {
    let (store, workspace_id, project, repository) =
        lifecycle_store_with_task_count_and_dependencies(3, true).await;
    accept_initial_imported_planning(&store, &workspace_id, &project, &repository).await;
    let connection = store.database.connect().expect("dependency connection");
    connection
        .sql_execute(
            "INSERT INTO coordination_action_dependencies (action_id, dependency_path)
             SELECT action_id, 'P02/I01/S01/C01/T02'
             FROM coordination_action_projection
             WHERE workspace_id = ? AND target_path = 'P02/I01/S01/C01/T03'
               AND action_kind = 'implement' AND invalidated_sequence IS NULL",
            vec![turso::Value::Text(workspace_id.to_string())],
        )
        .await
        .expect("corrupt dependency projection only");

    let error = store
        .planning_readback(&workspace_id, &project)
        .await
        .expect_err("display must fail when projection differs from its ledger");
    assert!(
        error
            .to_string()
            .contains("dependency projection disagrees"),
        "unexpected dependency disagreement: {error}"
    );
}

#[test]
fn check_policy_denies_unknown_fields_and_duplicate_ids() {
    let unknown = br#"{
        "schema": 2,
        "checks": [],
        "command": "cargo test"
    }"#;
    CheckPolicy::parse(unknown).expect_err("unknown top-level field");

    let duplicate = br#"{
        "schema": 2,
        "checks": [
            {
                "id": "test",
                "provider": {
                    "kind": "git_integrity",
                    "operation": "ancestry"
                },
                "roles": ["worker"],
                "profiles": ["task_focused"],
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
                "profiles": ["task_focused"],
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
        "schema": 2,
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
            "profiles": ["initiative_full"],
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
    let policy = include_bytes!("../../.pisct/checks.json");
    repository.write_policy(policy);
    repository.commit("accepted policy");
    let head = repository.head();

    let accepted = load_accepted_policy(repository.path(), head.clone())
        .await
        .expect("accepted policy");
    repository.write_policy(br#"{"schema":2,"checks":[]}"#);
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

    let policy = CheckPolicy::parse(include_bytes!("../../.pisct/checks.json"))
        .expect("repository check policy");
    let repository = PolicyRepository::new();
    repository.write_policy(include_bytes!("../../.pisct/checks.json"));
    fs::create_dir_all(repository.path().join("checks")).expect("checks directory");
    for (path, bytes) in [
        (
            "checks/node-tests",
            include_bytes!("../../checks/node-tests").as_slice(),
        ),
        (
            "checks/conformance-comprehensive",
            include_bytes!("../../checks/conformance-comprehensive").as_slice(),
        ),
        (
            "checks/conformance-stress",
            include_bytes!("../../checks/conformance-stress").as_slice(),
        ),
        (
            "checks/conformance-deadlines",
            include_bytes!("../../checks/conformance-deadlines").as_slice(),
        ),
        (
            "checks/plugin-validation",
            include_bytes!("../../checks/plugin-validation").as_slice(),
        ),
        (
            "checks/guidance-validation",
            include_bytes!("../../checks/guidance-validation").as_slice(),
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
            "pisct-mcp",
            "--release"
        ]
    );
    assert_eq!(
        commands["git-integrity"].arguments,
        ["fsck", "--no-dangling"]
    );
    assert_eq!(
        commands["rust-conformance-comprehensive"].executable,
        repository
            .path()
            .join("checks/conformance-comprehensive")
            .to_string_lossy()
    );
    assert!(
        commands["rust-conformance-comprehensive"]
            .arguments
            .is_empty()
    );
    assert_eq!(
        commands["rust-conformance-stress"].executable,
        repository
            .path()
            .join("checks/conformance-stress")
            .to_string_lossy()
    );
    assert!(commands["rust-conformance-stress"].arguments.is_empty());
    assert_eq!(
        commands["rust-conformance-deadlines"].executable,
        repository
            .path()
            .join("checks/conformance-deadlines")
            .to_string_lossy()
    );
    assert!(commands["rust-conformance-deadlines"].arguments.is_empty());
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
    assert_eq!(
        commands["guidance-validation"].executable,
        repository
            .path()
            .join("checks/guidance-validation")
            .to_string_lossy()
    );
    assert_eq!(
        commands["guidance-validation"].arguments,
        ["8ffeeb70b6dcecca7035db2ecb20cef0813c83db"]
    );
}

#[tokio::test]
async fn role_lifecycle_rebuild_selects_the_same_action() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("coordination store");
    let workspace_id = canonical_projects(
        &store,
        "/tmp/p02-role-replay",
        &["Reserved project", "Coordination Plane"],
    )
    .await;
    let project = HierarchyPath::parse("P02").expect("project path");
    store
        .start_project_lifecycle(&workspace_id, &project)
        .await
        .expect("lifecycle");
    let before = store
        .lifecycle_status(&workspace_id, &project)
        .await
        .expect("planning-draft status before rebuild");
    assert_eq!(status_stage(&before), LifecycleStageInput::AuthoredPlanning);
    assert!(matches!(
        store.next_action(&workspace_id, &project).await,
        Err(LifecycleError::NoEligibleAction(_))
    ));

    store
        .rebuild_projections()
        .await
        .expect("projection rebuild");
    let after = store
        .lifecycle_status(&workspace_id, &project)
        .await
        .expect("planning-draft status after rebuild");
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

#[tokio::test]
async fn profile_bound_verification_bundle_replays_with_original_digest() {
    let (store, workspace_id, project, repository) = lifecycle_store().await;
    accept_initial_imported_planning(&store, &workspace_id, &project, &repository).await;
    let action = store
        .next_action(&workspace_id, &project)
        .await
        .expect("implementation action");
    let context = checkout_lifecycle_action(&store, &repository, action.clone(), 0).await;
    let (checked_out, frozen) = store
        .current_action_for_request(
            &workspace_id,
            &action.target_path,
            action.generation,
            &context,
        )
        .await
        .expect("frozen verification context");
    record_passed_lifecycle_verification(&store, &workspace_id, &repository, &checked_out, &frozen)
        .await;

    let assignment_id = checked_out
        .assignment_id
        .as_ref()
        .expect("checked-out implementation assignment");
    let original = verification_bundle_row(&store, assignment_id).await;
    let original_json: serde_json::Value =
        serde_json::from_str(&original.1).expect("legacy bundle JSON");
    assert!(original_json.get("omitted_checks").is_none());
    assert!(
        original_json["results"]
            .as_array()
            .expect("legacy results")
            .iter()
            .all(|result| result.get("cleanup").is_none())
    );
    let original_bundle: VerificationBundle =
        serde_json::from_str(&original.1).expect("legacy bundle");
    assert_eq!(original_bundle.bundle_digest, original.0);
    assert_eq!(
        super::verification::verification_bundle_digest(&original_bundle)
            .expect("legacy bundle digest"),
        original.0
    );

    store.rebuild_projections().await.expect("legacy replay");

    assert_eq!(
        verification_bundle_row(&store, assignment_id).await,
        original
    );
}

#[tokio::test]
async fn corrected_verification_bundle_replays_cleanup_and_omitted_evidence() {
    let (store, workspace_id, project, repository) = lifecycle_store().await;
    accept_initial_imported_planning(&store, &workspace_id, &project, &repository).await;
    let action = store
        .next_action(&workspace_id, &project)
        .await
        .expect("implementation action");
    let context = checkout_lifecycle_action(&store, &repository, action.clone(), 0).await;
    let (checked_out, frozen) = store
        .current_action_for_request(
            &workspace_id,
            &action.target_path,
            action.generation,
            &context,
        )
        .await
        .expect("frozen verification context");
    let empty_digest = super::sha256::digest_hex(b"");
    let result = CheckResult {
        id: "advisory-cleanup".into(),
        disposition: CheckDispositionInput::Advisory,
        class: CheckResultClass::TimedOut,
        cleanup: VerificationCleanupState::Incomplete,
        exit_code: None,
        timed_out: true,
        output_truncated: false,
        stdout: String::new(),
        stderr: String::new(),
        stdout_digest: empty_digest.clone(),
        stderr_digest: empty_digest,
        command: ProcessInvocation {
            provider: "test".into(),
            executable: "test".into(),
            arguments: Vec::new(),
            working_directory: frozen.repository_basis.worktree_root.clone(),
            accepted_blob_id: None,
        },
    };
    let mut bundle = VerificationBundle {
        workspace_id: workspace_id.to_string(),
        path: checked_out.target_path.to_string(),
        generation: checked_out.generation,
        context_digest: frozen.context_digest.as_str().to_owned(),
        planning_snapshot_digest: frozen.snapshot_digest.as_str().to_owned(),
        policy_blob: frozen.policy_blob_id.clone(),
        policy_digest: frozen.policy_digest.as_str().to_owned(),
        workflow_contract_digest: super::workflow::active_workflow()
            .expect("workflow")
            .contract_digest()
            .expect("workflow digest"),
        verification_profile: "task_focused".into(),
        repository_basis: frozen.repository_basis.clone(),
        role: checked_out.role.into(),
        stage: checked_out.stage.into(),
        results: vec![result],
        omitted_checks: vec![OmittedCheck {
            id: "required-suffix".into(),
            disposition: CheckDispositionInput::Required,
        }],
        selected_passed: false,
        required_check_count: 1,
        required_gate: RequiredGateOutcome::Incomplete,
        bundle_digest: String::new(),
    };
    bundle.bundle_digest =
        super::verification::verification_bundle_digest(&bundle).expect("corrected bundle digest");
    let observation = inspect_worktree(
        repository
            .path()
            .canonicalize()
            .expect("canonical worktree"),
    )
    .await
    .expect("Git observation");
    let error = store
        .record_verification_bundle(&workspace_id, &checked_out, &frozen, &bundle, &observation)
        .await
        .expect_err("unsafe cleanup must not persist as a terminal verification gate");
    assert!(matches!(error, LifecycleError::IncompleteVerificationGate));
    assert_eq!(
        super::verification::verification_bundle_digest(&bundle)
            .expect("recomputed corrected bundle digest"),
        bundle.bundle_digest
    );
    store.rebuild_projections().await.expect("corrected replay");
    let connection = store.database.connect().expect("verification connection");
    let mut rows = connection
        .sql_query(
            "SELECT 1 FROM coordination_verification_runs
             WHERE assignment_id = ? LIMIT 1",
            vec![turso::Value::Text(
                checked_out
                    .assignment_id
                    .as_ref()
                    .expect("checked-out implementation assignment")
                    .to_string(),
            )],
        )
        .await
        .expect("verification row query");
    assert!(rows.next().await.expect("verification row read").is_none());
}

async fn verification_bundle_row(
    store: &CoordinationStore,
    assignment_id: &super::domain::AssignmentId,
) -> (String, String) {
    let connection = store.database.connect().expect("verification connection");
    let mut rows = connection
        .sql_query(
            "SELECT bundle_digest, bundle_json FROM coordination_verification_runs
             WHERE assignment_id = ?",
            vec![turso::Value::Text(assignment_id.to_string())],
        )
        .await
        .expect("verification row query");
    let row = rows
        .next()
        .await
        .expect("verification row read")
        .expect("verification row");
    assert!(
        rows.next()
            .await
            .expect("verification row exhaustion")
            .is_none()
    );
    (
        row.get::<String>(0).expect("bundle digest"),
        row.get::<String>(1).expect("bundle JSON"),
    )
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

const LIFECYCLE_STEPS: [LifecycleStep; 12] = [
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
        next: LifecycleStage::Implementation,
        accept: true,
    },
    LifecycleStep {
        project_stage: LifecycleStage::Implementation,
        action_stage: LifecycleStage::HolisticCycleReview,
        role: CoordinationRole::Reviewer,
        action: StoredActionKind::Review,
        target: "P02/I01/S01/C01",
        next: LifecycleStage::Implementation,
        accept: true,
    },
    LifecycleStep {
        project_stage: LifecycleStage::Implementation,
        action_stage: LifecycleStage::CyclePublication,
        role: CoordinationRole::Coordinator,
        action: StoredActionKind::Publish,
        target: "P02/I01/S01/C01",
        next: LifecycleStage::Implementation,
        accept: true,
    },
    LifecycleStep {
        project_stage: LifecycleStage::Implementation,
        action_stage: LifecycleStage::CycleCleanup,
        role: CoordinationRole::Coordinator,
        action: StoredActionKind::Verify,
        target: "P02/I01/S01/C01",
        next: LifecycleStage::Implementation,
        accept: true,
    },
    LifecycleStep {
        project_stage: LifecycleStage::Implementation,
        action_stage: LifecycleStage::InitiativeReview,
        role: CoordinationRole::Reviewer,
        action: StoredActionKind::Review,
        target: "P02/I01",
        next: LifecycleStage::Implementation,
        accept: true,
    },
    LifecycleStep {
        project_stage: LifecycleStage::Implementation,
        action_stage: LifecycleStage::SprawlReview,
        role: CoordinationRole::Reviewer,
        action: StoredActionKind::Review,
        target: "P02/I01",
        next: LifecycleStage::ProjectFinalization,
        accept: true,
    },
    LifecycleStep {
        project_stage: LifecycleStage::ProjectFinalization,
        action_stage: LifecycleStage::ProjectFinalization,
        role: CoordinationRole::Coordinator,
        action: StoredActionKind::Publish,
        target: "P02",
        next: LifecycleStage::ProjectReview,
        accept: true,
    },
    LifecycleStep {
        project_stage: LifecycleStage::ProjectReview,
        action_stage: LifecycleStage::ProjectReview,
        role: CoordinationRole::Reviewer,
        action: StoredActionKind::Review,
        target: "P02",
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
        let context = checkout_verified_lifecycle_action(
            &store,
            &workspace_id,
            &repository,
            action.clone(),
            index,
        )
        .await;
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
async fn completed_implementation_selects_task_review_before_next_task_or_holistic_stage() {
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
        let implementation_context = checkout_verified_lifecycle_action(
            &store,
            &workspace_id,
            &repository,
            implementation.clone(),
            index * 2 + 2,
        )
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
        let review_context = checkout_verified_lifecycle_action(
            &store,
            &workspace_id,
            &repository,
            review.clone(),
            index * 2 + 3,
        )
        .await;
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
            LifecycleStageInput::Implementation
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
        let implementation_context = checkout_verified_lifecycle_action(
            &store,
            &workspace_id,
            &repository,
            implementation.clone(),
            index * 2 + 2,
        )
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
        let review_context = checkout_verified_lifecycle_action(
            &store,
            &workspace_id,
            &repository,
            review.clone(),
            index * 2 + 3,
        )
        .await;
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
        LifecycleStageInput::Implementation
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
    let first_context = checkout_verified_lifecycle_action(
        &store,
        &workspace_id,
        &repository,
        first_replacement.clone(),
        6,
    )
    .await;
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
    let first_review_context = checkout_verified_lifecycle_action(
        &store,
        &workspace_id,
        &repository,
        first_review.clone(),
        7,
    )
    .await;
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

pub(super) struct PolicyRepository {
    root: PathBuf,
}

impl PolicyRepository {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("pisct-t04-policy-{}", uuid::Uuid::now_v7()));
        fs::create_dir_all(root.join(".pisct")).expect("policy test directory");
        git(&root, &["init", "-b", "main"]);
        git(&root, &["config", "user.name", "PISCT Test"]);
        git(&root, &["config", "user.email", "pisct@example.invalid"]);
        Self { root }
    }

    pub(super) fn path(&self) -> &Path {
        &self.root
    }

    fn write_policy(&self, bytes: &[u8]) {
        fs::write(self.root.join(".pisct/checks.json"), bytes).expect("write policy");
    }

    fn commit(&self, message: &str) {
        git(&self.root, &["add", "--", ".pisct/checks.json"]);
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
        "schema": 2,
        "checks": [{
            "id": "worker-task-review-only",
            "provider": {
                "kind": "git_integrity",
                "operation": "ancestry"
            },
            "roles": ["worker"],
            "profiles": ["task_focused"],
            "disposition": "required",
            "working_directory": {"kind": "repository_root"},
            "timeout_ms": 1000,
            "output_limit_bytes": 1024
        }]
    }"#
}

pub(super) async fn lifecycle_store() -> (
    CoordinationStore,
    WorkspaceId,
    HierarchyPath,
    PolicyRepository,
) {
    lifecycle_store_with_task_count(1).await
}

pub(super) async fn complete_project(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
    project: &HierarchyPath,
    repository: &PolicyRepository,
) {
    for index in 0..16 {
        let action = match store.next_action(workspace, project).await {
            Ok(action) => action,
            Err(LifecycleError::NoEligibleAction(_)) => break,
            Err(error) => panic!("next lifecycle action: {error}"),
        };
        let (context, frozen, authority) =
            prepare_lifecycle_checkout(store, repository, &action, index).await;
        store
            .record_assignment_checkout(action.clone(), frozen.clone(), authority)
            .await
            .expect("assignment checkout");
        let (checked_out, checked_out_frozen) = store
            .current_action_for_request(workspace, &action.target_path, action.generation, &context)
            .await
            .expect("checked-out lifecycle action");
        if action.role == CoordinationRole::Worker {
            record_passed_lifecycle_verification_with_id(
                store,
                workspace,
                repository,
                &checked_out,
                &checked_out_frozen,
                "worker-task-review-only",
            )
            .await;
        } else {
            record_not_applicable_lifecycle_verification(
                store,
                workspace,
                repository,
                &checked_out,
                &checked_out_frozen,
            )
            .await;
        }
        store
            .transition_assignment(
                workspace,
                &action.target_path,
                action.generation,
                &context,
                SubmissionOutcome::Completed,
            )
            .await
            .expect("complete lifecycle action");
        if action.action != StoredActionKind::Implement {
            store
                .transition_assignment(
                    workspace,
                    &action.target_path,
                    action.generation,
                    &context,
                    SubmissionOutcome::Accepted,
                )
                .await
                .expect("accept lifecycle action");
        }
    }
    assert_eq!(
        store
            .lifecycle_status(workspace, project)
            .await
            .expect("completed status")
            .scope
            .expect("project scope")
            .lifecycle_stage,
        LifecycleStageInput::Complete
    );
}

pub(super) async fn lifecycle_store_isolated(
    database_path: &Path,
) -> (
    CoordinationStore,
    WorkspaceId,
    HierarchyPath,
    PolicyRepository,
) {
    lifecycle_store_isolated_with_task_count(database_path, 1).await
}

pub(super) async fn lifecycle_store_isolated_with_task_count(
    database_path: &Path,
    task_count: usize,
) -> (
    CoordinationStore,
    WorkspaceId,
    HierarchyPath,
    PolicyRepository,
) {
    let store = CoordinationStore::open_isolated(database_path)
        .await
        .expect("file-backed coordination store");
    let (store, workspace_id, project, repository) =
        lifecycle_unstarted_store_from(store, task_count, false).await;
    store
        .start_project_lifecycle(&workspace_id, &project)
        .await
        .expect("lifecycle start");
    (store, workspace_id, project, repository)
}

async fn lifecycle_store_with_task_count(
    task_count: usize,
) -> (
    CoordinationStore,
    WorkspaceId,
    HierarchyPath,
    PolicyRepository,
) {
    lifecycle_store_with_task_count_and_dependencies(task_count, task_count > 1).await
}

pub(super) async fn lifecycle_store_with_task_count_and_dependencies(
    task_count: usize,
    has_dependency: bool,
) -> (
    CoordinationStore,
    WorkspaceId,
    HierarchyPath,
    PolicyRepository,
) {
    let (store, workspace_id, project, repository) =
        lifecycle_unstarted_store_with_task_count_and_dependencies(task_count, has_dependency)
            .await;
    store
        .start_project_lifecycle(&workspace_id, &project)
        .await
        .expect("lifecycle start");
    (store, workspace_id, project, repository)
}

pub(super) async fn lifecycle_unstarted_store_with_task_count_and_dependencies(
    task_count: usize,
    has_dependency: bool,
) -> (
    CoordinationStore,
    WorkspaceId,
    HierarchyPath,
    PolicyRepository,
) {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("coordination store");
    lifecycle_unstarted_store_from(store, task_count, has_dependency).await
}

pub(super) async fn lifecycle_unstarted_store_from(
    store: CoordinationStore,
    task_count: usize,
    has_dependency: bool,
) -> (
    CoordinationStore,
    WorkspaceId,
    HierarchyPath,
    PolicyRepository,
) {
    let mut ignore_boundary = |_: &'static str| {};
    Box::pin(lifecycle_unstarted_store_from_observed(
        store,
        task_count,
        has_dependency,
        &mut ignore_boundary,
    ))
    .await
}

pub(super) async fn lifecycle_unstarted_store_from_observed(
    store: CoordinationStore,
    task_count: usize,
    has_dependency: bool,
    observe_boundary: &mut dyn FnMut(&'static str),
) -> (
    CoordinationStore,
    WorkspaceId,
    HierarchyPath,
    PolicyRepository,
) {
    let repository = PolicyRepository::new();
    repository.write_policy(zero_applicable_lifecycle_policy());
    repository.commit("lifecycle policy");
    let canonical_repository = repository
        .path()
        .join(".git")
        .canonicalize()
        .expect("canonical repository identity");
    let canonical_repository =
        CanonicalRepositoryRoot::normalize(canonical_repository.to_string_lossy())
            .expect("canonical repository");
    let workspace_id =
        canonical_projects(&store, canonical_repository.as_str(), &["Reserved project"]).await;
    observe_boundary("project-created");
    let sequence_body = if has_dependency {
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
            NormalizedBootstrapImport::new(
                CommandId::generate(),
                workspace_id.clone(),
                1,
                packet,
                canonical_repository,
            ),
        ))
        .await
        .expect("bootstrap import");
    observe_boundary("planning-imported");
    let project = HierarchyPath::parse("P02").expect("project");
    (store, workspace_id, project, repository)
}

pub(super) async fn accept_initial_imported_planning(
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
    let (checked_out, frozen) = store
        .current_action_for_request(
            workspace_id,
            &action.target_path,
            action.generation,
            &context,
        )
        .await
        .expect("checked-out initial imported planning review");
    record_not_applicable_lifecycle_verification(
        store,
        workspace_id,
        repository,
        &checked_out,
        &frozen,
    )
    .await;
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

pub(super) async fn checkout_lifecycle_action(
    store: &CoordinationStore,
    repository: &PolicyRepository,
    action: super::lifecycle::ActionRecord,
    index: usize,
) -> ContextDigest {
    let (context, frozen, authority) =
        prepare_lifecycle_checkout(store, repository, &action, index).await;
    store
        .record_assignment_checkout(action, frozen, authority)
        .await
        .expect("assignment checkout");
    context
}

pub(super) async fn checkout_verified_lifecycle_action(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
    repository: &PolicyRepository,
    action: super::lifecycle::ActionRecord,
    index: usize,
) -> ContextDigest {
    let context = checkout_lifecycle_action(store, repository, action.clone(), index).await;
    let (checked_out, frozen) = store
        .current_action_for_request(workspace, &action.target_path, action.generation, &context)
        .await
        .expect("checked-out verified lifecycle action");
    if action.role == CoordinationRole::Worker {
        record_passed_lifecycle_verification_with_id(
            store,
            workspace,
            repository,
            &checked_out,
            &frozen,
            "worker-task-review-only",
        )
        .await;
    } else {
        record_not_applicable_lifecycle_verification(
            store,
            workspace,
            repository,
            &checked_out,
            &frozen,
        )
        .await;
    }
    context
}

pub(super) async fn return_lifecycle_action_observed(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
    repository: &PolicyRepository,
    action: super::lifecycle::ActionRecord,
    index: usize,
    observe_boundary: &mut dyn FnMut(&'static str),
) {
    let (context, frozen, authority) =
        prepare_lifecycle_checkout(store, repository, &action, index).await;
    reserve_lifecycle_git_assignment(store, repository, &action, &frozen).await;
    observe_boundary("imported-review-git-reserved");
    store
        .record_assignment_checkout(action.clone(), frozen, authority)
        .await
        .expect("returned assignment checkout");
    observe_boundary("imported-review-checked-out");
    store
        .transition_assignment(
            workspace,
            &action.target_path,
            action.generation,
            &context,
            SubmissionOutcome::Returned,
        )
        .await
        .expect("return lifecycle assignment");
    observe_boundary("imported-review-returned");
}

async fn prepare_lifecycle_checkout(
    store: &CoordinationStore,
    repository: &PolicyRepository,
    action: &super::lifecycle::ActionRecord,
    index: usize,
) -> (
    ContextDigest,
    FrozenAssignmentContext,
    FrozenCoordinatorAuthority,
) {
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
            action,
            &assignment_id,
            &repository_basis,
            &prompt_basis_digest,
        )
        .await
        .expect("frozen assignment authority");
    let context = assignment_authority_context_digest(&authority).expect("authority digest");
    let frozen = FrozenAssignmentContext {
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
    };
    (context, frozen, authority)
}

pub(super) async fn reserve_lifecycle_git_assignment(
    store: &CoordinationStore,
    repository: &PolicyRepository,
    action: &super::lifecycle::ActionRecord,
    frozen: &FrozenAssignmentContext,
) {
    let action_kind = match action.action {
        StoredActionKind::Implement => ActionKind::Implement,
        StoredActionKind::Review => ActionKind::Review,
        StoredActionKind::Verify => ActionKind::Verify,
        StoredActionKind::Generate => ActionKind::Generate,
        StoredActionKind::Publish => ActionKind::Publish,
        StoredActionKind::Complete => unreachable!("complete actions are not checked out"),
    };
    store
        .register_and_checkout_git_assignment(GitCheckoutRequest {
            assignment_id: frozen.assignment_id.clone(),
            workspace_id: action.workspace_id.clone(),
            project_path: action.project_path.clone(),
            target_path: action.target_path.clone(),
            generation: action.generation,
            role: action.role,
            action: action_kind,
            context_digest: frozen.context_digest.clone(),
            planning_snapshot_id: action
                .planning_snapshot_id
                .clone()
                .expect("planning snapshot ID"),
            worktree_root: repository
                .path()
                .canonicalize()
                .expect("canonical worktree"),
            check_policy_digest: frozen.policy_digest.clone(),
            authorized_write_set: AuthorizedWriteSet::new([RepositoryRelativePath::normalize(
                "owned.txt",
            )
            .expect("authorized path")])
            .expect("authorized write set"),
        })
        .await
        .expect("Git assignment checkout");
}

async fn record_passed_lifecycle_verification(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    repository: &PolicyRepository,
    action: &super::lifecycle::ActionRecord,
    frozen: &FrozenAssignmentContext,
) {
    record_passed_lifecycle_verification_with_id(
        store,
        workspace_id,
        repository,
        action,
        frozen,
        "res03-required-check",
    )
    .await;
}

pub(super) async fn record_passed_lifecycle_verification_with_id(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    repository: &PolicyRepository,
    action: &super::lifecycle::ActionRecord,
    frozen: &FrozenAssignmentContext,
    check_id: &str,
) {
    let empty_digest = super::sha256::digest_hex(b"");
    let result = CheckResult {
        id: check_id.to_owned(),
        disposition: CheckDispositionInput::Required,
        class: CheckResultClass::Passed,
        cleanup: super::role::VerificationCleanupState::NotApplicable,
        exit_code: Some(0),
        timed_out: false,
        output_truncated: false,
        stdout: String::new(),
        stderr: String::new(),
        stdout_digest: empty_digest.clone(),
        stderr_digest: empty_digest,
        command: ProcessInvocation {
            provider: "git_integrity".to_owned(),
            executable: "git".to_owned(),
            arguments: vec!["merge-base".to_owned(), "--is-ancestor".to_owned()],
            working_directory: frozen.repository_basis.worktree_root.clone(),
            accepted_blob_id: None,
        },
    };
    let mut bundle = VerificationBundle {
        workspace_id: workspace_id.to_string(),
        path: action.target_path.to_string(),
        generation: action.generation,
        context_digest: frozen.context_digest.as_str().to_owned(),
        planning_snapshot_digest: frozen.snapshot_digest.as_str().to_owned(),
        policy_blob: frozen.policy_blob_id.clone(),
        policy_digest: frozen.policy_digest.as_str().to_owned(),
        workflow_contract_digest: super::workflow::active_workflow()
            .expect("workflow")
            .contract_digest()
            .expect("workflow digest"),
        verification_profile: "task_focused".into(),
        repository_basis: frozen.repository_basis.clone(),
        role: action.role.into(),
        stage: action.stage.into(),
        results: vec![result],
        omitted_checks: Vec::new(),
        selected_passed: true,
        required_check_count: 1,
        required_gate: RequiredGateOutcome::Passed,
        bundle_digest: String::new(),
    };
    bundle.bundle_digest = super::verification::verification_bundle_digest(&bundle)
        .expect("RES-03 verification bundle digest");
    let observation = inspect_worktree(
        repository
            .path()
            .canonicalize()
            .expect("RES-03 canonical worktree"),
    )
    .await
    .expect("RES-03 Git observation");
    store
        .record_verification_bundle(workspace_id, action, frozen, &bundle, &observation)
        .await
        .expect("RES-03 persisted verification evidence");
}

pub(super) async fn record_not_applicable_lifecycle_verification(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    repository: &PolicyRepository,
    action: &super::lifecycle::ActionRecord,
    frozen: &FrozenAssignmentContext,
) {
    let workflow = super::workflow::active_workflow().expect("workflow");
    let mut bundle = VerificationBundle {
        workspace_id: workspace_id.to_string(),
        path: action.target_path.to_string(),
        generation: action.generation,
        context_digest: frozen.context_digest.as_str().to_owned(),
        planning_snapshot_digest: frozen.snapshot_digest.as_str().to_owned(),
        policy_blob: frozen.policy_blob_id.clone(),
        policy_digest: frozen.policy_digest.as_str().to_owned(),
        workflow_contract_digest: workflow.contract_digest().expect("workflow digest"),
        verification_profile: workflow
            .action_verification_profile(action.stage, action.target_path.kind())
            .expect("action verification profile")
            .as_str()
            .to_owned(),
        repository_basis: frozen.repository_basis.clone(),
        role: action.role.into(),
        stage: action.stage.into(),
        results: Vec::new(),
        omitted_checks: Vec::new(),
        selected_passed: false,
        required_check_count: 0,
        required_gate: RequiredGateOutcome::NotApplicable,
        bundle_digest: String::new(),
    };
    bundle.bundle_digest = super::verification::verification_bundle_digest(&bundle)
        .expect("not-applicable verification bundle digest");
    let observation = inspect_worktree(
        repository
            .path()
            .canonicalize()
            .expect("not-applicable canonical worktree"),
    )
    .await
    .expect("not-applicable Git observation");
    store
        .record_verification_bundle(workspace_id, action, frozen, &bundle, &observation)
        .await
        .expect("persisted not-applicable verification evidence");
}

async fn role_event_count(store: &CoordinationStore) -> usize {
    read_role_events(&store.database)
        .await
        .expect("role events")
        .len()
}

#[tokio::test]
async fn current_context_with_stale_generation_is_typed_and_preserves_state() {
    let (store, workspace_id, project, repository) = lifecycle_store().await;
    accept_initial_imported_planning(&store, &workspace_id, &project, &repository).await;
    let original = store
        .next_action(&workspace_id, &project)
        .await
        .expect("implementation action");
    let original_context =
        checkout_lifecycle_action(&store, &repository, original.clone(), 97).await;
    let returned = store
        .transition_assignment(
            &workspace_id,
            &original.target_path,
            original.generation,
            &original_context,
            SubmissionOutcome::Returned,
        )
        .await
        .expect("return original assignment")
        .0;
    let retry = store
        .retry_returned(&returned)
        .await
        .expect("reseed returned assignment");
    let current_context = checkout_lifecycle_action(&store, &repository, retry.clone(), 98).await;
    let before = store
        .assignment_projection_bytes()
        .await
        .expect("assignment projection before stale submission");

    assert!(matches!(
        store
            .transition_assignment(
                &workspace_id,
                &retry.target_path,
                original.generation,
                &current_context,
                SubmissionOutcome::Completed,
            )
            .await,
        Err(LifecycleError::StaleGeneration { expected, observed })
            if expected == retry.generation && observed == original.generation
    ));
    assert_eq!(
        store
            .assignment_projection_bytes()
            .await
            .expect("assignment projection after stale submission"),
        before
    );
    let (current, frozen) = store
        .current_action_for_request(
            &workspace_id,
            &retry.target_path,
            retry.generation,
            &current_context,
        )
        .await
        .expect("current assignment remains available");
    assert_eq!(current.action_id, retry.action_id);
    assert_eq!(frozen.context_digest, current_context);
}

async fn replacement_snapshot_command_with_task_count(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    task_count: usize,
) -> NormalizedPublishSnapshot {
    let section_id = SectionId::generate();
    store
        .execute(&NormalizedCommand::EditDocument(
            NormalizedEditDocument::new(
                CommandId::generate(),
                workspace_id.clone(),
                2,
                HierarchyPath::parse("P02").expect("project path"),
                DocumentEditBatch::new(
                    0,
                    vec![DocumentEditOperation::Insert {
                        section_id,
                        placement: SectionPlacement::root(2).expect("section placement"),
                        content: SectionContent::new(
                            Title::normalize("Replacement").expect("heading"),
                            Body::normalize("Replacement planning body.").expect("body"),
                            SectionKind::Objective,
                        ),
                    }],
                )
                .expect("document edit"),
            ),
        ))
        .await
        .expect("replacement edit");
    store
        .execute(&NormalizedCommand::PublishRevision(
            NormalizedPublishRevision::new(
                CommandId::generate(),
                workspace_id.clone(),
                3,
                HierarchyPath::parse("P02").expect("project path"),
                1,
            ),
        ))
        .await
        .expect("replacement revision");
    let mut revisions = [
        "P02/V02",
        "P02/I01/V01",
        "P02/I01/S01/V01",
        "P02/I01/S01/C01/V01",
    ]
    .into_iter()
    .map(|path| RevisionPath::parse(path).expect("revision path"))
    .collect::<Vec<_>>();
    revisions.extend((1..=task_count).map(|task| {
        RevisionPath::parse(&format!("P02/I01/S01/C01/T{task:02}/V01")).expect("task revision path")
    }));
    NormalizedPublishSnapshot::new(
        CommandId::generate(),
        workspace_id.clone(),
        4,
        HierarchyPath::parse("P02").expect("project path"),
        revisions,
    )
    .expect("replacement snapshot")
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
struct Res03DurableState {
    public: StatusView,
    planning_projection: Vec<u8>,
    hierarchy_projection: Vec<u8>,
    role_projection: Vec<u8>,
    assignment_projection: Vec<u8>,
    planning_event_count: u64,
    role_event_count: usize,
}

impl Res03DurableState {
    async fn capture(
        store: &CoordinationStore,
        workspace_id: &WorkspaceId,
        project: &HierarchyPath,
    ) -> Self {
        Self {
            public: store
                .lifecycle_status(workspace_id, project)
                .await
                .expect("RES-03 normalized public status"),
            planning_projection: store
                .planning_state_bytes()
                .await
                .expect("RES-03 planning projection"),
            hierarchy_projection: store
                .snapshot()
                .await
                .expect("RES-03 hierarchy projection")
                .canonical_bytes()
                .expect("RES-03 canonical hierarchy projection"),
            role_projection: store
                .role_projection_bytes()
                .await
                .expect("RES-03 role projection"),
            assignment_projection: store
                .assignment_projection_bytes()
                .await
                .expect("RES-03 assignment projection"),
            planning_event_count: store.event_count().await.expect("RES-03 planning events"),
            role_event_count: role_event_count(store).await,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
struct Res03FailureEnvelope {
    operation: &'static str,
    target: String,
    code: &'static str,
    retryable: bool,
    path: Option<String>,
    expected_generation: Option<u64>,
    observed_generation: Option<u64>,
    interruption: &'static str,
}

const RES03_REQUEST_ENV: &str = "PISCT_RES03_REQUEST";
const RES03_PRE_ARTIFACT_ENV: &str = "PISCT_RES03_PRE_ARTIFACT";
const RES03_RELEASE_ENV: &str = "PISCT_RES03_RELEASE";
const RES03_OBSERVATION_ENV: &str = "PISCT_RES03_OBSERVATION";
const RES03_REQUEST_SCHEMA: &str = "pisct:test:res03-request:v1";
const RES03_PRE_SCHEMA: &str = "pisct:test:res03-pre:v1";
const RES03_OBSERVATION_SCHEMA: &str = "pisct:test:res03-observation:v1";

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Res03ExecutionRequest {
    schema: String,
    nonce: String,
    case_id: String,
    program_token: String,
    operation: String,
    target: String,
    result_class: String,
    interruption_classification: String,
    interruption_point: String,
}

#[derive(Debug, serde::Serialize)]
struct Res03PreparedArtifact<'a> {
    schema: &'static str,
    nonce: &'a str,
    case_id: &'a str,
    program_token: &'a str,
    pre_state: &'a Res03DurableState,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
struct Res03ObservationArtifact {
    schema: &'static str,
    nonce: String,
    case_id: String,
    program_token: String,
    operation: String,
    target: String,
    result_class: String,
    interruption_classification: String,
    interruption_point: String,
    failure: Res03FailureEnvelope,
    pre_state: Res03DurableState,
    post_state: Res03DurableState,
    retry_state: Res03DurableState,
    retry_planning_event_delta: u64,
    retry_role_event_delta: usize,
    internal_fixture_exists_after_drop: bool,
}

struct Res03Bridge {
    request: Res03ExecutionRequest,
    pre_artifact: PathBuf,
    release: PathBuf,
    observation: PathBuf,
}

impl Res03Bridge {
    fn from_environment() -> Option<Self> {
        let request_path = std::env::var_os(RES03_REQUEST_ENV)?;
        let pre_artifact = PathBuf::from(std::env::var_os(RES03_PRE_ARTIFACT_ENV)?);
        let release = PathBuf::from(std::env::var_os(RES03_RELEASE_ENV)?);
        let observation = PathBuf::from(std::env::var_os(RES03_OBSERVATION_ENV)?);
        let request =
            serde_json::from_slice(&fs::read(&request_path).expect("RES-03 bridge request bytes"))
                .expect("typed RES-03 bridge request");
        Some(Self {
            request,
            pre_artifact,
            release,
            observation,
        })
    }

    fn validate_request(&self) {
        assert_eq!(self.request.schema, RES03_REQUEST_SCHEMA);
        assert!(!self.request.nonce.is_empty());
        assert_eq!(self.request.case_id, "RES-03");
        assert!(!self.request.program_token.is_empty());
        assert_eq!(self.request.operation, "coordinator_publish");
        assert_eq!(self.request.target, "P02");
        assert_eq!(self.request.result_class, "retryable backend failure");
        assert_eq!(
            self.request.interruption_classification,
            "lifecycle.planning_snapshot_proposed"
        );
        assert_eq!(self.request.interruption_point, "before_commit");
    }

    fn publish_pre_state(&self, pre_state: &Res03DurableState) {
        write_res03_artifact(
            &self.pre_artifact,
            &Res03PreparedArtifact {
                schema: RES03_PRE_SCHEMA,
                nonce: &self.request.nonce,
                case_id: &self.request.case_id,
                program_token: &self.request.program_token,
                pre_state,
            },
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            if fs::read(&self.release).ok().as_deref() == Some(self.request.nonce.as_bytes()) {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "RES-03 bridge was not released after pre-state preparation"
            );
            std::thread::park_timeout(std::time::Duration::from_millis(5));
        }
    }

    fn observation(
        &self,
        failure: &Res03FailureEnvelope,
        pre_state: &Res03DurableState,
        post_state: &Res03DurableState,
        retry_state: &Res03DurableState,
        fixture_exists: bool,
    ) -> Res03ObservationArtifact {
        Res03ObservationArtifact {
            schema: RES03_OBSERVATION_SCHEMA,
            nonce: self.request.nonce.clone(),
            case_id: self.request.case_id.clone(),
            program_token: self.request.program_token.clone(),
            operation: self.request.operation.clone(),
            target: self.request.target.clone(),
            result_class: self.request.result_class.clone(),
            interruption_classification: self.request.interruption_classification.clone(),
            interruption_point: self.request.interruption_point.clone(),
            failure: failure.clone(),
            pre_state: pre_state.clone(),
            post_state: post_state.clone(),
            retry_state: retry_state.clone(),
            retry_planning_event_delta: retry_state
                .planning_event_count
                .saturating_sub(post_state.planning_event_count),
            retry_role_event_delta: retry_state
                .role_event_count
                .saturating_sub(post_state.role_event_count),
            internal_fixture_exists_after_drop: fixture_exists,
        }
    }
}

fn write_res03_artifact(path: &Path, value: &impl serde::Serialize) {
    let temporary = path.with_extension("tmp");
    let bytes = serde_json::to_vec(value).expect("canonical RES-03 artifact bytes");
    fs::write(&temporary, bytes).expect("write RES-03 temporary artifact");
    fs::rename(temporary, path).expect("commit RES-03 artifact atomically");
}

async fn prove_res03_proposal_rollback() -> (Res03ObservationArtifact, PathBuf) {
    let bridge = Res03Bridge::from_environment();
    if let Some(bridge) = &bridge {
        bridge.validate_request();
    }
    let (failure, pre_state, post_state, retry_state, fixture_root) = {
        let (store, workspace_id, project, repository) =
            lifecycle_store_with_task_count_and_dependencies(4, false).await;
        accept_initial_imported_planning(&store, &workspace_id, &project, &repository).await;
        let implementation = store
            .next_action(&workspace_id, &project)
            .await
            .expect("RES-03 active implementation");
        assert_eq!(implementation.role, CoordinationRole::Worker);
        assert_eq!(implementation.action, StoredActionKind::Implement);
        assert_eq!(implementation.stage, LifecycleStage::Implementation);
        let identity = repository
            .path()
            .join(".git")
            .canonicalize()
            .expect("RES-03 canonical repository identity");
        let runtime = store
            .workspace_for_repository(&identity.to_string_lossy())
            .await
            .expect("RES-03 repository lookup")
            .expect("RES-03 registered repository");
        let worktree = CanonicalRepositoryRoot::normalize(
            repository
                .path()
                .canonicalize()
                .expect("RES-03 canonical worktree")
                .to_string_lossy(),
        )
        .expect("RES-03 normalized worktree");
        let session = store
            .open_planning_session(
                &workspace_id,
                &project,
                runtime.canonical_repository(),
                &worktree,
            )
            .await
            .expect("RES-03 guarded planning session");
        let session_context =
            ContextDigest::parse(&session.context_digest).expect("RES-03 planning context digest");
        let session_repository_basis = ContentDigest::parse(&session.repository_basis_digest)
            .expect("RES-03 planning repository basis");
        let command = replacement_snapshot_command_with_task_count(&store, &workspace_id, 4).await;
        let pre_state = Res03DurableState::capture(&store, &workspace_id, &project).await;
        let scope = pre_state
            .public
            .scope
            .as_ref()
            .expect("RES-03 scoped status");
        assert_eq!(scope.lifecycle_stage, LifecycleStageInput::Implementation);
        assert!(scope.planning.accepted.is_some());
        assert!(scope.planning.candidate.is_none());
        assert!(scope.planning.interrupted_stage.is_none());
        assert!(scope.actions.iter().any(|action| {
            action.role == super::role::RoleInput::Worker
                && action.action == super::role::ActionInput::Implement
                && action.state == super::role::AssignmentStateInput::Pending
                && action.assignment.is_none()
        }));

        if let Some(bridge) = &bridge {
            bridge.publish_pre_state(&pre_state);
        }

        let error = with_interruption(
            MutationClassification::LifecyclePlanningSnapshotProposed,
            InterruptionPoint::BeforeCommit,
            store.publish_planning_candidate(
                command.clone(),
                &session.session_id,
                session.generation,
                &session_context,
                &session_repository_basis,
            ),
        )
        .await
        .expect_err("RES-03 proposal must fail before commit");
        assert!(
            matches!(error, LifecycleError::Backend(_)),
            "RES-03 private interruption returned {error:?}"
        );
        let failure = lifecycle_error(error).into_failure();
        let observed_failure = Res03FailureEnvelope {
            operation: "coordinator_publish",
            target: project.to_string(),
            code: failure.code,
            retryable: failure.retryable,
            path: failure.path,
            expected_generation: failure.expected_generation,
            observed_generation: failure.observed_generation,
            interruption: "before_commit",
        };
        let post_state = Res03DurableState::capture(&store, &workspace_id, &project).await;
        assert_eq!(post_state.public, pre_state.public);
        assert_eq!(post_state, pre_state);

        store
            .publish_planning_candidate(
                command,
                &session.session_id,
                session.generation,
                &session_context,
                &session_repository_basis,
            )
            .await
            .expect("RES-03 exact retry must perform the first commit");
        let retry_state = Res03DurableState::capture(&store, &workspace_id, &project).await;
        assert_eq!(
            retry_state.planning_event_count,
            post_state.planning_event_count + 1
        );
        assert_eq!(
            retry_state.role_event_count,
            post_state.role_event_count + 2
        );
        let retry_scope = retry_state
            .public
            .scope
            .as_ref()
            .expect("RES-03 retry scope");
        assert_eq!(
            retry_scope.lifecycle_stage,
            LifecycleStageInput::PlanningReview
        );
        assert!(retry_scope.planning.candidate.is_some());

        let fixture_root = repository.path().to_path_buf();
        drop(store);
        drop(repository);
        (
            observed_failure,
            pre_state,
            post_state,
            retry_state,
            fixture_root,
        )
    };
    assert!(
        !fixture_root.exists(),
        "RES-03 retained a fixture after cleanup"
    );
    let artifact = if let Some(bridge) = &bridge {
        let artifact = bridge.observation(
            &failure,
            &pre_state,
            &post_state,
            &retry_state,
            fixture_root.exists(),
        );
        write_res03_artifact(&bridge.observation, &artifact);
        artifact
    } else {
        Res03ObservationArtifact {
            schema: RES03_OBSERVATION_SCHEMA,
            nonce: "standalone".into(),
            case_id: "RES-03".into(),
            program_token: "standalone".into(),
            operation: "coordinator_publish".into(),
            target: "P02".into(),
            result_class: "retryable backend failure".into(),
            interruption_classification: "lifecycle.planning_snapshot_proposed".into(),
            interruption_point: "before_commit".into(),
            failure,
            pre_state,
            post_state,
            retry_state,
            retry_planning_event_delta: 1,
            retry_role_event_delta: 2,
            internal_fixture_exists_after_drop: fixture_root.exists(),
        }
    };
    (artifact, fixture_root)
}

#[tokio::test]
async fn res03_private_execution_emits_observation_artifact() {
    let (artifact, fixture_root) = prove_res03_proposal_rollback().await;

    assert_eq!(artifact.schema, RES03_OBSERVATION_SCHEMA);
    assert_eq!(artifact.case_id, "RES-03");
    assert_eq!(artifact.operation, "coordinator_publish");
    assert_eq!(artifact.target, "P02");
    assert_eq!(artifact.failure.code, "backend_error");
    assert!(artifact.failure.retryable);
    assert_eq!(artifact.failure.interruption, "before_commit");
    assert_eq!(artifact.pre_state, artifact.post_state);
    assert_eq!(artifact.retry_planning_event_delta, 1);
    assert_eq!(artifact.retry_role_event_delta, 2);
    assert!(!artifact.internal_fixture_exists_after_drop);
    assert!(!fixture_root.exists());
}
