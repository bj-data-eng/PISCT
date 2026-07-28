use std::{
    ffi::OsStr,
    fs,
    path::{Component, Path, PathBuf},
    process::Command,
};

use serde_json::{Value, json};
use uuid::Uuid;

const CHECK_POLICY: &str = r#"{
  "schema": 1,
  "checks": [
    {
      "id": "git-connectivity",
      "provider": {
        "kind": "git_integrity",
        "operation": "object_connectivity"
      },
      "roles": ["coordinator", "worker", "reviewer"],
      "stages": ["implementation", "task_review", "holistic_cycle_review"],
      "disposition": "required",
      "working_directory": {
        "kind": "repository_root"
      },
      "timeout_ms": 10000,
      "output_limit_bytes": 65536
    }
  ]
}"#;

#[derive(Debug)]
pub(crate) struct ScenarioFixture {
    root: PathBuf,
    database: PathBuf,
    repository: PathBuf,
    initial_commit: String,
    cleaned: bool,
}

impl ScenarioFixture {
    pub(crate) fn new(label: &str) -> Result<Self, String> {
        let root = std::env::temp_dir().join(format!(
            "surgeist-mcp-conformance-{label}-{}",
            Uuid::now_v7()
        ));
        fs::create_dir(&root).map_err(|error| {
            format!("failed to create fixture root {}: {error}", root.display())
        })?;
        let database = root.join("runtime").join("coordination.db");
        fs::create_dir_all(
            database
                .parent()
                .ok_or_else(|| "fixture database has no parent".to_owned())?,
        )
        .map_err(|error| format!("failed to create runtime directory: {error}"))?;
        let repository = root.join("repository");
        fs::create_dir(&repository)
            .map_err(|error| format!("failed to create fixture repository: {error}"))?;
        let mut fixture = Self {
            root,
            database,
            repository,
            initial_commit: String::new(),
            cleaned: false,
        };
        fixture.initial_commit = match fixture.initialize_repository() {
            Ok(commit) => commit,
            Err(error) => {
                let _ = fixture.remove_root();
                return Err(error);
            }
        };
        fixture.repository = fixture
            .repository
            .canonicalize()
            .map_err(|error| format!("failed to canonicalize fixture repository: {error}"))?;
        Ok(fixture)
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn database(&self) -> &Path {
        &self.database
    }

    pub(crate) fn initial_commit(&self) -> &str {
        &self.initial_commit
    }

    pub(crate) fn caller_metadata(&self) -> Value {
        Self::metadata_for(&self.repository)
    }

    pub(crate) fn metadata_for(worktree: &Path) -> Value {
        json!({
            "x-codex-turn-metadata": {
                "workspace_kind": "project",
                "workspaces": {
                    worktree.to_string_lossy().into_owned(): {}
                }
            }
        })
    }

    pub(crate) fn head(&self) -> Result<String, String> {
        let output = self.git(["rev-parse", "HEAD"])?;
        String::from_utf8(output)
            .map(|head| head.trim().to_owned())
            .map_err(|error| format!("fixture HEAD is not UTF-8: {error}"))
    }

    pub(crate) fn commit_file(
        &self,
        relative_path: &Path,
        body: &str,
        message: &str,
    ) -> Result<String, String> {
        if relative_path.is_absolute()
            || relative_path
                .components()
                .any(|component| !matches!(component, Component::Normal(_)))
        {
            return Err(format!(
                "fixture commit path is not confined: {}",
                relative_path.display()
            ));
        }
        let target = self.repository.join(relative_path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| format!("failed to create fixture file parent: {error}"))?;
        }
        fs::write(&target, body)
            .map_err(|error| format!("failed to write fixture implementation: {error}"))?;
        let relative_text = relative_path
            .to_str()
            .ok_or_else(|| "fixture commit path is not UTF-8".to_owned())?;
        self.git(["add", "--", relative_text])?;
        self.git(["commit", "-m", message])?;
        self.head()
    }

    pub(crate) fn add_linked_worktree(&self, label: &str) -> Result<PathBuf, String> {
        let worktree = self.root.join("worktrees").join(label);
        let parent = worktree
            .parent()
            .ok_or_else(|| "linked worktree has no parent".to_owned())?;
        fs::create_dir_all(parent)
            .map_err(|error| format!("failed to create linked-worktree directory: {error}"))?;
        let branch = format!("conformance-{label}");
        let worktree_text = worktree
            .to_str()
            .ok_or_else(|| "linked-worktree path is not UTF-8".to_owned())?;
        self.git(["worktree", "add", "-b", branch.as_str(), worktree_text])?;
        worktree
            .canonicalize()
            .map_err(|error| format!("failed to canonicalize linked worktree: {error}"))
    }

    pub(crate) fn cleanup(mut self) -> Result<PathBuf, String> {
        let root = self.root.clone();
        self.remove_root()?;
        self.cleaned = true;
        Ok(root)
    }

    fn initialize_repository(&self) -> Result<String, String> {
        self.git(["init", "--initial-branch=main"])?;
        self.git(["config", "user.name", "Surgeist Conformance"])?;
        self.git(["config", "user.email", "conformance@example.invalid"])?;
        fs::create_dir_all(self.repository.join(".surgeist"))
            .map_err(|error| format!("failed to create fixture policy directory: {error}"))?;
        fs::write(self.repository.join(".surgeist/checks.json"), CHECK_POLICY)
            .map_err(|error| format!("failed to write fixture check policy: {error}"))?;
        fs::write(
            self.repository.join("AGENTS.md"),
            "# Conformance Fixture\n\nUse the supplied assignment contract.\n",
        )
        .map_err(|error| format!("failed to write fixture AGENTS.md: {error}"))?;
        fs::write(self.repository.join("fixture.txt"), "accepted basis\n")
            .map_err(|error| format!("failed to write fixture content: {error}"))?;
        self.git(["add", "--", "."])?;
        self.git(["commit", "-m", "test fixture"])?;
        self.head()
    }

    fn git<I, S>(&self, arguments: I) -> Result<Vec<u8>, String>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let output = Command::new("git")
            .args(arguments)
            .current_dir(&self.repository)
            .output()
            .map_err(|error| format!("failed to start fixture Git: {error}"))?;
        if !output.status.success() {
            return Err(format!(
                "fixture Git failed as {}: {}",
                output.status,
                String::from_utf8_lossy(&output.stderr)
            ));
        }
        Ok(output.stdout)
    }

    fn remove_root(&self) -> Result<(), String> {
        fs::remove_dir_all(&self.root)
            .map_err(|error| format!("failed to remove fixture {}: {error}", self.root.display()))
    }
}

impl Drop for ScenarioFixture {
    fn drop(&mut self) {
        if !self.cleaned {
            let _ = self.remove_root();
        }
    }
}
