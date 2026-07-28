use std::{
    ffi::OsStr,
    fs,
    path::{Component, Path, PathBuf},
    process::Command,
};

use serde_json::{Value, json};
use uuid::Uuid;

use super::metrics::ScenarioMetrics;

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
    retain_failures: bool,
    failed: bool,
    cleanup_metrics: ScenarioMetrics,
}

impl ScenarioFixture {
    pub(super) fn new(label: &str, cleanup_metrics: ScenarioMetrics) -> Result<Self, String> {
        let retain_failures = match std::env::var("SURGEIST_CONFORMANCE_RETAIN_FAILURES") {
            Ok(value) if value == "1" => true,
            Ok(value) => {
                return Err(format!(
                    "SURGEIST_CONFORMANCE_RETAIN_FAILURES must be exactly 1 when set, got {value:?}"
                ));
            }
            Err(std::env::VarError::NotPresent) => false,
            Err(error) => {
                return Err(format!(
                    "SURGEIST_CONFORMANCE_RETAIN_FAILURES is not valid Unicode: {error}"
                ));
            }
        };
        Self::new_with_retention(label, retain_failures, cleanup_metrics)
    }

    pub(super) fn new_with_retention(
        label: &str,
        retain_failures: bool,
        cleanup_metrics: ScenarioMetrics,
    ) -> Result<Self, String> {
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
            retain_failures,
            failed: false,
            cleanup_metrics,
        };
        fixture.initial_commit = match fixture.initialize_repository() {
            Ok(commit) => commit,
            Err(error) => {
                fixture.failed = true;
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

    pub(super) fn metrics(&self) -> ScenarioMetrics {
        self.cleanup_metrics.clone()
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
        let process_live = self.cleanup_metrics.snapshot().process_live;
        if process_live > 0 {
            self.failed = true;
            return Err(format!(
                "refusing to remove fixture {} while process_live={process_live}",
                self.root.display()
            ));
        }
        if let Err(error) = self.remove_root() {
            self.failed = true;
            return Err(error);
        }
        self.cleaned = true;
        Ok(root)
    }

    pub(crate) fn retain_on_failure(&mut self) {
        self.failed = true;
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
        if self.cleaned {
            return;
        }
        if self.retain_failures && (self.failed || std::thread::panicking()) {
            eprintln!(
                "SURGEIST_CONFORMANCE_RETAINED path={} regular_file_bytes={} reason=failure",
                self.root.display(),
                regular_file_bytes(&self.root)
            );
            return;
        }
        let process_live = self.cleanup_metrics.snapshot().process_live;
        if process_live > 0 {
            eprintln!(
                "SURGEIST_CONFORMANCE_RETAINED path={} regular_file_bytes={} \
reason=process_reaper_pending process_live={process_live}",
                self.root.display(),
                regular_file_bytes(&self.root)
            );
            return;
        }
        if let Err(error) = self.remove_root() {
            eprintln!(
                "SURGEIST_CONFORMANCE_CLEANUP_FAILED path={} error={error}",
                self.root.display()
            );
        }
    }
}

fn regular_file_bytes(root: &Path) -> u64 {
    let mut total = 0_u64;
    let mut pending = vec![root.to_owned()];
    while let Some(directory) = pending.pop() {
        let Ok(entries) = fs::read_dir(directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(metadata) = fs::symlink_metadata(&path) else {
                continue;
            };
            if metadata.is_dir() {
                pending.push(path);
            } else if metadata.is_file() {
                total = total.saturating_add(metadata.len());
            }
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::ScenarioFixture;
    use crate::conformance::metrics::ScenarioMetrics;

    #[test]
    fn retention_keeps_only_a_marked_failed_fixture() {
        let mut fixture =
            ScenarioFixture::new_with_retention("retained-failure", true, ScenarioMetrics::new())
                .expect("fixture");
        let root = fixture.root().to_owned();
        fixture.retain_on_failure();
        drop(fixture);

        assert!(root.exists(), "marked failed fixture was removed");
        fs::remove_dir_all(root).expect("remove retained test fixture");
    }

    #[test]
    fn successful_cleanup_ignores_failure_retention_setting() {
        let fixture =
            ScenarioFixture::new_with_retention("retained-success", true, ScenarioMetrics::new())
                .expect("fixture");
        let root = fixture.cleanup().expect("successful cleanup");

        assert!(!root.exists(), "successful fixture was retained");
    }

    #[test]
    fn pending_background_reaper_forces_reportable_retention() {
        let metrics = ScenarioMetrics::new();
        let fixture = ScenarioFixture::new_with_retention("pending-reaper", false, metrics.clone())
            .expect("fixture");
        let root = fixture.root().to_owned();
        metrics.process_started();
        drop(fixture);

        assert!(
            root.exists(),
            "fixture was removed while a process was live"
        );
        metrics.process_stopped();
        fs::remove_dir_all(root).expect("remove retained pending-reaper fixture");
    }

    #[test]
    fn explicit_cleanup_rejects_a_pending_background_reaper() {
        let metrics = ScenarioMetrics::new();
        let fixture =
            ScenarioFixture::new_with_retention("pending-cleanup", false, metrics.clone())
                .expect("fixture");
        let root = fixture.root().to_owned();
        metrics.process_started();

        let error = fixture.cleanup().expect_err("live-process cleanup");

        assert!(error.contains("process_live=1"), "{error}");
        assert!(root.exists(), "rejected cleanup removed the fixture");
        metrics.process_stopped();
        fs::remove_dir_all(root).expect("remove retained pending-cleanup fixture");
    }
}
