use std::{
    ffi::OsStr,
    fs,
    path::{Component, Path, PathBuf},
    process::Command,
};

use serde_json::{Value, json};
use turso::{Builder, Value as TursoValue, transaction::TransactionBehavior};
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
const STRICT_IMPORT_DOCUMENT: &str = "# P01 Imported Fixture\n\n\
## 01. Objective\n\n\
Prove strict manifest v2 import through MCP.\n";
const STRICT_IMPORT_MANIFEST: &str = r#"{"schema_version":"surgeist-agent:coordination:generated-plans-manifest:v2","renderer_version":"surgeist-agent:coordination:planning-renderer:v1","project_path":"P01","project_folder":"plans/P01-imported-fixture","snapshot_content_digest":"sha256:0e493ab9b4135dd24ee2ffe83b9b8c4b3b33ff782e1741b9bfeecf2029aa26c0","retired_allocations":[],"documents":[{"path":"P01","revision_path":"P01/V01","revision_content_digest":"sha256:3eebd073c016d507c4d8c9b2f36bc5596ed27d39dac0fdb372f513fd59d24f94","generated_path":"plans/P01-imported-fixture/P01-imported-fixture-directive.md","generated_digest":"sha256:1775d7aa5f3366079a15250392c6a2d84b7377f15555fc0ccc8ace766c3df703","sections":[{"number":"01","kind":"objective","heading":"Objective","body":"Prove strict manifest v2 import through MCP."}]}],"files":[{"path":"plans/P01-imported-fixture/P01-imported-fixture-directive.md","digest":"sha256:1775d7aa5f3366079a15250392c6a2d84b7377f15555fc0ccc8ace766c3df703"}]}"#;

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

    pub(crate) fn repository(&self) -> &Path {
        &self.repository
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

    pub(crate) fn add_repository(&self, label: &str) -> Result<PathBuf, String> {
        if label.is_empty()
            || !label
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        {
            return Err(format!(
                "fixture repository label is not confined: {label:?}"
            ));
        }
        let repository = self.root.join("repositories").join(label);
        fs::create_dir_all(&repository).map_err(|error| {
            format!(
                "failed to create fixture repository {}: {error}",
                repository.display()
            )
        })?;
        Self::initialize_repository_at(&repository)?;
        repository.canonicalize().map_err(|error| {
            format!(
                "failed to canonicalize fixture repository {}: {error}",
                repository.display()
            )
        })
    }

    pub(crate) fn install_strict_import_packet(&self) -> Result<String, String> {
        let folder = self.repository.join("plans/P01-imported-fixture");
        fs::create_dir_all(&folder)
            .map_err(|error| format!("failed to create strict import fixture: {error}"))?;
        fs::write(
            folder.join("P01-imported-fixture-directive.md"),
            STRICT_IMPORT_DOCUMENT,
        )
        .map_err(|error| format!("failed to write strict import document: {error}"))?;
        fs::write(folder.join("manifest.json"), STRICT_IMPORT_MANIFEST)
            .map_err(|error| format!("failed to write strict import manifest: {error}"))?;
        self.git(["add", "--", "plans/P01-imported-fixture"])?;
        self.git(["commit", "-m", "add strict import fixture"])?;
        self.head()
    }

    pub(crate) fn bind_project_to_repository(
        &self,
        target_workspace: &str,
        project_path: &str,
        repository: &Path,
    ) -> Result<(), String> {
        let database = self.database.clone();
        let repository_root = Self::repository_directory(repository)?;
        let repository_root = repository_root
            .to_str()
            .ok_or_else(|| "fixture repository directory is not UTF-8".to_owned())?
            .to_owned();
        let target_workspace = target_workspace.to_owned();
        let project_path = project_path.to_owned();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|error| format!("failed to build fixture Turso runtime: {error}"))?;
        runtime.block_on(async move {
            let database_text = database
                .to_str()
                .ok_or_else(|| "fixture database path is not UTF-8".to_owned())?;
            let database = Builder::new_local(database_text)
                .build()
                .await
                .map_err(|error| format!("failed to open fixture Turso database: {error}"))?;
            let mut connection = database
                .connect()
                .map_err(|error| format!("failed to connect fixture Turso database: {error}"))?;
            let transaction = connection
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .await
                .map_err(|error| format!("failed to begin fixture binding transaction: {error}"))?;
            let mut rows = transaction
                .query(
                    "SELECT runtime.workspace_id, entity.entity_id
                     FROM coordination_workspace_runtime runtime
                     JOIN coordination_entity_projection entity
                       ON entity.workspace_id = runtime.workspace_id
                     WHERE runtime.provenance_key = ?
                       AND entity.canonical_path = ?
                       AND entity.kind = 'project'
                       AND entity.archived = 0
                     LIMIT 2",
                    vec![
                        TursoValue::Text(target_workspace.clone()),
                        TursoValue::Text(project_path.clone()),
                    ],
                )
                .await
                .map_err(|error| format!("failed to resolve fixture target project: {error}"))?;
            let row = rows
                .next()
                .await
                .map_err(|error| format!("failed to read fixture target project: {error}"))?
                .ok_or_else(|| {
                    format!("fixture target project {target_workspace}/{project_path} is absent")
                })?;
            let workspace_id = row
                .get::<String>(0)
                .map_err(|error| format!("fixture workspace ID is invalid: {error}"))?;
            let entity_id = row
                .get::<String>(1)
                .map_err(|error| format!("fixture project entity ID is invalid: {error}"))?;
            if rows
                .next()
                .await
                .map_err(|error| format!("failed to check fixture target ambiguity: {error}"))?
                .is_some()
            {
                return Err("fixture target project authority is ambiguous".to_owned());
            }
            drop(rows);

            let mut binding = transaction
                .query(
                    "SELECT 1
                     FROM coordination_project_repository_projection
                     WHERE project_entity_id = ?
                     LIMIT 1",
                    vec![TursoValue::Text(entity_id.clone())],
                )
                .await
                .map_err(|error| format!("failed to inspect fixture project binding: {error}"))?;
            let already_bound = binding
                .next()
                .await
                .map_err(|error| format!("failed to read fixture project binding: {error}"))?
                .is_some();
            drop(binding);
            if !already_bound {
                return Err(format!(
                    "fixture target project {target_workspace}/{project_path} has no source binding"
                ));
            }
            let repository_id = Uuid::now_v7().to_string();
            // Root lowering owns this cross-workspace repository prerequisite.
            // T08 seeds only that projection, then exercises the fresh stdio boundary.
            let deleted = transaction
                .execute(
                    "DELETE FROM coordination_project_repository_projection
                     WHERE project_entity_id = ?",
                    vec![TursoValue::Text(entity_id.clone())],
                )
                .await
                .map_err(|error| {
                    format!("failed to clear fixture project repository binding: {error}")
                })?;
            if deleted != 1 {
                return Err(format!(
                    "fixture project binding deletion changed {deleted} rows instead of one"
                ));
            }
            transaction
                .execute(
                    "INSERT INTO coordination_repository_projection (
                        repository_id, workspace_id, canonical_root
                     ) VALUES (?, ?, ?)",
                    vec![
                        TursoValue::Text(repository_id.clone()),
                        TursoValue::Text(workspace_id),
                        TursoValue::Text(repository_root),
                    ],
                )
                .await
                .map_err(|error| {
                    format!("failed to insert fixture repository authority: {error}")
                })?;
            transaction
                .execute(
                    "INSERT INTO coordination_project_repository_projection (
                        project_entity_id, repository_id
                     ) VALUES (?, ?)",
                    vec![TursoValue::Text(entity_id), TursoValue::Text(repository_id)],
                )
                .await
                .map_err(|error| format!("failed to install fixture project authority: {error}"))?;
            transaction
                .commit()
                .await
                .map_err(|error| format!("failed to commit fixture project authority: {error}"))
        })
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
        Self::initialize_repository_at(&self.repository)
    }

    fn initialize_repository_at(repository: &Path) -> Result<String, String> {
        Self::git_at(repository, ["init", "--initial-branch=main"])?;
        Self::git_at(repository, ["config", "user.name", "Surgeist Conformance"])?;
        Self::git_at(
            repository,
            ["config", "user.email", "conformance@example.invalid"],
        )?;
        fs::create_dir_all(repository.join(".surgeist"))
            .map_err(|error| format!("failed to create fixture policy directory: {error}"))?;
        fs::write(repository.join(".surgeist/checks.json"), CHECK_POLICY)
            .map_err(|error| format!("failed to write fixture check policy: {error}"))?;
        fs::write(
            repository.join("AGENTS.md"),
            "# Conformance Fixture\n\nUse the supplied assignment contract.\n",
        )
        .map_err(|error| format!("failed to write fixture AGENTS.md: {error}"))?;
        fs::write(repository.join("fixture.txt"), "accepted basis\n")
            .map_err(|error| format!("failed to write fixture content: {error}"))?;
        Self::git_at(repository, ["add", "--", "."])?;
        Self::git_at(repository, ["commit", "-m", "test fixture"])?;
        let output = Self::git_at(repository, ["rev-parse", "HEAD"])?;
        String::from_utf8(output)
            .map(|head| head.trim().to_owned())
            .map_err(|error| format!("fixture HEAD is not UTF-8: {error}"))
    }

    fn git<I, S>(&self, arguments: I) -> Result<Vec<u8>, String>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        Self::git_at(&self.repository, arguments)
    }

    fn git_at<I, S>(repository: &Path, arguments: I) -> Result<Vec<u8>, String>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let output = Command::new("git")
            .args(arguments)
            .current_dir(repository)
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

    fn repository_directory(repository: &Path) -> Result<PathBuf, String> {
        let output = Self::git_at(
            repository,
            ["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )?;
        let path = String::from_utf8(output)
            .map_err(|error| format!("fixture Git common directory is not UTF-8: {error}"))?;
        PathBuf::from(path.trim()).canonicalize().map_err(|error| {
            format!("failed to canonicalize fixture Git common directory: {error}")
        })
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
