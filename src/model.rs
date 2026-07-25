use std::{collections::HashSet, fmt};

use rmcp::schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::history_import::{
    ApplyRepositoryHistoryImportRequest, ResolvedRepositoryHistoryImport, validate_preview_digest,
    validate_workspace_id,
};
use crate::reference::{EntityPath, RevisionPath, SubjectPath};

const MAX_IDENTIFIER_BYTES: usize = 160;
const MAX_WORKSPACE_BYTES: usize = 1_024;
const MAX_TEXT_BYTES: usize = 4_096;
const MAX_TASKS: usize = 256;
const MAX_DEPENDENCIES: usize = 64;
const MAX_PARTICIPANTS: usize = 128;
const MAX_ORDINAL: u32 = 1_000_000;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReadFormat {
    #[default]
    Summary,
    Json,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct CreateProjectRequest {
    pub command_id: String,
    pub workspace_id: String,
    pub actor_workspace_id: Option<String>,
    pub expected_workspace_sequence: i64,
    /// Canonical project path, for example `P01`.
    pub path: String,
    pub title: String,
    pub repository: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct CreateInitiativeRequest {
    pub command_id: String,
    pub workspace_id: String,
    pub actor_workspace_id: Option<String>,
    pub expected_workspace_sequence: i64,
    /// Canonical initiative path, for example `P01/I01`.
    pub path: String,
    pub title: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct PublishSpecRevisionRequest {
    pub command_id: String,
    pub workspace_id: String,
    pub actor_workspace_id: Option<String>,
    pub expected_workspace_sequence: i64,
    /// Canonical terminal revision path, for example `P01/V01` or `P01/I01/V01`.
    pub revision_path: String,
    pub artifact_uri: String,
    pub artifact_digest: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct CreateSequenceRequest {
    pub command_id: String,
    pub workspace_id: String,
    pub actor_workspace_id: Option<String>,
    pub expected_workspace_sequence: i64,
    /// Canonical sequence path, for example `P01/I01/S01`.
    pub path: String,
    pub spec_revision_path: String,
    pub title: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct CreateCycleRequest {
    pub command_id: String,
    pub workspace_id: String,
    pub actor_workspace_id: Option<String>,
    pub expected_workspace_sequence: i64,
    /// Canonical cycle path, for example `P01/I01/S01/C01`.
    pub path: String,
    pub title: String,
    #[serde(default)]
    pub tasks: Vec<TaskDefinitionInput>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct AddTaskRequest {
    pub command_id: String,
    pub workspace_id: String,
    pub actor_workspace_id: Option<String>,
    pub expected_workspace_sequence: i64,
    /// Canonical task path, for example `P01/I01/S01/C01/T01`.
    pub path: String,
    pub title: String,
    #[serde(default)]
    pub depends_on: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct TaskDefinitionInput {
    /// Complete canonical task path beneath the cycle being created.
    pub path: String,
    pub title: String,
    /// Complete canonical paths of dependencies in the same cycle.
    #[serde(default)]
    pub depends_on: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct UpdateEntityRequest {
    pub command_id: String,
    pub workspace_id: String,
    pub actor_workspace_id: Option<String>,
    pub expected_workspace_sequence: i64,
    pub path: String,
    /// Replacement canonical path with the same parent and hierarchy kind.
    pub new_path: Option<String>,
    pub title: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct SetEntityArchivedRequest {
    pub command_id: String,
    pub workspace_id: String,
    pub actor_workspace_id: Option<String>,
    pub expected_workspace_sequence: i64,
    pub path: String,
    pub archived: bool,
    pub reason: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct AdoptSpecRevisionRequest {
    pub command_id: String,
    pub workspace_id: String,
    pub actor_workspace_id: Option<String>,
    pub expected_workspace_sequence: i64,
    pub sequence_path: String,
    pub spec_revision_path: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct RebaseCycleRequest {
    pub command_id: String,
    pub workspace_id: String,
    pub actor_workspace_id: Option<String>,
    pub expected_workspace_sequence: i64,
    pub cycle_path: String,
    pub spec_revision_path: String,
    pub reason: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct ReopenTaskRequest {
    pub command_id: String,
    pub workspace_id: String,
    pub actor_workspace_id: Option<String>,
    pub expected_workspace_sequence: i64,
    pub task_path: String,
    pub reason: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct RecordCycleReviewRequest {
    pub command_id: String,
    pub workspace_id: String,
    pub actor_workspace_id: Option<String>,
    pub expected_workspace_sequence: i64,
    pub cycle_path: String,
    pub verdict: HolisticReviewVerdict,
    pub reviewed_commit_sha: String,
    pub artifact_uri: String,
    pub artifact_digest: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct CloseCycleRequest {
    pub command_id: String,
    pub workspace_id: String,
    pub actor_workspace_id: Option<String>,
    pub expected_workspace_sequence: i64,
    pub cycle_path: String,
    pub published_commit_sha: String,
    pub publication_attestation_uri: String,
    pub publication_attestation_digest: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct CheckOutNextTaskRequest {
    pub command_id: String,
    pub workspace_id: String,
    pub actor_workspace_id: Option<String>,
    pub expected_workspace_sequence: i64,
    /// Optional project, initiative, sequence, or cycle path limiting selection.
    pub scope: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct CheckInTaskRequest {
    pub command_id: String,
    pub workspace_id: String,
    pub actor_workspace_id: Option<String>,
    pub expected_workspace_sequence: i64,
    pub task_path: String,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct SetTaskStateRequest {
    pub command_id: String,
    pub workspace_id: String,
    pub actor_workspace_id: Option<String>,
    pub expected_workspace_sequence: i64,
    pub task_path: String,
    pub transition: TaskTransition,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct RecordGitCommitRequest {
    pub command_id: String,
    pub workspace_id: String,
    pub actor_workspace_id: Option<String>,
    pub expected_workspace_sequence: i64,
    pub target_path: String,
    pub repository: String,
    pub commit_sha: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct SupersedeGitCommitRequest {
    pub command_id: String,
    pub workspace_id: String,
    pub actor_workspace_id: Option<String>,
    pub expected_workspace_sequence: i64,
    pub repository: String,
    pub commit_sha: String,
    pub replacement: Option<GitCommitReplacementInput>,
    pub reason: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct GitCommitReplacementInput {
    pub target_path: String,
    pub commit_sha: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct WorkQueueRequest {
    pub workspace_id: String,
    /// Optional project, initiative, sequence, or cycle path limiting the response.
    pub scope: Option<String>,
    pub include_archived: Option<bool>,
    pub format: Option<ReadFormat>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct GetWorkspacesRequest {
    /// Maximum number of most recently active workspaces to return.
    pub limit: Option<u32>,
    pub format: Option<ReadFormat>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct WorkspaceCursorRequest {
    /// Exact workspace whose current ledger cursor is requested.
    pub workspace_id: String,
    pub format: Option<ReadFormat>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct PurgeWorkspaceRequest {
    pub workspace_id: String,
    pub workspace_incarnation: String,
    pub expected_workspace_sequence: i64,
    pub confirmation: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct TimelineRequest {
    pub workspace_id: String,
    /// Optional hierarchy or specification-revision path.
    pub subject_path: Option<String>,
    pub limit: Option<u32>,
    pub format: Option<ReadFormat>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct ReviewCommitsRequest {
    pub workspace_id: String,
    pub target_path: String,
    pub format: Option<ReadFormat>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct CoordinationParticipantInput {
    pub project_path: String,
    pub ordinal: u32,
    pub role: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct CreateCoordinationRunRequest {
    pub command_id: String,
    pub workspace_id: String,
    pub actor_workspace_id: Option<String>,
    pub expected_workspace_sequence: i64,
    pub owner_project_path: String,
    pub code: String,
    pub ordinal: u32,
    pub title: String,
    pub kind: String,
    pub participants: Vec<CoordinationParticipantInput>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct IssueHandoffRequest {
    pub command_id: String,
    pub workspace_id: String,
    pub actor_workspace_id: Option<String>,
    pub expected_workspace_sequence: i64,
    pub run_id: String,
    pub issuer_project_path: String,
    pub recipient_project_path: String,
    pub code: String,
    pub ordinal: u32,
    pub objective: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct PublishCandidateRequest {
    pub command_id: String,
    pub workspace_id: String,
    pub actor_workspace_id: Option<String>,
    pub expected_workspace_sequence: i64,
    pub handoff_id: String,
    pub repository: String,
    pub commit_sha: String,
    pub report_uri: String,
    pub report_digest: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct SetHandoffStateRequest {
    pub command_id: String,
    pub workspace_id: String,
    pub actor_workspace_id: Option<String>,
    pub expected_workspace_sequence: i64,
    pub handoff_id: String,
    pub transition: HandoffTransition,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct SetHandoffBlockedRequest {
    pub command_id: String,
    pub workspace_id: String,
    pub actor_workspace_id: Option<String>,
    pub expected_workspace_sequence: i64,
    pub handoff_id: String,
    pub blocked: bool,
    pub reason: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct SetCoordinationRunStateRequest {
    pub command_id: String,
    pub workspace_id: String,
    pub actor_workspace_id: Option<String>,
    pub expected_workspace_sequence: i64,
    pub run_id: String,
    pub transition: CoordinationRunTransition,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct CoordinationRunsRequest {
    pub workspace_id: Option<String>,
    pub owner_project_path: Option<String>,
    pub include_terminal: Option<bool>,
    pub format: Option<ReadFormat>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EntityKind {
    Project,
    Initiative,
    Sequence,
    Cycle,
    Task,
}

impl EntityKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::Initiative => "initiative",
            Self::Sequence => "sequence",
            Self::Cycle => "cycle",
            Self::Task => "task",
        }
    }

    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "project" => Some(Self::Project),
            "initiative" => Some(Self::Initiative),
            "sequence" => Some(Self::Sequence),
            "cycle" => Some(Self::Cycle),
            "task" => Some(Self::Task),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RevisionOwnerKind {
    Project,
    Initiative,
}

impl RevisionOwnerKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::Initiative => "initiative",
        }
    }

    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "project" => Some(Self::Project),
            "initiative" => Some(Self::Initiative),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CoordinationRunStatus {
    Planned,
    Active,
    Blocked,
    Completed,
    Superseded,
}

impl CoordinationRunStatus {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Planned => "planned",
            Self::Active => "active",
            Self::Blocked => "blocked",
            Self::Completed => "completed",
            Self::Superseded => "superseded",
        }
    }

    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "planned" => Some(Self::Planned),
            "active" => Some(Self::Active),
            "blocked" => Some(Self::Blocked),
            "completed" => Some(Self::Completed),
            "superseded" => Some(Self::Superseded),
            _ => None,
        }
    }

    #[must_use]
    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Superseded)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CoordinationRunTransition {
    Activate,
    Block,
    Resume,
    Complete,
    Supersede,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum HandoffStatus {
    Issued,
    CandidatePublished,
    Accepted,
    Rejected,
    Integrated,
    Superseded,
}

impl HandoffStatus {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Issued => "issued",
            Self::CandidatePublished => "candidate_published",
            Self::Accepted => "accepted",
            Self::Rejected => "rejected",
            Self::Integrated => "integrated",
            Self::Superseded => "superseded",
        }
    }

    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "issued" => Some(Self::Issued),
            "candidate_published" => Some(Self::CandidatePublished),
            "accepted" => Some(Self::Accepted),
            "rejected" => Some(Self::Rejected),
            "integrated" => Some(Self::Integrated),
            "superseded" => Some(Self::Superseded),
            _ => None,
        }
    }

    #[must_use]
    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Integrated | Self::Superseded)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum HandoffTransition {
    Accept,
    Reject,
    Integrate,
    Supersede,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Pending,
    CheckedOut,
    Blocked,
    Completed,
}

impl TaskStatus {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::CheckedOut => "checked_out",
            Self::Blocked => "blocked",
            Self::Completed => "completed",
        }
    }

    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "pending" => Some(Self::Pending),
            "checked_out" => Some(Self::CheckedOut),
            "blocked" => Some(Self::Blocked),
            "completed" => Some(Self::Completed),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TaskTransition {
    Complete,
    Block,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub(crate) struct EntityDefinition {
    pub entity_id: String,
    pub code: String,
    pub ordinal: u32,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub(crate) struct ProjectDefinition {
    pub entity: EntityDefinition,
    pub repository: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub(crate) struct CoordinationParticipantDefinition {
    pub project_id: String,
    pub ordinal: u32,
    pub role: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub(crate) struct CoordinationRunDefinition {
    pub run_id: String,
    pub code: String,
    pub ordinal: u32,
    pub title: String,
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub(crate) struct HandoffDefinition {
    pub handoff_id: String,
    pub code: String,
    pub ordinal: u32,
    pub objective: String,
    pub issuer_project_id: String,
    pub recipient_project_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub(crate) struct CandidateDefinition {
    pub candidate_id: String,
    pub project_id: String,
    pub repository: String,
    pub commit_sha: String,
    pub report_uri: String,
    pub report_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub(crate) struct SpecRevisionDefinition {
    pub spec_revision_id: String,
    pub revision: String,
    pub artifact_uri: String,
    pub artifact_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub(crate) struct TaskDefinition {
    pub entity: EntityDefinition,
    pub depends_on_task_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub(crate) struct EntityFields {
    pub code: String,
    pub ordinal: u32,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub(crate) struct GitCommitDefinition {
    pub repository: String,
    pub commit_sha: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub(crate) struct GitCommitAttributionDefinition {
    pub entity_kind: EntityKind,
    pub entity_id: String,
    pub commit: GitCommitDefinition,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum HolisticReviewVerdict {
    Clean,
    NotClean,
}

impl HolisticReviewVerdict {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Clean => "clean",
            Self::NotClean => "not_clean",
        }
    }

    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "clean" => Some(Self::Clean),
            "not_clean" => Some(Self::NotClean),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub(crate) struct CycleReviewInvalidationDefinition {
    pub cycle_id: String,
    pub review_sequence: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub(crate) struct CycleReviewDefinition {
    pub verdict: HolisticReviewVerdict,
    pub reviewed_commit_sha: String,
    pub artifact_uri: String,
    pub artifact_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum EventPayload {
    ProjectCreated {
        project: ProjectDefinition,
    },
    InitiativeCreated {
        project_id: String,
        initiative: EntityDefinition,
    },
    SpecRevisionPublished {
        owner_kind: RevisionOwnerKind,
        owner_id: String,
        spec_revision: SpecRevisionDefinition,
    },
    RepositoryHistoryImported {
        workspace_id: String,
        preview_digest: String,
        #[serde(default)]
        review_invalidations: Vec<CycleReviewInvalidationDefinition>,
        #[schemars(skip)]
        import: ResolvedRepositoryHistoryImport,
    },
    SequenceCreated {
        initiative_id: String,
        spec_revision_id: String,
        sequence: EntityDefinition,
    },
    CycleCreated {
        initiative_id: String,
        sequence_id: String,
        spec_revision_id: String,
        cycle: EntityDefinition,
        tasks: Vec<TaskDefinition>,
    },
    TaskAdded {
        initiative_id: String,
        sequence_id: String,
        cycle_id: String,
        task: TaskDefinition,
        #[serde(default)]
        review_invalidations: Vec<CycleReviewInvalidationDefinition>,
    },
    TaskReopened {
        task_id: String,
        previous: TaskStatus,
        dependent_task_ids: Vec<String>,
        reason: String,
        #[serde(default)]
        review_invalidations: Vec<CycleReviewInvalidationDefinition>,
    },
    EntityUpdated {
        entity_kind: EntityKind,
        entity_id: String,
        parent_id: Option<String>,
        previous: EntityFields,
        current: EntityFields,
        #[serde(default)]
        review_invalidations: Vec<CycleReviewInvalidationDefinition>,
    },
    EntityArchiveChanged {
        entity_kind: EntityKind,
        entity_id: String,
        archived: bool,
        reason: String,
        #[serde(default)]
        review_invalidations: Vec<CycleReviewInvalidationDefinition>,
    },
    SequenceSpecRevisionAdopted {
        sequence_id: String,
        previous_spec_revision_id: String,
        spec_revision_id: String,
    },
    CycleRebased {
        cycle_id: String,
        previous_spec_revision_id: String,
        spec_revision_id: String,
        reason: String,
        #[serde(default)]
        review_invalidations: Vec<CycleReviewInvalidationDefinition>,
    },
    TaskCheckedOut {
        task_id: String,
    },
    TaskCheckedIn {
        task_id: String,
        previous: TaskStatus,
        checked_out_by_workspace_id: String,
        note: Option<String>,
    },
    TaskStateChanged {
        task_id: String,
        previous: TaskStatus,
        current: TaskStatus,
        note: Option<String>,
    },
    GitCommitRecorded {
        entity_kind: EntityKind,
        entity_id: String,
        commit: GitCommitDefinition,
        #[serde(default)]
        review_invalidations: Vec<CycleReviewInvalidationDefinition>,
    },
    GitCommitSuperseded {
        previous: GitCommitAttributionDefinition,
        replacement: Option<GitCommitAttributionDefinition>,
        reason: String,
        #[serde(default)]
        review_invalidations: Vec<CycleReviewInvalidationDefinition>,
    },
    CycleReviewRecorded {
        cycle_id: String,
        review: CycleReviewDefinition,
    },
    CycleClosed {
        cycle_id: String,
        review_sequence: i64,
        published_commit_sha: String,
        publication_attestation_uri: String,
        publication_attestation_digest: String,
    },
    CoordinationRunCreated {
        owner_project_id: String,
        run: CoordinationRunDefinition,
        participants: Vec<CoordinationParticipantDefinition>,
    },
    CoordinationRunStateChanged {
        run_id: String,
        previous: CoordinationRunStatus,
        current: CoordinationRunStatus,
        note: Option<String>,
    },
    HandoffIssued {
        run_id: String,
        handoff: HandoffDefinition,
    },
    CandidatePublished {
        handoff_id: String,
        candidate: CandidateDefinition,
    },
    HandoffStateChanged {
        handoff_id: String,
        previous: HandoffStatus,
        current: HandoffStatus,
        note: Option<String>,
    },
    HandoffBlockChanged {
        handoff_id: String,
        blocked: bool,
        reason: String,
    },
}

impl EventPayload {
    #[must_use]
    pub const fn kind(&self) -> EventKind {
        match self {
            Self::ProjectCreated { .. } => EventKind::ProjectCreated,
            Self::InitiativeCreated { .. } => EventKind::InitiativeCreated,
            Self::SpecRevisionPublished { .. } => EventKind::SpecRevisionPublished,
            Self::RepositoryHistoryImported { .. } => EventKind::RepositoryHistoryImported,
            Self::SequenceCreated { .. } => EventKind::SequenceCreated,
            Self::CycleCreated { .. } => EventKind::CycleCreated,
            Self::TaskAdded { .. } => EventKind::TaskAdded,
            Self::TaskReopened { .. } => EventKind::TaskReopened,
            Self::EntityUpdated { .. } => EventKind::EntityUpdated,
            Self::EntityArchiveChanged { archived, .. } => {
                if *archived {
                    EventKind::EntityArchived
                } else {
                    EventKind::EntityRestored
                }
            }
            Self::SequenceSpecRevisionAdopted { .. } => EventKind::SequenceSpecRevisionAdopted,
            Self::CycleRebased { .. } => EventKind::CycleRebased,
            Self::TaskCheckedOut { .. } => EventKind::TaskCheckedOut,
            Self::TaskCheckedIn { .. } => EventKind::TaskCheckedIn,
            Self::TaskStateChanged { current, .. } => match current {
                TaskStatus::Pending => EventKind::TaskCheckedIn,
                TaskStatus::Blocked => EventKind::TaskBlocked,
                TaskStatus::Completed => EventKind::TaskCompleted,
                TaskStatus::CheckedOut => EventKind::TaskCheckedOut,
            },
            Self::GitCommitRecorded { .. } => EventKind::GitCommitRecorded,
            Self::GitCommitSuperseded { .. } => EventKind::GitCommitSuperseded,
            Self::CycleReviewRecorded { .. } => EventKind::CycleReviewRecorded,
            Self::CycleClosed { .. } => EventKind::CycleClosed,
            Self::CoordinationRunCreated { .. } => EventKind::CoordinationRunCreated,
            Self::CoordinationRunStateChanged { .. } => EventKind::CoordinationRunStateChanged,
            Self::HandoffIssued { .. } => EventKind::HandoffIssued,
            Self::CandidatePublished { .. } => EventKind::CandidatePublished,
            Self::HandoffStateChanged { .. } => EventKind::HandoffStateChanged,
            Self::HandoffBlockChanged { blocked, .. } => {
                if *blocked {
                    EventKind::HandoffBlocked
                } else {
                    EventKind::HandoffUnblocked
                }
            }
        }
    }

    #[must_use]
    pub(crate) fn subject_id(&self) -> &str {
        match self {
            Self::ProjectCreated { project } => &project.entity.entity_id,
            Self::InitiativeCreated { initiative, .. } => &initiative.entity_id,
            Self::SpecRevisionPublished { spec_revision, .. } => &spec_revision.spec_revision_id,
            Self::RepositoryHistoryImported { workspace_id, .. } => workspace_id,
            Self::SequenceCreated { sequence, .. } => &sequence.entity_id,
            Self::CycleCreated { cycle, .. } => &cycle.entity_id,
            Self::TaskAdded { task, .. } => &task.entity.entity_id,
            Self::EntityUpdated { entity_id, .. }
            | Self::EntityArchiveChanged { entity_id, .. }
            | Self::GitCommitRecorded { entity_id, .. } => entity_id,
            Self::GitCommitSuperseded { previous, .. } => &previous.entity_id,
            Self::SequenceSpecRevisionAdopted { sequence_id, .. } => sequence_id,
            Self::CycleRebased { cycle_id, .. } => cycle_id,
            Self::CycleReviewRecorded { cycle_id, .. } | Self::CycleClosed { cycle_id, .. } => {
                cycle_id
            }
            Self::TaskReopened { task_id, .. }
            | Self::TaskCheckedOut { task_id, .. }
            | Self::TaskCheckedIn { task_id, .. }
            | Self::TaskStateChanged { task_id, .. } => task_id,
            Self::CoordinationRunCreated { run, .. } => &run.run_id,
            Self::CoordinationRunStateChanged { run_id, .. } => run_id,
            Self::HandoffIssued { handoff, .. } => &handoff.handoff_id,
            Self::CandidatePublished { candidate, .. } => &candidate.candidate_id,
            Self::HandoffStateChanged { handoff_id, .. }
            | Self::HandoffBlockChanged { handoff_id, .. } => handoff_id,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    ProjectCreated,
    InitiativeCreated,
    SpecRevisionPublished,
    RepositoryHistoryImported,
    SequenceCreated,
    CycleCreated,
    TaskAdded,
    TaskReopened,
    EntityUpdated,
    EntityArchived,
    EntityRestored,
    SequenceSpecRevisionAdopted,
    CycleRebased,
    TaskCheckedOut,
    TaskCheckedIn,
    TaskBlocked,
    TaskCompleted,
    GitCommitRecorded,
    GitCommitSuperseded,
    CycleReviewRecorded,
    CycleClosed,
    CoordinationRunCreated,
    CoordinationRunStateChanged,
    HandoffIssued,
    CandidatePublished,
    HandoffStateChanged,
    HandoffBlocked,
    HandoffUnblocked,
}

impl EventKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ProjectCreated => "project_created",
            Self::InitiativeCreated => "initiative_created",
            Self::SpecRevisionPublished => "spec_revision_published",
            Self::RepositoryHistoryImported => "repository_history_imported",
            Self::SequenceCreated => "sequence_created",
            Self::CycleCreated => "cycle_created",
            Self::TaskAdded => "task_added",
            Self::TaskReopened => "task_reopened",
            Self::EntityUpdated => "entity_updated",
            Self::EntityArchived => "entity_archived",
            Self::EntityRestored => "entity_restored",
            Self::SequenceSpecRevisionAdopted => "sequence_spec_revision_adopted",
            Self::CycleRebased => "cycle_rebased",
            Self::TaskCheckedOut => "task_checked_out",
            Self::TaskCheckedIn => "task_checked_in",
            Self::TaskBlocked => "task_blocked",
            Self::TaskCompleted => "task_completed",
            Self::GitCommitRecorded => "git_commit_recorded",
            Self::GitCommitSuperseded => "git_commit_superseded",
            Self::CycleReviewRecorded => "cycle_review_recorded",
            Self::CycleClosed => "cycle_closed",
            Self::CoordinationRunCreated => "coordination_run_created",
            Self::CoordinationRunStateChanged => "coordination_run_state_changed",
            Self::HandoffIssued => "handoff_issued",
            Self::CandidatePublished => "candidate_published",
            Self::HandoffStateChanged => "handoff_state_changed",
            Self::HandoffBlocked => "handoff_blocked",
            Self::HandoffUnblocked => "handoff_unblocked",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct EventRecord {
    pub sequence: i64,
    pub event_id: String,
    pub command_id: String,
    pub observed_at_ms: i64,
    pub workspace_id: String,
    pub actor_workspace_id: String,
    /// Canonical hierarchy or revision path; non-hierarchy coordination objects use their own ID.
    pub subject: String,
    pub kind: EventKind,
    #[serde(skip_serializing)]
    #[schemars(skip)]
    pub(crate) subject_id: String,
    #[serde(skip_serializing)]
    #[schemars(skip)]
    pub(crate) payload: EventPayload,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct RecordResult {
    pub event: EventRecord,
    pub workspace_sequence: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct TimelineResult {
    pub events: Vec<EventRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SpecRevisionSnapshot {
    pub path: String,
    pub owner_kind: RevisionOwnerKind,
    pub owner_path: String,
    pub revision: String,
    pub artifact_uri: String,
    pub artifact_digest: String,
    pub published_sequence: i64,
    #[serde(skip)]
    #[schemars(skip)]
    pub(crate) spec_revision_id: String,
    #[serde(skip)]
    #[schemars(skip)]
    pub(crate) owner_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct GitCommitSnapshot {
    pub repository: String,
    pub commit_sha: String,
    pub attributed_entity_kind: EntityKind,
    pub attributed_entity_path: String,
    pub recorded_by_workspace_id: String,
    pub recorded_sequence: i64,
    #[serde(skip)]
    #[schemars(skip)]
    pub(crate) attributed_entity_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TaskSnapshot {
    pub code: String,
    pub ordinal: u32,
    pub title: String,
    pub path: String,
    pub status: TaskStatus,
    pub checked_out_by_workspace_id: Option<String>,
    pub blocked_reason: Option<String>,
    pub depends_on: Vec<String>,
    pub dependencies_satisfied: bool,
    /// Git commits attributed directly to this task.
    pub direct_git_commits: Vec<GitCommitSnapshot>,
    pub archived: bool,
    pub last_sequence: i64,
    #[serde(skip)]
    #[schemars(skip)]
    pub(crate) entity_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CyclePhase {
    Planned,
    InProgress,
    Blocked,
    Complete,
    Closed,
    Archived,
}

impl CyclePhase {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Planned => "planned",
            Self::InProgress => "in_progress",
            Self::Blocked => "blocked",
            Self::Complete => "complete",
            Self::Closed => "closed",
            Self::Archived => "archived",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CycleReviewSnapshot {
    pub verdict: HolisticReviewVerdict,
    pub reviewed_commit_sha: String,
    pub artifact_uri: String,
    pub artifact_digest: String,
    pub recorded_sequence: i64,
    pub valid: bool,
    pub invalidated_sequence: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CycleClosureSnapshot {
    pub published_commit_sha: String,
    pub publication_attestation_uri: String,
    pub publication_attestation_digest: String,
    pub review_sequence: i64,
    pub closed_sequence: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CycleSnapshot {
    pub code: String,
    pub ordinal: u32,
    pub title: String,
    pub path: String,
    pub phase: CyclePhase,
    pub holistic_review: Option<CycleReviewSnapshot>,
    pub closure: Option<CycleClosureSnapshot>,
    pub spec_revision: SpecRevisionSnapshot,
    /// Git commits attributed directly to this cycle; descendants are excluded.
    pub direct_git_commits: Vec<GitCommitSnapshot>,
    pub tasks: Vec<TaskSnapshot>,
    pub archived: bool,
    pub last_sequence: i64,
    #[serde(skip)]
    #[schemars(skip)]
    pub(crate) entity_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SequenceSnapshot {
    pub code: String,
    pub ordinal: u32,
    pub title: String,
    pub path: String,
    pub adopted_spec_revision: SpecRevisionSnapshot,
    /// Git commits attributed directly to this sequence; descendants are excluded.
    pub direct_git_commits: Vec<GitCommitSnapshot>,
    pub cycles: Vec<CycleSnapshot>,
    pub archived: bool,
    pub last_sequence: i64,
    #[serde(skip)]
    #[schemars(skip)]
    pub(crate) entity_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct InitiativeSnapshot {
    pub code: String,
    pub ordinal: u32,
    pub title: String,
    pub path: String,
    pub spec_revisions: Vec<SpecRevisionSnapshot>,
    /// Git commits attributed directly to this initiative; descendants are excluded.
    pub direct_git_commits: Vec<GitCommitSnapshot>,
    pub sequences: Vec<SequenceSnapshot>,
    pub archived: bool,
    pub last_sequence: i64,
    #[serde(skip)]
    #[schemars(skip)]
    pub(crate) entity_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProjectSnapshot {
    pub code: String,
    pub ordinal: u32,
    pub title: String,
    pub repository: String,
    pub path: String,
    pub spec_revisions: Vec<SpecRevisionSnapshot>,
    /// Git commits attributed directly to this project; descendants are excluded.
    pub direct_git_commits: Vec<GitCommitSnapshot>,
    pub initiatives: Vec<InitiativeSnapshot>,
    pub archived: bool,
    pub last_sequence: i64,
    #[serde(skip)]
    #[schemars(skip)]
    pub(crate) entity_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkItemSnapshot {
    pub path: String,
    pub title: String,
    pub status: TaskStatus,
    pub project_path: String,
    pub initiative_path: String,
    pub sequence_path: String,
    pub cycle_path: String,
    pub spec_revision_path: String,
    pub spec_revision: String,
    pub artifact_uri: String,
    /// Git commits attributed directly to the represented task.
    pub direct_git_commits: Vec<GitCommitSnapshot>,
    pub checked_out_by_workspace_id: Option<String>,
    pub blocked_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkQueue {
    pub workspace_id: String,
    pub as_of_sequence: i64,
    pub projects: Vec<ProjectSnapshot>,
    pub current: Vec<WorkItemSnapshot>,
    pub ready: Vec<WorkItemSnapshot>,
    pub blocked: Vec<WorkItemSnapshot>,
    pub next: Option<WorkItemSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CoordinationParticipantSnapshot {
    pub project_path: String,
    pub workspace_id: String,
    pub code: String,
    pub title: String,
    pub repository: String,
    pub ordinal: u32,
    pub role: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CandidateSnapshot {
    pub candidate_id: String,
    pub project_path: String,
    pub repository: String,
    pub commit_sha: String,
    pub report_uri: String,
    pub report_digest: String,
    pub published_sequence: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HandoffSnapshot {
    pub handoff_id: String,
    pub run_id: String,
    pub code: String,
    pub ordinal: u32,
    pub objective: String,
    pub issuer_project_path: String,
    pub recipient_project_path: String,
    pub status: HandoffStatus,
    pub blocked_reason: Option<String>,
    pub candidates: Vec<CandidateSnapshot>,
    pub last_sequence: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CoordinationRunSnapshot {
    pub run_id: String,
    pub workspace_id: String,
    pub owner_project_path: String,
    pub code: String,
    pub ordinal: u32,
    pub title: String,
    pub kind: String,
    pub status: CoordinationRunStatus,
    pub note: Option<String>,
    pub participants: Vec<CoordinationParticipantSnapshot>,
    pub handoffs: Vec<HandoffSnapshot>,
    pub last_sequence: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CoordinationRunsResult {
    pub as_of_sequence: i64,
    pub runs: Vec<CoordinationRunSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ReviewCommitsResult {
    pub workspace_id: String,
    pub as_of_sequence: i64,
    pub entity_kind: EntityKind,
    pub code: String,
    pub title: String,
    pub path: String,
    /// Direct attributions for this entity and every descendant in its review scope.
    pub recursive_git_commits: Vec<GitCommitSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkspaceSummary {
    pub workspace_id: String,
    pub as_of_sequence: i64,
    pub project_count: u32,
    pub project_paths: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkspacesResult {
    pub workspaces: Vec<WorkspaceSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkspaceCursor {
    pub workspace_id: String,
    pub workspace_incarnation: String,
    pub as_of_sequence: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkspacePurgeResult {
    pub workspace_id: String,
    pub workspace_incarnation: String,
    pub purged_through_sequence: i64,
    pub deleted_events: u64,
    pub deleted_projection_rows: u64,
}

impl WorkspacePurgeResult {
    pub(crate) fn from_database_counts(
        workspace_id: String,
        workspace_incarnation: String,
        purged_through_sequence: i64,
        deleted_events: i64,
        deleted_projection_rows: i64,
    ) -> Result<Self, &'static str> {
        Ok(Self {
            workspace_id,
            workspace_incarnation,
            purged_through_sequence,
            deleted_events: u64::try_from(deleted_events)
                .map_err(|_| "deleted event count cannot be represented as u64")?,
            deleted_projection_rows: u64::try_from(deleted_projection_rows)
                .map_err(|_| "deleted projection count cannot be represented as u64")?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DashboardInfo {
    pub dashboard_url: String,
    pub binding: String,
    pub local_only: bool,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpenDashboardRequest {
    pub format: Option<ReadFormat>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct DashboardSnapshot {
    pub generated_at_ms: i64,
    pub workspaces: Vec<WorkQueue>,
    pub coordination_runs: Vec<CoordinationRunSnapshot>,
    pub recent_events: Vec<EventRecord>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct CommandHeader {
    command_id: CommandId,
    workspace_id: WorkspaceId,
    actor_workspace_id: WorkspaceId,
    expected_workspace_sequence: i64,
}

impl CommandHeader {
    pub(crate) fn command_id(&self) -> &str {
        &self.command_id.0
    }

    pub(crate) fn workspace_id(&self) -> &str {
        &self.workspace_id.0
    }

    pub(crate) fn actor_workspace_id(&self) -> &str {
        &self.actor_workspace_id.0
    }

    pub(crate) const fn expected_workspace_sequence(&self) -> i64 {
        self.expected_workspace_sequence
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "command", rename_all = "snake_case")]
pub(crate) enum Command {
    CreateProject {
        header: CommandHeader,
        path: EntityPath,
        title: String,
        repository: String,
    },
    CreateInitiative {
        header: CommandHeader,
        path: EntityPath,
        title: String,
    },
    PublishSpecRevision {
        header: CommandHeader,
        revision_path: RevisionPath,
        artifact_uri: String,
        artifact_digest: String,
    },
    ApplyRepositoryHistoryImport {
        header: CommandHeader,
        preview_digest: String,
        manifest: crate::history_import::AuthoredRepositoryHistoryImport,
    },
    CreateSequence {
        header: CommandHeader,
        path: EntityPath,
        spec_revision_path: RevisionPath,
        title: String,
    },
    CreateCycle {
        header: CommandHeader,
        path: EntityPath,
        title: String,
        tasks: Vec<NormalizedTaskInput>,
    },
    AddTask {
        header: CommandHeader,
        task: NormalizedTaskInput,
    },
    UpdateEntity {
        header: CommandHeader,
        path: EntityPath,
        new_path: Option<EntityPath>,
        title: Option<String>,
    },
    SetEntityArchived {
        header: CommandHeader,
        path: EntityPath,
        archived: bool,
        reason: String,
    },
    AdoptSpecRevision {
        header: CommandHeader,
        sequence_path: EntityPath,
        spec_revision_path: RevisionPath,
    },
    RebaseCycle {
        header: CommandHeader,
        cycle_path: EntityPath,
        spec_revision_path: RevisionPath,
        reason: String,
    },
    ReopenTask {
        header: CommandHeader,
        task_path: EntityPath,
        reason: String,
    },
    RecordCycleReview {
        header: CommandHeader,
        cycle_path: EntityPath,
        review: CycleReviewDefinition,
    },
    CloseCycle {
        header: CommandHeader,
        cycle_path: EntityPath,
        published_commit_sha: String,
        publication_attestation_uri: String,
        publication_attestation_digest: String,
    },
    CheckOutNextTask {
        header: CommandHeader,
        scope: Option<EntityPath>,
    },
    CheckInTask {
        header: CommandHeader,
        task_path: EntityPath,
        note: Option<String>,
    },
    SetTaskState {
        header: CommandHeader,
        task_path: EntityPath,
        transition: TaskTransition,
        note: Option<String>,
    },
    RecordGitCommit {
        header: CommandHeader,
        target_path: EntityPath,
        commit: GitCommitDefinition,
    },
    SupersedeGitCommit {
        header: CommandHeader,
        commit: GitCommitDefinition,
        replacement: Option<NormalizedGitCommitReplacement>,
        reason: String,
    },
    CreateCoordinationRun {
        header: CommandHeader,
        owner_project_path: EntityPath,
        code: String,
        ordinal: u32,
        title: String,
        kind: String,
        participants: Vec<NormalizedCoordinationParticipant>,
    },
    SetCoordinationRunState {
        header: CommandHeader,
        run_id: String,
        transition: CoordinationRunTransition,
        note: Option<String>,
    },
    IssueHandoff {
        header: CommandHeader,
        run_id: String,
        issuer_project_path: EntityPath,
        recipient_project_path: EntityPath,
        code: String,
        ordinal: u32,
        objective: String,
    },
    PublishCandidate {
        header: CommandHeader,
        handoff_id: String,
        repository: String,
        commit_sha: String,
        report_uri: String,
        report_digest: String,
    },
    SetHandoffState {
        header: CommandHeader,
        handoff_id: String,
        transition: HandoffTransition,
        note: Option<String>,
    },
    SetHandoffBlocked {
        header: CommandHeader,
        handoff_id: String,
        blocked: bool,
        reason: String,
    },
}

impl Command {
    pub(crate) const fn header(&self) -> &CommandHeader {
        match self {
            Self::CreateProject { header, .. }
            | Self::CreateInitiative { header, .. }
            | Self::PublishSpecRevision { header, .. }
            | Self::ApplyRepositoryHistoryImport { header, .. }
            | Self::CreateSequence { header, .. }
            | Self::CreateCycle { header, .. }
            | Self::AddTask { header, .. }
            | Self::UpdateEntity { header, .. }
            | Self::SetEntityArchived { header, .. }
            | Self::AdoptSpecRevision { header, .. }
            | Self::RebaseCycle { header, .. }
            | Self::ReopenTask { header, .. }
            | Self::RecordCycleReview { header, .. }
            | Self::CloseCycle { header, .. }
            | Self::CheckOutNextTask { header, .. }
            | Self::CheckInTask { header, .. }
            | Self::SetTaskState { header, .. }
            | Self::RecordGitCommit { header, .. }
            | Self::SupersedeGitCommit { header, .. }
            | Self::CreateCoordinationRun { header, .. }
            | Self::SetCoordinationRunState { header, .. }
            | Self::IssueHandoff { header, .. }
            | Self::PublishCandidate { header, .. }
            | Self::SetHandoffState { header, .. }
            | Self::SetHandoffBlocked { header, .. } => header,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct NormalizedTaskInput {
    pub(crate) path: EntityPath,
    pub(crate) title: String,
    pub(crate) depends_on: Vec<EntityPath>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct NormalizedGitCommitReplacement {
    pub(crate) target_path: EntityPath,
    pub(crate) commit: GitCommitDefinition,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct NormalizedCoordinationParticipant {
    pub(crate) project_path: EntityPath,
    pub(crate) ordinal: u32,
    pub(crate) role: String,
}

#[derive(Debug, Clone)]
pub(crate) struct NormalizedWorkQueueRequest {
    workspace_id: WorkspaceId,
    scope: Option<EntityPath>,
    include_archived: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct NormalizedGetWorkspacesRequest {
    limit: u32,
}

#[derive(Debug, Clone)]
pub(crate) struct NormalizedWorkspaceCursorRequest {
    workspace_id: WorkspaceId,
}

#[derive(Debug, Clone)]
pub(crate) struct NormalizedPurgeWorkspaceRequest {
    workspace_id: WorkspaceId,
    workspace_incarnation: WorkspaceIncarnation,
    expected_workspace_sequence: i64,
}

impl NormalizedPurgeWorkspaceRequest {
    pub(crate) fn workspace_id(&self) -> &str {
        &self.workspace_id.0
    }

    pub(crate) fn workspace_incarnation(&self) -> &str {
        &self.workspace_incarnation.0
    }

    pub(crate) const fn expected_workspace_sequence(&self) -> i64 {
        self.expected_workspace_sequence
    }
}

impl NormalizedWorkspaceCursorRequest {
    pub(crate) fn workspace_id(&self) -> &str {
        &self.workspace_id.0
    }
}

impl NormalizedGetWorkspacesRequest {
    pub(crate) const fn limit(&self) -> u32 {
        self.limit
    }
}

impl NormalizedWorkQueueRequest {
    pub(crate) fn workspace_id(&self) -> &str {
        &self.workspace_id.0
    }

    pub(crate) fn scope(&self) -> Option<&EntityPath> {
        self.scope.as_ref()
    }

    pub(crate) const fn include_archived(&self) -> bool {
        self.include_archived
    }
}

#[derive(Debug, Clone)]
pub(crate) struct NormalizedCoordinationRunsRequest {
    workspace_id: Option<WorkspaceId>,
    owner_project_path: Option<EntityPath>,
    include_terminal: bool,
}

impl NormalizedCoordinationRunsRequest {
    pub(crate) fn workspace_id(&self) -> Option<&str> {
        self.workspace_id.as_ref().map(|value| value.0.as_str())
    }

    pub(crate) fn owner_project_path(&self) -> Option<&EntityPath> {
        self.owner_project_path.as_ref()
    }

    pub(crate) const fn include_terminal(&self) -> bool {
        self.include_terminal
    }
}

#[derive(Debug, Clone)]
pub(crate) struct NormalizedTimelineRequest {
    workspace_id: WorkspaceId,
    subject_path: Option<SubjectPath>,
    limit: u32,
}

#[derive(Debug, Clone)]
pub(crate) struct NormalizedReviewCommitsRequest {
    workspace_id: WorkspaceId,
    target_path: EntityPath,
}

impl NormalizedReviewCommitsRequest {
    pub(crate) fn workspace_id(&self) -> &str {
        &self.workspace_id.0
    }

    pub(crate) fn target_path(&self) -> &EntityPath {
        &self.target_path
    }
}

impl NormalizedTimelineRequest {
    pub(crate) fn workspace_id(&self) -> &str {
        &self.workspace_id.0
    }

    pub(crate) fn subject_path(&self) -> Option<&SubjectPath> {
        self.subject_path.as_ref()
    }

    pub(crate) const fn limit(&self) -> u32 {
        self.limit
    }
}

macro_rules! identifier {
    ($name:ident) => {
        #[derive(Debug, Clone, Serialize)]
        struct $name(String);

        impl $name {
            fn parse(field: &'static str, value: String) -> Result<Self, ModelError> {
                validate_identifier(field, &value)?;
                Ok(Self(value))
            }
        }
    };
}

identifier!(CommandId);

#[derive(Debug, Clone, Serialize)]
struct WorkspaceId(String);

impl WorkspaceId {
    fn parse(value: String) -> Result<Self, ModelError> {
        validate_text("workspace_id", &value, MAX_WORKSPACE_BYTES)?;
        Ok(Self(value))
    }
}

#[derive(Debug, Clone)]
struct WorkspaceIncarnation(String);

impl WorkspaceIncarnation {
    fn parse(value: String) -> Result<Self, ModelError> {
        validate_text("workspace_incarnation", &value, 36)?;
        let parsed = Uuid::parse_str(&value).map_err(|_| ModelError::InvalidField {
            field: "workspace_incarnation",
            reason: "must be a canonical lowercase hyphenated UUID",
        })?;
        if parsed.to_string() != value {
            return Err(ModelError::InvalidField {
                field: "workspace_incarnation",
                reason: "must be a canonical lowercase hyphenated UUID",
            });
        }
        Ok(Self(value))
    }
}

impl ApplyRepositoryHistoryImportRequest {
    pub(crate) fn normalize(self) -> Result<Command, ModelError> {
        validate_workspace_id(&self.workspace_id).map_err(ModelError::External)?;
        validate_preview_digest(&self.preview_digest).map_err(ModelError::External)?;
        Ok(Command::ApplyRepositoryHistoryImport {
            header: normalize_header(
                self.command_id,
                self.workspace_id,
                self.actor_workspace_id,
                self.expected_workspace_sequence,
            )?,
            preview_digest: self.preview_digest,
            manifest: self.manifest,
        })
    }
}

impl CreateProjectRequest {
    pub(crate) fn normalize(self) -> Result<Command, ModelError> {
        let path = parse_entity_path("path", self.path, EntityKind::Project)?;
        validate_text("title", &self.title, MAX_TEXT_BYTES)?;
        validate_text("repository", &self.repository, MAX_WORKSPACE_BYTES)?;
        Ok(Command::CreateProject {
            header: normalize_header(
                self.command_id,
                self.workspace_id,
                self.actor_workspace_id,
                self.expected_workspace_sequence,
            )?,
            path,
            title: self.title,
            repository: self.repository,
        })
    }
}

impl CreateInitiativeRequest {
    pub(crate) fn normalize(self) -> Result<Command, ModelError> {
        let path = parse_entity_path("path", self.path, EntityKind::Initiative)?;
        validate_text("title", &self.title, MAX_TEXT_BYTES)?;
        Ok(Command::CreateInitiative {
            header: normalize_header(
                self.command_id,
                self.workspace_id,
                self.actor_workspace_id,
                self.expected_workspace_sequence,
            )?,
            path,
            title: self.title,
        })
    }
}

impl PublishSpecRevisionRequest {
    pub(crate) fn normalize(self) -> Result<Command, ModelError> {
        let revision_path = parse_revision_path("revision_path", self.revision_path)?;
        validate_text("artifact_uri", &self.artifact_uri, MAX_WORKSPACE_BYTES)?;
        validate_sha256_digest("artifact_digest", &self.artifact_digest)?;
        Ok(Command::PublishSpecRevision {
            header: normalize_header(
                self.command_id,
                self.workspace_id,
                self.actor_workspace_id,
                self.expected_workspace_sequence,
            )?,
            revision_path,
            artifact_uri: self.artifact_uri,
            artifact_digest: self.artifact_digest,
        })
    }
}

impl CreateSequenceRequest {
    pub(crate) fn normalize(self) -> Result<Command, ModelError> {
        let path = parse_entity_path("path", self.path, EntityKind::Sequence)?;
        let spec_revision_path =
            parse_revision_path("spec_revision_path", self.spec_revision_path)?;
        validate_text("title", &self.title, MAX_TEXT_BYTES)?;
        Ok(Command::CreateSequence {
            header: normalize_header(
                self.command_id,
                self.workspace_id,
                self.actor_workspace_id,
                self.expected_workspace_sequence,
            )?,
            path,
            spec_revision_path,
            title: self.title,
        })
    }
}

impl CreateCycleRequest {
    pub(crate) fn normalize(self) -> Result<Command, ModelError> {
        let path = parse_entity_path("path", self.path, EntityKind::Cycle)?;
        validate_text("title", &self.title, MAX_TEXT_BYTES)?;
        let tasks = normalize_tasks(self.tasks, &path)?;
        Ok(Command::CreateCycle {
            header: normalize_header(
                self.command_id,
                self.workspace_id,
                self.actor_workspace_id,
                self.expected_workspace_sequence,
            )?,
            path,
            title: self.title,
            tasks,
        })
    }
}

impl AddTaskRequest {
    pub(crate) fn normalize(self) -> Result<Command, ModelError> {
        let task = normalize_task_fields(
            TaskDefinitionInput {
                path: self.path,
                title: self.title,
                depends_on: self.depends_on,
            },
            "path",
            "title",
            "depends_on",
        )?;
        Ok(Command::AddTask {
            header: normalize_header(
                self.command_id,
                self.workspace_id,
                self.actor_workspace_id,
                self.expected_workspace_sequence,
            )?,
            task,
        })
    }
}

impl UpdateEntityRequest {
    pub(crate) fn normalize(self) -> Result<Command, ModelError> {
        if self.new_path.is_none() && self.title.is_none() {
            return Err(ModelError::MissingMutation);
        }
        let path = parse_any_entity_path("path", self.path)?;
        let new_path = self
            .new_path
            .map(|value| parse_entity_path("new_path", value, path.kind()))
            .transpose()?;
        if let Some(new_path) = &new_path
            && new_path.parent() != path.parent()
        {
            return Err(ModelError::InvalidField {
                field: "new_path",
                reason: "must retain the current parent path",
            });
        }
        if let Some(title) = &self.title {
            validate_text("title", title, MAX_TEXT_BYTES)?;
        }
        Ok(Command::UpdateEntity {
            header: normalize_header(
                self.command_id,
                self.workspace_id,
                self.actor_workspace_id,
                self.expected_workspace_sequence,
            )?,
            path,
            new_path,
            title: self.title,
        })
    }
}

impl SetEntityArchivedRequest {
    pub(crate) fn normalize(self) -> Result<Command, ModelError> {
        let path = parse_any_entity_path("path", self.path)?;
        validate_text("reason", &self.reason, MAX_TEXT_BYTES)?;
        Ok(Command::SetEntityArchived {
            header: normalize_header(
                self.command_id,
                self.workspace_id,
                self.actor_workspace_id,
                self.expected_workspace_sequence,
            )?,
            path,
            archived: self.archived,
            reason: self.reason,
        })
    }
}

impl AdoptSpecRevisionRequest {
    pub(crate) fn normalize(self) -> Result<Command, ModelError> {
        let sequence_path =
            parse_entity_path("sequence_path", self.sequence_path, EntityKind::Sequence)?;
        let spec_revision_path =
            parse_revision_path("spec_revision_path", self.spec_revision_path)?;
        Ok(Command::AdoptSpecRevision {
            header: normalize_header(
                self.command_id,
                self.workspace_id,
                self.actor_workspace_id,
                self.expected_workspace_sequence,
            )?,
            sequence_path,
            spec_revision_path,
        })
    }
}

impl RebaseCycleRequest {
    pub(crate) fn normalize(self) -> Result<Command, ModelError> {
        let cycle_path = parse_entity_path("cycle_path", self.cycle_path, EntityKind::Cycle)?;
        let spec_revision_path =
            parse_revision_path("spec_revision_path", self.spec_revision_path)?;
        validate_text("reason", &self.reason, MAX_TEXT_BYTES)?;
        Ok(Command::RebaseCycle {
            header: normalize_header(
                self.command_id,
                self.workspace_id,
                self.actor_workspace_id,
                self.expected_workspace_sequence,
            )?,
            cycle_path,
            spec_revision_path,
            reason: self.reason,
        })
    }
}

impl ReopenTaskRequest {
    pub(crate) fn normalize(self) -> Result<Command, ModelError> {
        validate_text("reason", &self.reason, MAX_TEXT_BYTES)?;
        let reason = self.reason.trim().to_owned();
        Ok(Command::ReopenTask {
            header: normalize_header(
                self.command_id,
                self.workspace_id,
                self.actor_workspace_id,
                self.expected_workspace_sequence,
            )?,
            task_path: parse_entity_path("task_path", self.task_path, EntityKind::Task)?,
            reason,
        })
    }
}

impl RecordCycleReviewRequest {
    pub(crate) fn normalize(self) -> Result<Command, ModelError> {
        validate_text("artifact_uri", &self.artifact_uri, MAX_WORKSPACE_BYTES)?;
        validate_sha256_digest("artifact_digest", &self.artifact_digest)?;
        Ok(Command::RecordCycleReview {
            header: normalize_header(
                self.command_id,
                self.workspace_id,
                self.actor_workspace_id,
                self.expected_workspace_sequence,
            )?,
            cycle_path: parse_entity_path("cycle_path", self.cycle_path, EntityKind::Cycle)?,
            review: CycleReviewDefinition {
                verdict: self.verdict,
                reviewed_commit_sha: normalize_git_sha(
                    "reviewed_commit_sha",
                    &self.reviewed_commit_sha,
                )?,
                artifact_uri: self.artifact_uri,
                artifact_digest: self.artifact_digest,
            },
        })
    }
}

impl CloseCycleRequest {
    pub(crate) fn normalize(self) -> Result<Command, ModelError> {
        validate_text(
            "publication_attestation_uri",
            &self.publication_attestation_uri,
            MAX_WORKSPACE_BYTES,
        )?;
        validate_sha256_digest(
            "publication_attestation_digest",
            &self.publication_attestation_digest,
        )?;
        Ok(Command::CloseCycle {
            header: normalize_header(
                self.command_id,
                self.workspace_id,
                self.actor_workspace_id,
                self.expected_workspace_sequence,
            )?,
            cycle_path: parse_entity_path("cycle_path", self.cycle_path, EntityKind::Cycle)?,
            published_commit_sha: normalize_git_sha(
                "published_commit_sha",
                &self.published_commit_sha,
            )?,
            publication_attestation_uri: self.publication_attestation_uri,
            publication_attestation_digest: self.publication_attestation_digest,
        })
    }
}

const _: fn(ReopenTaskRequest) -> Result<Command, ModelError> = ReopenTaskRequest::normalize;
const _: fn(RecordCycleReviewRequest) -> Result<Command, ModelError> =
    RecordCycleReviewRequest::normalize;
const _: fn(CloseCycleRequest) -> Result<Command, ModelError> = CloseCycleRequest::normalize;

impl CheckOutNextTaskRequest {
    pub(crate) fn normalize(self) -> Result<Command, ModelError> {
        let scope = self
            .scope
            .map(|value| parse_any_entity_path("scope", value))
            .transpose()?;
        if scope
            .as_ref()
            .is_some_and(|path| path.kind() == EntityKind::Task)
        {
            return Err(ModelError::InvalidField {
                field: "scope",
                reason: "must identify a project, initiative, sequence, or cycle",
            });
        }
        Ok(Command::CheckOutNextTask {
            header: normalize_header(
                self.command_id,
                self.workspace_id,
                self.actor_workspace_id,
                self.expected_workspace_sequence,
            )?,
            scope,
        })
    }
}

impl CheckInTaskRequest {
    pub(crate) fn normalize(self) -> Result<Command, ModelError> {
        let task_path = parse_entity_path("task_path", self.task_path, EntityKind::Task)?;
        if let Some(note) = &self.note {
            validate_text("note", note, MAX_TEXT_BYTES)?;
        }
        Ok(Command::CheckInTask {
            header: normalize_header(
                self.command_id,
                self.workspace_id,
                self.actor_workspace_id,
                self.expected_workspace_sequence,
            )?,
            task_path,
            note: self.note,
        })
    }
}

impl SetTaskStateRequest {
    pub(crate) fn normalize(self) -> Result<Command, ModelError> {
        let task_path = parse_entity_path("task_path", self.task_path, EntityKind::Task)?;
        if self.transition == TaskTransition::Block && self.note.is_none() {
            return Err(ModelError::MissingField("note"));
        }
        if let Some(note) = &self.note {
            validate_text("note", note, MAX_TEXT_BYTES)?;
        }
        Ok(Command::SetTaskState {
            header: normalize_header(
                self.command_id,
                self.workspace_id,
                self.actor_workspace_id,
                self.expected_workspace_sequence,
            )?,
            task_path,
            transition: self.transition,
            note: self.note,
        })
    }
}

impl RecordGitCommitRequest {
    pub(crate) fn normalize(self) -> Result<Command, ModelError> {
        let target_path = parse_any_entity_path("target_path", self.target_path)?;
        validate_text("repository", &self.repository, MAX_WORKSPACE_BYTES)?;
        let commit_sha = normalize_git_sha("commit_sha", &self.commit_sha)?;
        Ok(Command::RecordGitCommit {
            header: normalize_header(
                self.command_id,
                self.workspace_id,
                self.actor_workspace_id,
                self.expected_workspace_sequence,
            )?,
            target_path,
            commit: GitCommitDefinition {
                repository: self.repository,
                commit_sha,
            },
        })
    }
}

impl SupersedeGitCommitRequest {
    pub(crate) fn normalize(self) -> Result<Command, ModelError> {
        validate_text("repository", &self.repository, MAX_WORKSPACE_BYTES)?;
        validate_text("reason", &self.reason, MAX_TEXT_BYTES)?;
        let commit_sha = normalize_git_sha("commit_sha", &self.commit_sha)?;
        let replacement = self
            .replacement
            .map(|replacement| {
                Ok(NormalizedGitCommitReplacement {
                    target_path: parse_any_entity_path(
                        "replacement.target_path",
                        replacement.target_path,
                    )?,
                    commit: GitCommitDefinition {
                        repository: self.repository.clone(),
                        commit_sha: normalize_git_sha(
                            "replacement.commit_sha",
                            &replacement.commit_sha,
                        )?,
                    },
                })
            })
            .transpose()?;
        Ok(Command::SupersedeGitCommit {
            header: normalize_header(
                self.command_id,
                self.workspace_id,
                self.actor_workspace_id,
                self.expected_workspace_sequence,
            )?,
            commit: GitCommitDefinition {
                repository: self.repository,
                commit_sha,
            },
            replacement,
            reason: self.reason,
        })
    }
}

impl WorkQueueRequest {
    pub(crate) fn normalize(self) -> Result<NormalizedWorkQueueRequest, ModelError> {
        let scope = self
            .scope
            .map(|value| parse_any_entity_path("scope", value))
            .transpose()?;
        if scope
            .as_ref()
            .is_some_and(|path| path.kind() == EntityKind::Task)
        {
            return Err(ModelError::InvalidField {
                field: "scope",
                reason: "must identify a project, initiative, sequence, or cycle",
            });
        }
        Ok(NormalizedWorkQueueRequest {
            workspace_id: WorkspaceId::parse(self.workspace_id)?,
            scope,
            include_archived: self.include_archived.unwrap_or(false),
        })
    }
}

impl GetWorkspacesRequest {
    pub(crate) fn normalize(self) -> NormalizedGetWorkspacesRequest {
        NormalizedGetWorkspacesRequest {
            limit: self.limit.unwrap_or(100).clamp(1, 1_000),
        }
    }
}

impl WorkspaceCursorRequest {
    pub(crate) fn normalize(self) -> Result<NormalizedWorkspaceCursorRequest, ModelError> {
        Ok(NormalizedWorkspaceCursorRequest {
            workspace_id: WorkspaceId::parse(self.workspace_id)?,
        })
    }
}

impl PurgeWorkspaceRequest {
    /// Validate the workspace identity, incarnation, cursor, and exact confirmation.
    ///
    /// # Errors
    ///
    /// Returns an error when any field violates the guarded workspace-purge contract.
    pub(crate) fn normalize(self) -> Result<NormalizedPurgeWorkspaceRequest, ModelError> {
        let workspace_id = WorkspaceId::parse(self.workspace_id)?;
        let workspace_incarnation = WorkspaceIncarnation::parse(self.workspace_incarnation)?;
        if self.expected_workspace_sequence <= 0 {
            return Err(ModelError::InvalidField {
                field: "expected_workspace_sequence",
                reason: "must be greater than zero",
            });
        }
        let expected_confirmation = format!(
            "purge:{}#{}@{}",
            workspace_id.0, workspace_incarnation.0, self.expected_workspace_sequence
        );
        if self.confirmation != expected_confirmation {
            return Err(ModelError::InvalidField {
                field: "confirmation",
                reason: "must exactly match the workspace incarnation and cursor",
            });
        }
        Ok(NormalizedPurgeWorkspaceRequest {
            workspace_id,
            workspace_incarnation,
            expected_workspace_sequence: self.expected_workspace_sequence,
        })
    }
}

const _: fn(PurgeWorkspaceRequest) -> Result<NormalizedPurgeWorkspaceRequest, ModelError> =
    PurgeWorkspaceRequest::normalize;

impl TimelineRequest {
    pub(crate) fn normalize(self) -> Result<NormalizedTimelineRequest, ModelError> {
        Ok(NormalizedTimelineRequest {
            workspace_id: WorkspaceId::parse(self.workspace_id)?,
            subject_path: self
                .subject_path
                .map(|value| {
                    SubjectPath::parse(value).map_err(|error| ModelError::InvalidPath {
                        field: "subject_path",
                        message: error.to_string(),
                    })
                })
                .transpose()?,
            limit: self.limit.unwrap_or(250).clamp(1, 2_000),
        })
    }
}

impl ReviewCommitsRequest {
    pub(crate) fn normalize(self) -> Result<NormalizedReviewCommitsRequest, ModelError> {
        Ok(NormalizedReviewCommitsRequest {
            workspace_id: WorkspaceId::parse(self.workspace_id)?,
            target_path: parse_any_entity_path("target_path", self.target_path)?,
        })
    }
}

impl CreateCoordinationRunRequest {
    pub(crate) fn normalize(self) -> Result<Command, ModelError> {
        validate_code("code", &self.code)?;
        validate_ordinal("ordinal", self.ordinal)?;
        validate_text("title", &self.title, MAX_TEXT_BYTES)?;
        validate_identifier("kind", &self.kind)?;
        let owner_project_path = parse_entity_path(
            "owner_project_path",
            self.owner_project_path,
            EntityKind::Project,
        )?;
        let participants = normalize_participants(self.participants)?;
        if !participants
            .iter()
            .any(|participant| participant.project_path == owner_project_path)
        {
            return Err(ModelError::MissingOwnerParticipant);
        }
        Ok(Command::CreateCoordinationRun {
            header: normalize_header(
                self.command_id,
                self.workspace_id,
                self.actor_workspace_id,
                self.expected_workspace_sequence,
            )?,
            owner_project_path,
            code: self.code,
            ordinal: self.ordinal,
            title: self.title,
            kind: self.kind,
            participants,
        })
    }
}

impl IssueHandoffRequest {
    pub(crate) fn normalize(self) -> Result<Command, ModelError> {
        validate_code("code", &self.code)?;
        validate_ordinal("ordinal", self.ordinal)?;
        validate_text("objective", &self.objective, MAX_TEXT_BYTES)?;
        let issuer_project_path = parse_entity_path(
            "issuer_project_path",
            self.issuer_project_path,
            EntityKind::Project,
        )?;
        let recipient_project_path = parse_entity_path(
            "recipient_project_path",
            self.recipient_project_path,
            EntityKind::Project,
        )?;
        if issuer_project_path == recipient_project_path {
            return Err(ModelError::SameHandoffProject);
        }
        Ok(Command::IssueHandoff {
            header: normalize_header(
                self.command_id,
                self.workspace_id,
                self.actor_workspace_id,
                self.expected_workspace_sequence,
            )?,
            run_id: parse_entity_id("run_id", &self.run_id)?,
            issuer_project_path,
            recipient_project_path,
            code: self.code,
            ordinal: self.ordinal,
            objective: self.objective,
        })
    }
}

impl PublishCandidateRequest {
    pub(crate) fn normalize(self) -> Result<Command, ModelError> {
        validate_text("repository", &self.repository, MAX_WORKSPACE_BYTES)?;
        validate_text("report_uri", &self.report_uri, MAX_WORKSPACE_BYTES)?;
        validate_sha256_digest("report_digest", &self.report_digest)?;
        Ok(Command::PublishCandidate {
            header: normalize_header(
                self.command_id,
                self.workspace_id,
                self.actor_workspace_id,
                self.expected_workspace_sequence,
            )?,
            handoff_id: parse_entity_id("handoff_id", &self.handoff_id)?,
            repository: self.repository,
            commit_sha: normalize_git_sha("commit_sha", &self.commit_sha)?,
            report_uri: self.report_uri,
            report_digest: self.report_digest,
        })
    }
}

impl SetHandoffStateRequest {
    pub(crate) fn normalize(self) -> Result<Command, ModelError> {
        if matches!(
            self.transition,
            HandoffTransition::Reject | HandoffTransition::Supersede
        ) && self.note.is_none()
        {
            return Err(ModelError::MissingField("note"));
        }
        if let Some(note) = &self.note {
            validate_text("note", note, MAX_TEXT_BYTES)?;
        }
        Ok(Command::SetHandoffState {
            header: normalize_header(
                self.command_id,
                self.workspace_id,
                self.actor_workspace_id,
                self.expected_workspace_sequence,
            )?,
            handoff_id: parse_entity_id("handoff_id", &self.handoff_id)?,
            transition: self.transition,
            note: self.note,
        })
    }
}

impl SetHandoffBlockedRequest {
    pub(crate) fn normalize(self) -> Result<Command, ModelError> {
        validate_text("reason", &self.reason, MAX_TEXT_BYTES)?;
        Ok(Command::SetHandoffBlocked {
            header: normalize_header(
                self.command_id,
                self.workspace_id,
                self.actor_workspace_id,
                self.expected_workspace_sequence,
            )?,
            handoff_id: parse_entity_id("handoff_id", &self.handoff_id)?,
            blocked: self.blocked,
            reason: self.reason,
        })
    }
}

impl SetCoordinationRunStateRequest {
    pub(crate) fn normalize(self) -> Result<Command, ModelError> {
        if matches!(
            self.transition,
            CoordinationRunTransition::Block | CoordinationRunTransition::Supersede
        ) && self.note.is_none()
        {
            return Err(ModelError::MissingField("note"));
        }
        if let Some(note) = &self.note {
            validate_text("note", note, MAX_TEXT_BYTES)?;
        }
        Ok(Command::SetCoordinationRunState {
            header: normalize_header(
                self.command_id,
                self.workspace_id,
                self.actor_workspace_id,
                self.expected_workspace_sequence,
            )?,
            run_id: parse_entity_id("run_id", &self.run_id)?,
            transition: self.transition,
            note: self.note,
        })
    }
}

impl CoordinationRunsRequest {
    pub(crate) fn normalize(self) -> Result<NormalizedCoordinationRunsRequest, ModelError> {
        if self.owner_project_path.is_some() && self.workspace_id.is_none() {
            return Err(ModelError::MissingField("workspace_id"));
        }
        Ok(NormalizedCoordinationRunsRequest {
            workspace_id: self.workspace_id.map(WorkspaceId::parse).transpose()?,
            owner_project_path: self
                .owner_project_path
                .map(|value| parse_entity_path("owner_project_path", value, EntityKind::Project))
                .transpose()?,
            include_terminal: self.include_terminal.unwrap_or(false),
        })
    }
}

fn normalize_header(
    command_id: String,
    workspace_id: String,
    actor_workspace_id: Option<String>,
    expected_workspace_sequence: i64,
) -> Result<CommandHeader, ModelError> {
    if expected_workspace_sequence < 0 {
        return Err(ModelError::InvalidField {
            field: "expected_workspace_sequence",
            reason: "must be zero or greater",
        });
    }
    let actor_workspace_id = actor_workspace_id.unwrap_or_else(|| workspace_id.clone());
    validate_text(
        "actor_workspace_id",
        &actor_workspace_id,
        MAX_WORKSPACE_BYTES,
    )?;
    Ok(CommandHeader {
        command_id: CommandId::parse("command_id", command_id)?,
        workspace_id: WorkspaceId::parse(workspace_id)?,
        actor_workspace_id: WorkspaceId(actor_workspace_id),
        expected_workspace_sequence,
    })
}

fn normalize_participants(
    participants: Vec<CoordinationParticipantInput>,
) -> Result<Vec<NormalizedCoordinationParticipant>, ModelError> {
    if participants.is_empty() {
        return Err(ModelError::MissingField("participants"));
    }
    if participants.len() > MAX_PARTICIPANTS {
        return Err(ModelError::TooManyValues {
            field: "participants",
            maximum: MAX_PARTICIPANTS,
        });
    }
    let mut project_paths = HashSet::with_capacity(participants.len());
    let mut ordinals = HashSet::with_capacity(participants.len());
    let mut normalized = Vec::with_capacity(participants.len());
    for participant in participants {
        let project_path = parse_entity_path(
            "participant.project_path",
            participant.project_path,
            EntityKind::Project,
        )?;
        validate_ordinal("participant.ordinal", participant.ordinal)?;
        validate_identifier("participant.role", &participant.role)?;
        if !project_paths.insert(project_path.clone()) {
            return Err(ModelError::DuplicateValue {
                field: "participant.project_path",
                value: project_path.as_str().to_owned(),
            });
        }
        if !ordinals.insert(participant.ordinal) {
            return Err(ModelError::DuplicateValue {
                field: "participant.ordinal",
                value: participant.ordinal.to_string(),
            });
        }
        normalized.push(NormalizedCoordinationParticipant {
            project_path,
            ordinal: participant.ordinal,
            role: participant.role,
        });
    }
    normalized.sort_by_key(|participant| participant.ordinal);
    Ok(normalized)
}

fn normalize_tasks(
    tasks: Vec<TaskDefinitionInput>,
    cycle_path: &EntityPath,
) -> Result<Vec<NormalizedTaskInput>, ModelError> {
    if tasks.len() > MAX_TASKS {
        return Err(ModelError::TooManyValues {
            field: "tasks",
            maximum: MAX_TASKS,
        });
    }
    let mut paths = HashSet::with_capacity(tasks.len());
    let mut normalized = tasks
        .into_iter()
        .map(normalize_task)
        .collect::<Result<Vec<_>, _>>()?;
    for task in &normalized {
        if task.path.parent().as_ref() != Some(cycle_path) {
            return Err(ModelError::InvalidField {
                field: "task.path",
                reason: "must be a direct child of the cycle path",
            });
        }
        if !paths.insert(task.path.clone()) {
            return Err(ModelError::DuplicateValue {
                field: "task.path",
                value: task.path.as_str().to_owned(),
            });
        }
        if task
            .depends_on
            .iter()
            .any(|dependency| dependency == &task.path)
        {
            return Err(ModelError::SelfDependency(task.path.as_str().to_owned()));
        }
    }
    normalized.sort_by_key(|task| task.path.ordinal());
    Ok(normalized)
}

fn normalize_task(task: TaskDefinitionInput) -> Result<NormalizedTaskInput, ModelError> {
    normalize_task_fields(task, "task.path", "task.title", "task.depends_on")
}

fn normalize_task_fields(
    task: TaskDefinitionInput,
    path_field: &'static str,
    title_field: &'static str,
    dependency_field: &'static str,
) -> Result<NormalizedTaskInput, ModelError> {
    let path = parse_entity_path(path_field, task.path, EntityKind::Task)?;
    validate_text(title_field, &task.title, MAX_TEXT_BYTES)?;
    if task.depends_on.len() > MAX_DEPENDENCIES {
        return Err(ModelError::TooManyValues {
            field: dependency_field,
            maximum: MAX_DEPENDENCIES,
        });
    }
    let mut dependencies = HashSet::with_capacity(task.depends_on.len());
    let mut normalized_dependencies = Vec::with_capacity(task.depends_on.len());
    for dependency in task.depends_on {
        let dependency = parse_entity_path(dependency_field, dependency, EntityKind::Task)?;
        if dependency.parent() != path.parent() {
            return Err(ModelError::InvalidField {
                field: dependency_field,
                reason: "must identify a task in the same cycle",
            });
        }
        if !dependencies.insert(dependency.clone()) {
            return Err(ModelError::DuplicateValue {
                field: dependency_field,
                value: dependency.as_str().to_owned(),
            });
        }
        normalized_dependencies.push(dependency);
    }
    Ok(NormalizedTaskInput {
        path,
        title: task.title,
        depends_on: normalized_dependencies,
    })
}

fn parse_any_entity_path(field: &'static str, value: String) -> Result<EntityPath, ModelError> {
    EntityPath::parse(value).map_err(|error| ModelError::InvalidPath {
        field,
        message: error.to_string(),
    })
}

fn parse_entity_path(
    field: &'static str,
    value: String,
    expected_kind: EntityKind,
) -> Result<EntityPath, ModelError> {
    let path = parse_any_entity_path(field, value)?;
    if path.kind() != expected_kind {
        return Err(ModelError::InvalidField {
            field,
            reason: "has the wrong hierarchy depth for this operation",
        });
    }
    Ok(path)
}

fn parse_revision_path(field: &'static str, value: String) -> Result<RevisionPath, ModelError> {
    RevisionPath::parse(value).map_err(|error| ModelError::InvalidPath {
        field,
        message: error.to_string(),
    })
}

fn parse_entity_id(field: &'static str, value: &str) -> Result<String, ModelError> {
    let parsed = Uuid::parse_str(value).map_err(|_| ModelError::InvalidField {
        field,
        reason: "must be a UUIDv7",
    })?;
    if parsed.get_version_num() != 7 {
        return Err(ModelError::InvalidField {
            field,
            reason: "must be a UUIDv7",
        });
    }
    Ok(parsed.to_string())
}

fn normalize_git_sha(field: &'static str, value: &str) -> Result<String, ModelError> {
    if !matches!(value.len(), 40 | 64) || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(ModelError::InvalidField {
            field,
            reason: "must be a full 40- or 64-character hexadecimal Git object ID",
        });
    }
    Ok(value.to_ascii_lowercase())
}

fn validate_sha256_digest(field: &'static str, value: &str) -> Result<(), ModelError> {
    let Some(hex_digest) = value.strip_prefix("sha256:") else {
        return Err(ModelError::InvalidField {
            field,
            reason: "must be 'sha256:' followed by 64 lowercase hexadecimal characters",
        });
    };
    if hex_digest.len() != 64
        || !hex_digest
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(ModelError::InvalidField {
            field,
            reason: "must be 'sha256:' followed by 64 lowercase hexadecimal characters",
        });
    }
    Ok(())
}

fn validate_code(field: &'static str, value: &str) -> Result<(), ModelError> {
    validate_identifier(field, value)
}

fn validate_ordinal(field: &'static str, value: u32) -> Result<(), ModelError> {
    if value == 0 || value > MAX_ORDINAL {
        return Err(ModelError::InvalidField {
            field,
            reason: "must be between 1 and 1000000",
        });
    }
    Ok(())
}

fn validate_identifier(field: &'static str, value: &str) -> Result<(), ModelError> {
    validate_text(field, value, MAX_IDENTIFIER_BYTES)?;
    if value
        .bytes()
        .any(|byte| !byte.is_ascii_alphanumeric() && !b"-_.:/@".contains(&byte))
    {
        return Err(ModelError::InvalidField {
            field,
            reason: "must use ASCII letters, digits, '-', '_', '.', ':', '/', or '@'",
        });
    }
    Ok(())
}

fn validate_text(field: &'static str, value: &str, maximum: usize) -> Result<(), ModelError> {
    if value.trim().is_empty() {
        return Err(ModelError::MissingField(field));
    }
    if value.len() > maximum {
        return Err(ModelError::InvalidField {
            field,
            reason: "is too long",
        });
    }
    if value.chars().any(|character| {
        character.is_control() && character != '\n' && character != '\r' && character != '\t'
    }) {
        return Err(ModelError::InvalidField {
            field,
            reason: "contains control characters",
        });
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ModelError {
    External(String),
    MissingField(&'static str),
    MissingMutation,
    MissingOwnerParticipant,
    SameHandoffProject,
    InvalidField {
        field: &'static str,
        reason: &'static str,
    },
    InvalidPath {
        field: &'static str,
        message: String,
    },
    DuplicateValue {
        field: &'static str,
        value: String,
    },
    SelfDependency(String),
    TooManyValues {
        field: &'static str,
        maximum: usize,
    },
}

impl fmt::Display for ModelError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::External(message) => formatter.write_str(message),
            Self::MissingField(field) => write!(formatter, "invalid input: {field} is required"),
            Self::MissingMutation => {
                formatter.write_str("invalid input: update_entity requires new_path or title")
            }
            Self::MissingOwnerParticipant => formatter.write_str(
                "invalid input: coordination run participants must include owner_project_path",
            ),
            Self::SameHandoffProject => formatter
                .write_str("invalid input: handoff issuer and recipient projects must differ"),
            Self::InvalidField { field, reason } => {
                write!(formatter, "invalid input: {field} {reason}")
            }
            Self::InvalidPath { field, message } => {
                write!(formatter, "invalid input: {field}: {message}")
            }
            Self::DuplicateValue { field, value } => {
                write!(formatter, "invalid input: duplicate {field} '{value}'")
            }
            Self::SelfDependency(code) => {
                write!(formatter, "invalid input: task '{code}' depends on itself")
            }
            Self::TooManyValues { field, maximum } => {
                write!(
                    formatter,
                    "invalid input: {field} exceeds maximum {maximum}"
                )
            }
        }
    }
}

impl std::error::Error for ModelError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn header() -> (String, String, Option<String>, i64) {
        ("cmd-1".into(), "/repo".into(), None, 0)
    }

    fn valid_digest() -> String {
        format!("sha256:{}", "a".repeat(64))
    }

    #[test]
    fn checkout_semantics_task_status_uses_only_checked_out_spelling() {
        assert_eq!(
            TaskStatus::parse("checked_out").map(TaskStatus::as_str),
            Some("checked_out")
        );
        let removed_status = ["checked", "in"].join("_");
        assert_eq!(TaskStatus::parse(&removed_status), None);
        assert!(serde_json::from_str::<TaskStatus>(&format!("\"{removed_status}\"")).is_err());
        assert_eq!(
            serde_json::to_string(&EventKind::TaskCheckedIn).expect("checkin event kind"),
            "\"task_checked_in\""
        );
        assert_eq!(
            serde_json::from_str::<EventKind>("\"task_checked_in\"").expect("checkin event kind"),
            EventKind::TaskCheckedIn
        );
        let payload = EventPayload::TaskCheckedIn {
            task_id: "task-id".into(),
            previous: TaskStatus::CheckedOut,
            checked_out_by_workspace_id: "/workspace".into(),
            note: None,
        };
        let payload_json = serde_json::to_string(&payload).expect("checkin payload");
        assert!(payload_json.contains("\"type\":\"task_checked_in\""));
        assert!(payload_json.contains("\"checked_out_by_workspace_id\":\"/workspace\""));
    }

    fn purge_request(
        workspace_id: &str,
        workspace_incarnation: &str,
        expected_workspace_sequence: i64,
        confirmation: String,
    ) -> PurgeWorkspaceRequest {
        PurgeWorkspaceRequest {
            workspace_id: workspace_id.into(),
            workspace_incarnation: workspace_incarnation.into(),
            expected_workspace_sequence,
            confirmation,
        }
    }

    #[test]
    fn workspace_purge_normalization_accepts_exact_cursor_bound_confirmation() {
        let workspace_id = "/repo";
        let incarnation = Uuid::now_v7().to_string();
        let cursor = 42;
        let request = purge_request(
            workspace_id,
            &incarnation,
            cursor,
            format!("purge:{workspace_id}#{incarnation}@{cursor}"),
        );

        let normalized = request.normalize().expect("normalized purge");

        assert_eq!(normalized.workspace_id(), workspace_id);
        assert_eq!(normalized.workspace_incarnation(), incarnation);
        assert_eq!(normalized.expected_workspace_sequence(), cursor);
    }

    #[test]
    fn workspace_purge_normalization_rejects_invalid_incarnation() {
        let canonical = Uuid::now_v7().to_string();
        for incarnation in [
            String::new(),
            canonical.to_ascii_uppercase(),
            format!("{{{canonical}}}"),
            "not-a-uuid".into(),
            "a".repeat(1_025),
        ] {
            let request = purge_request(
                "/repo",
                &incarnation,
                1,
                format!("purge:/repo#{incarnation}@1"),
            );

            assert!(matches!(
                request.normalize(),
                Err(ModelError::InvalidField {
                    field: "workspace_incarnation",
                    ..
                } | ModelError::MissingField("workspace_incarnation"))
            ));
        }
    }

    #[test]
    fn workspace_purge_normalization_rejects_nonpositive_cursor() {
        let incarnation = Uuid::now_v7().to_string();
        for cursor in [0, -1] {
            let request = purge_request(
                "/repo",
                &incarnation,
                cursor,
                format!("purge:/repo#{incarnation}@{cursor}"),
            );

            assert!(matches!(
                request.normalize(),
                Err(ModelError::InvalidField {
                    field: "expected_workspace_sequence",
                    ..
                })
            ));
        }
    }

    #[test]
    fn workspace_purge_normalization_rejects_mismatched_confirmation() {
        let incarnation = Uuid::now_v7().to_string();
        let request = purge_request(
            "/repo",
            &incarnation,
            7,
            format!("purge:/repo#{incarnation}@7 "),
        );

        assert!(matches!(
            request.normalize(),
            Err(ModelError::InvalidField {
                field: "confirmation",
                ..
            })
        ));
    }

    #[test]
    fn workspace_purge_normalization_preserves_live_workspace_controls() {
        let incarnation = Uuid::now_v7().to_string();
        for workspace_id in ["/repo\tchild", "/repo\nchild", "/repo\rchild"] {
            let confirmation = format!("purge:{workspace_id}#{incarnation}@9");
            let normalized = purge_request(workspace_id, &incarnation, 9, confirmation)
                .normalize()
                .expect("live workspace controls remain valid");
            assert_eq!(
                normalized.workspace_id().as_bytes(),
                workspace_id.as_bytes()
            );
        }

        let invalid = "/repo\u{0007}child";
        let request = purge_request(
            invalid,
            &incarnation,
            9,
            format!("purge:{invalid}#{incarnation}@9"),
        );
        assert!(matches!(
            request.normalize(),
            Err(ModelError::InvalidField {
                field: "workspace_id",
                ..
            })
        ));
    }

    #[test]
    fn cycle_rejects_duplicate_task_paths() {
        let (command_id, workspace_id, actor_workspace_id, expected_workspace_sequence) = header();
        let request = CreateCycleRequest {
            command_id,
            workspace_id,
            actor_workspace_id,
            expected_workspace_sequence,
            path: "P01/I01/S01/C01".into(),
            title: "First cycle".into(),
            tasks: vec![
                TaskDefinitionInput {
                    path: "P01/I01/S01/C01/T01".into(),
                    title: "One".into(),
                    depends_on: Vec::new(),
                },
                TaskDefinitionInput {
                    path: "P01/I01/S01/C01/T01".into(),
                    title: "Two".into(),
                    depends_on: Vec::new(),
                },
            ],
        };

        assert!(matches!(
            request.normalize(),
            Err(ModelError::DuplicateValue {
                field: "task.path",
                ..
            })
        ));
    }

    #[test]
    fn task_dependencies_must_use_the_same_cycle_path() {
        let (command_id, workspace_id, actor_workspace_id, expected_workspace_sequence) = header();
        let request = AddTaskRequest {
            command_id,
            workspace_id,
            actor_workspace_id,
            expected_workspace_sequence,
            path: "P01/I01/S01/C01/T02".into(),
            title: "Task".into(),
            depends_on: vec!["P01/I01/S01/C02/T01".into()],
        };

        assert!(matches!(
            request.normalize(),
            Err(ModelError::InvalidField {
                field: "depends_on",
                ..
            })
        ));
    }

    #[test]
    fn noncanonical_revision_path_is_rejected() {
        let (command_id, workspace_id, actor_workspace_id, expected_workspace_sequence) = header();
        let request = PublishSpecRevisionRequest {
            command_id,
            workspace_id,
            actor_workspace_id,
            expected_workspace_sequence,
            revision_path: "P01/I01@V01".into(),
            artifact_uri: "plans/specs/I01.md".into(),
            artifact_digest: valid_digest(),
        };

        assert!(matches!(
            request.normalize(),
            Err(ModelError::InvalidPath {
                field: "revision_path",
                ..
            })
        ));
    }

    #[test]
    fn blocked_transition_requires_a_note() {
        let (command_id, workspace_id, actor_workspace_id, expected_workspace_sequence) = header();
        let request = SetTaskStateRequest {
            command_id,
            workspace_id,
            actor_workspace_id,
            expected_workspace_sequence,
            task_path: "P01/I01/S01/C01/T01".into(),
            transition: TaskTransition::Block,
            note: None,
        };

        assert_eq!(
            request.normalize().unwrap_err(),
            ModelError::MissingField("note")
        );
    }

    #[test]
    fn actor_workspace_defaults_to_the_target_workspace() {
        let (command_id, workspace_id, actor_workspace_id, expected_workspace_sequence) = header();
        let command = CreateProjectRequest {
            command_id,
            workspace_id,
            actor_workspace_id,
            expected_workspace_sequence,
            path: "P01".into(),
            title: "Project".into(),
            repository: "/repo".into(),
        }
        .normalize()
        .expect("project command");

        assert_eq!(command.header().actor_workspace_id(), "/repo");
    }

    #[test]
    fn explicit_actor_workspace_preserves_cross_domain_attribution() {
        let command = CreateProjectRequest {
            command_id: "cmd-cross-domain".into(),
            workspace_id: "/target".into(),
            actor_workspace_id: Some("/source".into()),
            expected_workspace_sequence: 0,
            path: "P01".into(),
            title: "Project".into(),
            repository: "/target".into(),
        }
        .normalize()
        .expect("project command");

        assert_eq!(command.header().actor_workspace_id(), "/source");
    }

    #[test]
    fn git_commit_requires_a_full_object_id() {
        let (command_id, workspace_id, actor_workspace_id, expected_workspace_sequence) = header();
        let request = RecordGitCommitRequest {
            command_id,
            workspace_id,
            actor_workspace_id,
            expected_workspace_sequence,
            target_path: "P01/I01/S01/C01/T01".into(),
            repository: "/repo".into(),
            commit_sha: "abc123".into(),
        };

        assert!(matches!(
            request.normalize(),
            Err(ModelError::InvalidField {
                field: "commit_sha",
                ..
            })
        ));
    }

    #[test]
    fn artifact_digest_accepts_canonical_sha256() {
        let (command_id, workspace_id, actor_workspace_id, expected_workspace_sequence) = header();
        let request = PublishSpecRevisionRequest {
            command_id,
            workspace_id,
            actor_workspace_id,
            expected_workspace_sequence,
            revision_path: "P01/I01/V01".into(),
            artifact_uri: "plans/specs/I01.md".into(),
            artifact_digest: valid_digest(),
        };

        assert!(request.normalize().is_ok());
    }

    #[test]
    fn artifact_digest_rejects_noncanonical_sha256() {
        for artifact_digest in [
            format!("sha256:{}", "a".repeat(63)),
            format!("sha256:{}", "A".repeat(64)),
            format!("sha256:{}g", "a".repeat(63)),
            format!("sha512:{}", "a".repeat(64)),
        ] {
            let (command_id, workspace_id, actor_workspace_id, expected_workspace_sequence) =
                header();
            let request = PublishSpecRevisionRequest {
                command_id,
                workspace_id,
                actor_workspace_id,
                expected_workspace_sequence,
                revision_path: "P01/I01/V01".into(),
                artifact_uri: "plans/specs/I01.md".into(),
                artifact_digest,
            };

            assert!(matches!(
                request.normalize(),
                Err(ModelError::InvalidField {
                    field: "artifact_digest",
                    ..
                })
            ));
        }
    }

    #[test]
    fn report_digest_accepts_canonical_sha256() {
        let (command_id, workspace_id, actor_workspace_id, expected_workspace_sequence) = header();
        let request = PublishCandidateRequest {
            command_id,
            workspace_id,
            actor_workspace_id,
            expected_workspace_sequence,
            handoff_id: Uuid::now_v7().to_string(),
            repository: "/repo".into(),
            commit_sha: "a".repeat(40),
            report_uri: "plans/reviews/H01.md".into(),
            report_digest: valid_digest(),
        };

        assert!(request.normalize().is_ok());
    }

    #[test]
    fn report_digest_rejects_noncanonical_sha256() {
        for report_digest in [
            format!("sha256:{}", "a".repeat(65)),
            format!("sha256:{}", "A".repeat(64)),
            format!("sha256:g{}", "a".repeat(63)),
            format!("sha-256:{}", "a".repeat(64)),
        ] {
            let (command_id, workspace_id, actor_workspace_id, expected_workspace_sequence) =
                header();
            let request = PublishCandidateRequest {
                command_id,
                workspace_id,
                actor_workspace_id,
                expected_workspace_sequence,
                handoff_id: Uuid::now_v7().to_string(),
                repository: "/repo".into(),
                commit_sha: "a".repeat(40),
                report_uri: "plans/reviews/H01.md".into(),
                report_digest,
            };

            assert!(matches!(
                request.normalize(),
                Err(ModelError::InvalidField {
                    field: "report_digest",
                    ..
                })
            ));
        }
    }
}
