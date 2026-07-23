use rmcp::schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::model::{EntityKind, EventRecord, RevisionOwnerKind, TaskStatus};

pub(crate) const IMPORT_FORMAT_VERSION: u32 = 2;

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct PreviewRepositoryHistoryImportRequest {
    /// Explicit target workspace. No workspace is inferred from a repository path.
    pub workspace_id: String,
    /// Complete authored hierarchy and attribution manifest.
    pub manifest: AuthoredRepositoryHistoryImport,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct ApplyRepositoryHistoryImportRequest {
    pub command_id: String,
    pub workspace_id: String,
    pub actor_workspace_id: Option<String>,
    pub expected_workspace_sequence: i64,
    /// Exact digest returned by preview for this manifest and workspace cursor.
    pub preview_digest: String,
    /// The original authored manifest is resolved again inside the apply transaction.
    pub manifest: AuthoredRepositoryHistoryImport,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AuthoredRepositoryHistoryImport {
    /// Import format version. The only accepted value is currently 2.
    pub format_version: u32,
    /// Projects and their complete nested planning hierarchy in deterministic order.
    pub projects: Vec<HistoryProjectInput>,
    /// Current Git attributions to create or match after hierarchy resolution.
    #[serde(default)]
    pub git_commits: Vec<HistoryGitCommitInput>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ImportAction {
    /// Require absence and create the declared value.
    Create,
    /// Require an existing value with exactly the declared immutable and mutable fields.
    Match,
    /// Require an existing value and replace its declared mutable fields.
    Update,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HistoryProjectInput {
    pub action: ImportAction,
    /// Current canonical path for match or update. Omit for create.
    pub current_path: Option<String>,
    /// Desired canonical project path.
    pub path: String,
    pub title: String,
    pub repository: String,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub spec_revisions: Vec<HistorySpecRevisionInput>,
    #[serde(default)]
    pub initiatives: Vec<HistoryInitiativeInput>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HistoryInitiativeInput {
    pub action: ImportAction,
    /// Current canonical initiative path for match or update. Omit for create.
    pub current_path: Option<String>,
    /// Desired canonical initiative path.
    pub path: String,
    pub title: String,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub spec_revisions: Vec<HistorySpecRevisionInput>,
    #[serde(default)]
    pub sequences: Vec<HistorySequenceInput>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HistorySpecRevisionInput {
    pub action: ImportAction,
    pub revision_path: String,
    pub artifact_uri: String,
    pub artifact_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HistorySequenceInput {
    pub action: ImportAction,
    /// Current canonical sequence path for match or update. Omit for create.
    pub current_path: Option<String>,
    /// Desired canonical sequence path.
    pub path: String,
    pub title: String,
    pub spec_revision_path: String,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub cycles: Vec<HistoryCycleInput>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HistoryCycleInput {
    pub action: ImportAction,
    /// Current canonical cycle path for match or update. Omit for create.
    pub current_path: Option<String>,
    /// Desired canonical cycle path.
    pub path: String,
    pub title: String,
    pub spec_revision_path: String,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub tasks: Vec<HistoryTaskInput>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HistoryTaskInput {
    pub action: ImportAction,
    /// Current canonical task path for match or update. Omit for create.
    pub current_path: Option<String>,
    /// Desired canonical task path.
    pub path: String,
    pub title: String,
    pub state: ImportedTaskState,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub depends_on: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ImportedTaskState {
    Pending,
    Completed,
}

impl ImportedTaskState {
    pub(crate) const fn task_status(self) -> TaskStatus {
        match self {
            Self::Pending => TaskStatus::Pending,
            Self::Completed => TaskStatus::Completed,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HistoryGitCommitInput {
    pub action: ImportAction,
    /// Canonical hierarchy path receiving this current attribution.
    pub target_path: String,
    pub repository: String,
    pub commit_sha: String,
    #[serde(default)]
    pub source: GitSourceMetadata,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct GitSourceMetadata {
    pub author_time_ms: Option<i64>,
    pub committer_time_ms: Option<i64>,
    pub source_time_ms: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ImportOperation {
    Create,
    Reuse,
    Update,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum ResolvedRepositoryHistoryOperation {
    Entity {
        operation: ImportOperation,
        entity: ResolvedImportEntity,
    },
    SpecRevision {
        operation: ImportOperation,
        spec_revision: ResolvedImportSpecRevision,
    },
    TaskDependencies {
        operation: ImportOperation,
        task_id: String,
        task_path: String,
        depends_on_task_ids: Vec<String>,
        depends_on_paths: Vec<String>,
    },
    GitCommit {
        operation: ImportOperation,
        attribution: ResolvedImportGitCommit,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ResolvedImportEntity {
    pub entity_kind: EntityKind,
    pub entity_id: String,
    pub parent_id: Option<String>,
    pub code: String,
    pub ordinal: u32,
    pub title: String,
    pub path: String,
    pub repository: Option<String>,
    pub spec_revision_id: Option<String>,
    pub spec_revision_path: Option<String>,
    pub task_status: Option<TaskStatus>,
    pub archived: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ResolvedImportSpecRevision {
    pub spec_revision_id: String,
    pub project_id: String,
    pub owner_kind: RevisionOwnerKind,
    pub owner_id: String,
    pub path: String,
    pub revision: String,
    pub artifact_uri: String,
    pub artifact_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ResolvedImportGitCommit {
    pub entity_kind: EntityKind,
    pub entity_id: String,
    pub target_path: String,
    pub repository: String,
    pub commit_sha: String,
    pub source: GitSourceMetadata,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ImportEffectCounts {
    pub entities_created: u32,
    pub entities_reused: u32,
    pub entities_updated: u32,
    pub revisions_created: u32,
    pub revisions_reused: u32,
    pub dependency_sets_created: u32,
    pub dependency_sets_reused: u32,
    pub dependency_sets_updated: u32,
    pub git_commits_created: u32,
    pub git_commits_reused: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ResolvedRepositoryHistoryImport {
    pub format_version: u32,
    pub operations: Vec<ResolvedRepositoryHistoryOperation>,
    pub effects: ImportEffectCounts,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RepositoryHistoryImportPlan {
    pub format_version: u32,
    pub operations: Vec<RepositoryHistoryImportPlanOperation>,
    pub effects: ImportEffectCounts,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RepositoryHistoryImportPlanOperation {
    Entity {
        operation: ImportOperation,
        entity_kind: EntityKind,
        path: String,
        title: String,
        repository: Option<String>,
        spec_revision_path: Option<String>,
        task_status: Option<TaskStatus>,
        archived: bool,
    },
    SpecRevision {
        operation: ImportOperation,
        revision_path: String,
        artifact_uri: String,
        artifact_digest: String,
    },
    TaskDependencies {
        operation: ImportOperation,
        task_path: String,
        depends_on: Vec<String>,
    },
    GitCommit {
        operation: ImportOperation,
        target_path: String,
        repository: String,
        commit_sha: String,
        source: GitSourceMetadata,
    },
}

impl ResolvedRepositoryHistoryImport {
    pub(crate) fn public_plan(&self) -> RepositoryHistoryImportPlan {
        let operations = self
            .operations
            .iter()
            .map(|operation| match operation {
                ResolvedRepositoryHistoryOperation::Entity { operation, entity } => {
                    RepositoryHistoryImportPlanOperation::Entity {
                        operation: *operation,
                        entity_kind: entity.entity_kind,
                        path: entity.path.clone(),
                        title: entity.title.clone(),
                        repository: entity.repository.clone(),
                        spec_revision_path: entity.spec_revision_path.clone(),
                        task_status: entity.task_status,
                        archived: entity.archived,
                    }
                }
                ResolvedRepositoryHistoryOperation::SpecRevision {
                    operation,
                    spec_revision,
                } => RepositoryHistoryImportPlanOperation::SpecRevision {
                    operation: *operation,
                    revision_path: spec_revision.path.clone(),
                    artifact_uri: spec_revision.artifact_uri.clone(),
                    artifact_digest: spec_revision.artifact_digest.clone(),
                },
                ResolvedRepositoryHistoryOperation::TaskDependencies {
                    operation,
                    task_path,
                    depends_on_paths,
                    ..
                } => RepositoryHistoryImportPlanOperation::TaskDependencies {
                    operation: *operation,
                    task_path: task_path.clone(),
                    depends_on: depends_on_paths.clone(),
                },
                ResolvedRepositoryHistoryOperation::GitCommit {
                    operation,
                    attribution,
                } => RepositoryHistoryImportPlanOperation::GitCommit {
                    operation: *operation,
                    target_path: attribution.target_path.clone(),
                    repository: attribution.repository.clone(),
                    commit_sha: attribution.commit_sha.clone(),
                    source: attribution.source.clone(),
                },
            })
            .collect();
        RepositoryHistoryImportPlan {
            format_version: self.format_version,
            operations,
            effects: self.effects.clone(),
        }
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ImportIssueCode {
    UnknownWorkspace,
    InvalidFormatVersion,
    InvalidField,
    InvalidPath,
    UnknownEntity,
    AmbiguousEntity,
    ArchivedEntity,
    WrongEntityKind,
    CrossWorkspaceEntity,
    ActionConflict,
    DuplicateCode,
    DuplicateOrdinal,
    DuplicateRepository,
    InvalidRevision,
    InvalidDependency,
    UnknownRepository,
    RepositoryUnavailable,
    RepositoryMismatch,
    MalformedGitObject,
    MissingGitObject,
    NonCommitGitObject,
    GitProcessFailure,
    DuplicateGitAttribution,
    StaleWorkspaceCursor,
    PreviewDigestMismatch,
    IdempotencyConflict,
    TransactionFailure,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ImportIssue {
    pub code: ImportIssueCode,
    pub location: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct RepositoryHistoryImportPreview {
    pub workspace_id: String,
    pub based_on_workspace_sequence: i64,
    pub applicable: bool,
    pub preview_digest: Option<String>,
    pub plan: Option<RepositoryHistoryImportPlan>,
    pub effects: ImportEffectCounts,
    pub issues: Vec<ImportIssue>,
    #[serde(skip)]
    pub(crate) resolved: Option<ResolvedRepositoryHistoryImport>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct RepositoryHistoryImportPreviewResult {
    pub workspace_id: String,
    pub based_on_workspace_sequence: i64,
    pub preview_digest: String,
    pub plan: RepositoryHistoryImportPlan,
    pub effects: ImportEffectCounts,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct RepositoryHistoryImportResult {
    pub event: EventRecord,
    pub workspace_sequence: i64,
    pub preview_digest: String,
    pub effects: ImportEffectCounts,
}

#[derive(Debug, Clone)]
pub(crate) struct NormalizedPreviewRepositoryHistoryImportRequest {
    pub(crate) workspace_id: String,
    pub(crate) manifest: AuthoredRepositoryHistoryImport,
}

impl PreviewRepositoryHistoryImportRequest {
    pub(crate) fn normalize(
        self,
    ) -> Result<NormalizedPreviewRepositoryHistoryImportRequest, String> {
        validate_workspace_id(&self.workspace_id)?;
        Ok(NormalizedPreviewRepositoryHistoryImportRequest {
            workspace_id: self.workspace_id,
            manifest: self.manifest,
        })
    }
}

pub(crate) fn validate_workspace_id(value: &str) -> Result<(), String> {
    if value.trim().is_empty() {
        return Err("invalid input: workspace_id is required".into());
    }
    if value.len() > 1_024 {
        return Err("invalid input: workspace_id is too long".into());
    }
    if value.chars().any(char::is_control) {
        return Err("invalid input: workspace_id contains control characters".into());
    }
    Ok(())
}

pub(crate) fn validate_preview_digest(value: &str) -> Result<(), String> {
    let Some(hex) = value.strip_prefix("sha256:") else {
        return Err("invalid input: preview_digest must be a canonical SHA-256 digest".into());
    };
    if hex.len() != 64
        || !hex
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err("invalid input: preview_digest must be a canonical SHA-256 digest".into());
    }
    Ok(())
}
