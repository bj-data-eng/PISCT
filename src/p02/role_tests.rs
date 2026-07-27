use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use super::{
    check_policy::{CheckPolicy, CheckProvider, load_accepted_policy},
    domain::{
        AuthoredCreateWorkspace, AuthoredRegisterProject, CommandId, GitObjectId,
        NormalizedCommand, WorkspaceId,
    },
    lifecycle::LifecycleError,
    mcp::{P02_TOOL_NAMES, P02Service},
    path::HierarchyPath,
    store::P02Store,
    verification::mapped_process,
};

#[test]
fn role_router_exposes_only_the_final_p02_inventory() {
    let expected = [
        "admin_correct",
        "admin_import",
        "admin_purge",
        "commit_validate",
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
        "reviewer_prompt",
        "reviewer_verify",
        "worker_prompt",
        "worker_verify",
    ]
    .into_iter()
    .collect::<BTreeSet<_>>();

    assert_eq!(
        P02_TOOL_NAMES.into_iter().collect::<BTreeSet<_>>(),
        expected
    );
    assert_eq!(
        P02Service::declared_tool_names()
            .into_iter()
            .collect::<BTreeSet<_>>(),
        expected
    );
}

#[test]
fn check_policy_denies_unknown_fields_and_duplicate_ids() {
    let unknown = br#"{
        "schema": 1,
        "checks": [],
        "command": "cargo test"
    }"#;
    assert!(CheckPolicy::parse(unknown).is_err());

    let duplicate = br#"{
        "schema": 1,
        "checks": [
            {
                "id": "test",
                "provider": {
                    "kind": "cargo",
                    "operation": "test",
                    "all_targets": true,
                    "release": false,
                    "offline": true,
                    "locked": true,
                    "binary": null,
                    "deny_warnings": false,
                    "forbid_unsafe": false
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
                    "operation": "worktree_clean"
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
    assert!(CheckPolicy::parse(duplicate).is_err());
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

#[test]
fn every_process_provider_maps_to_fixed_non_shell_arguments() {
    let policy = CheckPolicy::parse(include_bytes!("../../.surgeist/checks.json"))
        .expect("repository check policy");
    let mut commands = BTreeMap::new();
    for check in policy.checks() {
        if matches!(check.provider(), CheckProvider::GeneratedPlans { .. }) {
            continue;
        }
        let invocation = mapped_process(
            check.provider(),
            Path::new("/tmp/repository"),
            "0123456789012345678901234567890123456789",
        )
        .expect("fixed provider mapping");
        assert!(!matches!(
            invocation.executable.as_str(),
            "sh" | "bash" | "zsh" | "/bin/sh" | "/bin/bash" | "/bin/zsh"
        ));
        commands.insert(check.id(), invocation);
    }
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
}

#[tokio::test]
async fn role_lifecycle_rebuild_selects_the_same_action() {
    let store = P02Store::open_memory().await.expect("P02 store");
    let workspace_id = WorkspaceId::generate();
    store
        .execute(&NormalizedCommand::CreateWorkspace(
            AuthoredCreateWorkspace {
                command_id: CommandId::generate().to_string(),
                workspace_id: workspace_id.to_string(),
                title: "Role replay".into(),
                expected_workspace_sequence: 0,
            }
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
        .bind_workspace(
            &workspace_id,
            "role-replay",
            &WorkspaceId::generate().to_string(),
            "/tmp/p02-role-replay",
            &project,
        )
        .await
        .expect("workspace runtime");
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
    assert!(
        store
            .workspace_for_key("role-replay")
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
