use std::{collections::HashSet, fmt};

use rmcp::schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const MAX_IDENTIFIER_BYTES: usize = 160;
const MAX_WORKSPACE_BYTES: usize = 1_024;
const MAX_TEXT_BYTES: usize = 4_096;
const MAX_TASKS: usize = 256;
const MAX_DEPENDENCIES: usize = 64;
const MAX_PARTICIPANTS: usize = 128;
const MAX_ORDINAL: u32 = 1_000_000;
#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct CreateProjectRequest {
    pub command_id: String,
    pub workspace_id: String,
    pub actor_workspace_id: Option<String>,
    pub expected_workspace_sequence: i64,
    pub code: String,
    pub ordinal: u32,
    pub title: String,
    pub repository: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct CreateInitiativeRequest {
    pub command_id: String,
    pub workspace_id: String,
    pub actor_workspace_id: Option<String>,
    pub expected_workspace_sequence: i64,
    pub project_id: String,
    pub code: String,
    pub ordinal: u32,
    pub title: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct PublishSpecRevisionRequest {
    pub command_id: String,
    pub workspace_id: String,
    pub actor_workspace_id: Option<String>,
    pub expected_workspace_sequence: i64,
    pub owner_kind: RevisionOwnerKind,
    pub owner_id: String,
    pub revision: String,
    pub artifact_uri: String,
    pub artifact_digest: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct CreateSequenceRequest {
    pub command_id: String,
    pub workspace_id: String,
    pub actor_workspace_id: Option<String>,
    pub expected_workspace_sequence: i64,
    pub initiative_id: String,
    pub spec_revision_id: String,
    pub code: String,
    pub ordinal: u32,
    pub title: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct CreateCycleRequest {
    pub command_id: String,
    pub workspace_id: String,
    pub actor_workspace_id: Option<String>,
    pub expected_workspace_sequence: i64,
    pub sequence_id: String,
    pub code: String,
    pub ordinal: u32,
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
    pub cycle_id: String,
    pub code: String,
    pub ordinal: u32,
    pub title: String,
    #[serde(default)]
    pub depends_on: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct TaskDefinitionInput {
    pub code: String,
    pub ordinal: u32,
    pub title: String,
    /// A dependency may be another task code in this cycle request or an existing task `UUIDv7`.
    #[serde(default)]
    pub depends_on: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct UpdateEntityRequest {
    pub command_id: String,
    pub workspace_id: String,
    pub actor_workspace_id: Option<String>,
    pub expected_workspace_sequence: i64,
    pub entity_kind: EntityKind,
    pub entity_id: String,
    pub code: Option<String>,
    pub ordinal: Option<u32>,
    pub title: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct SetEntityArchivedRequest {
    pub command_id: String,
    pub workspace_id: String,
    pub actor_workspace_id: Option<String>,
    pub expected_workspace_sequence: i64,
    pub entity_kind: EntityKind,
    pub entity_id: String,
    pub archived: bool,
    pub reason: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct AdoptSpecRevisionRequest {
    pub command_id: String,
    pub workspace_id: String,
    pub actor_workspace_id: Option<String>,
    pub expected_workspace_sequence: i64,
    pub sequence_id: String,
    pub spec_revision_id: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct RebaseCycleRequest {
    pub command_id: String,
    pub workspace_id: String,
    pub actor_workspace_id: Option<String>,
    pub expected_workspace_sequence: i64,
    pub cycle_id: String,
    pub spec_revision_id: String,
    pub reason: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct CheckInNextTaskRequest {
    pub command_id: String,
    pub workspace_id: String,
    pub actor_workspace_id: Option<String>,
    pub expected_workspace_sequence: i64,
    pub project_id: Option<String>,
    pub initiative_id: Option<String>,
    pub sequence_id: Option<String>,
    pub cycle_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct CheckOutTaskRequest {
    pub command_id: String,
    pub workspace_id: String,
    pub actor_workspace_id: Option<String>,
    pub expected_workspace_sequence: i64,
    pub task_id: String,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct SetTaskStateRequest {
    pub command_id: String,
    pub workspace_id: String,
    pub actor_workspace_id: Option<String>,
    pub expected_workspace_sequence: i64,
    pub task_id: String,
    pub transition: TaskTransition,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct RecordGitCommitRequest {
    pub command_id: String,
    pub workspace_id: String,
    pub actor_workspace_id: Option<String>,
    pub expected_workspace_sequence: i64,
    pub entity_kind: EntityKind,
    pub entity_id: String,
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
    pub entity_kind: EntityKind,
    pub entity_id: String,
    pub commit_sha: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct WorkQueueRequest {
    pub workspace_id: String,
    pub project_id: Option<String>,
    pub initiative_id: Option<String>,
    pub sequence_id: Option<String>,
    pub include_archived: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct TimelineRequest {
    pub workspace_id: String,
    pub subject_id: Option<String>,
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct ReviewCommitsRequest {
    pub workspace_id: String,
    pub entity_kind: EntityKind,
    pub entity_id: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct CoordinationParticipantInput {
    pub project_id: String,
    pub ordinal: u32,
    pub role: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct CreateCoordinationRunRequest {
    pub command_id: String,
    pub workspace_id: String,
    pub actor_workspace_id: Option<String>,
    pub expected_workspace_sequence: i64,
    pub owner_project_id: String,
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
    pub issuer_project_id: String,
    pub recipient_project_id: String,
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
    pub owner_project_id: Option<String>,
    pub include_terminal: Option<bool>,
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
    CheckedIn,
    Blocked,
    Completed,
}

impl TaskStatus {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::CheckedIn => "checked_in",
            Self::Blocked => "blocked",
            Self::Completed => "completed",
        }
    }

    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "pending" => Some(Self::Pending),
            "checked_in" => Some(Self::CheckedIn),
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
pub struct EntityDefinition {
    pub entity_id: String,
    pub code: String,
    pub ordinal: u32,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProjectDefinition {
    pub entity: EntityDefinition,
    pub repository: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CoordinationParticipantDefinition {
    pub project_id: String,
    pub ordinal: u32,
    pub role: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CoordinationRunDefinition {
    pub run_id: String,
    pub code: String,
    pub ordinal: u32,
    pub title: String,
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HandoffDefinition {
    pub handoff_id: String,
    pub code: String,
    pub ordinal: u32,
    pub objective: String,
    pub issuer_project_id: String,
    pub recipient_project_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CandidateDefinition {
    pub candidate_id: String,
    pub project_id: String,
    pub repository: String,
    pub commit_sha: String,
    pub report_uri: String,
    pub report_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SpecRevisionDefinition {
    pub spec_revision_id: String,
    pub revision: String,
    pub artifact_uri: String,
    pub artifact_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TaskDefinition {
    pub entity: EntityDefinition,
    pub depends_on_task_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EntityFields {
    pub code: String,
    pub ordinal: u32,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct GitCommitDefinition {
    pub repository: String,
    pub commit_sha: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct GitCommitAttributionDefinition {
    pub entity_kind: EntityKind,
    pub entity_id: String,
    pub commit: GitCommitDefinition,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EventPayload {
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
    },
    EntityUpdated {
        entity_kind: EntityKind,
        entity_id: String,
        parent_id: Option<String>,
        previous: EntityFields,
        current: EntityFields,
    },
    EntityArchiveChanged {
        entity_kind: EntityKind,
        entity_id: String,
        archived: bool,
        reason: String,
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
    },
    TaskCheckedIn {
        task_id: String,
    },
    TaskCheckedOut {
        task_id: String,
        previous: TaskStatus,
        checked_in_by_workspace_id: String,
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
    },
    GitCommitSuperseded {
        previous: GitCommitAttributionDefinition,
        replacement: Option<GitCommitAttributionDefinition>,
        reason: String,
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
            Self::SequenceCreated { .. } => EventKind::SequenceCreated,
            Self::CycleCreated { .. } => EventKind::CycleCreated,
            Self::TaskAdded { .. } => EventKind::TaskAdded,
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
            Self::TaskCheckedIn { .. } => EventKind::TaskCheckedIn,
            Self::TaskCheckedOut { .. } => EventKind::TaskCheckedOut,
            Self::TaskStateChanged { current, .. } => match current {
                TaskStatus::Pending => EventKind::TaskCheckedOut,
                TaskStatus::Blocked => EventKind::TaskBlocked,
                TaskStatus::Completed => EventKind::TaskCompleted,
                TaskStatus::CheckedIn => EventKind::TaskCheckedIn,
            },
            Self::GitCommitRecorded { .. } => EventKind::GitCommitRecorded,
            Self::GitCommitSuperseded { .. } => EventKind::GitCommitSuperseded,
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
    pub fn subject_id(&self) -> &str {
        match self {
            Self::ProjectCreated { project } => &project.entity.entity_id,
            Self::InitiativeCreated { initiative, .. } => &initiative.entity_id,
            Self::SpecRevisionPublished { spec_revision, .. } => &spec_revision.spec_revision_id,
            Self::SequenceCreated { sequence, .. } => &sequence.entity_id,
            Self::CycleCreated { cycle, .. } => &cycle.entity_id,
            Self::TaskAdded { task, .. } => &task.entity.entity_id,
            Self::EntityUpdated { entity_id, .. }
            | Self::EntityArchiveChanged { entity_id, .. }
            | Self::GitCommitRecorded { entity_id, .. } => entity_id,
            Self::GitCommitSuperseded { previous, .. } => &previous.entity_id,
            Self::SequenceSpecRevisionAdopted { sequence_id, .. } => sequence_id,
            Self::CycleRebased { cycle_id, .. } => cycle_id,
            Self::TaskCheckedIn { task_id, .. }
            | Self::TaskCheckedOut { task_id, .. }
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
    SequenceCreated,
    CycleCreated,
    TaskAdded,
    EntityUpdated,
    EntityArchived,
    EntityRestored,
    SequenceSpecRevisionAdopted,
    CycleRebased,
    TaskCheckedIn,
    TaskCheckedOut,
    TaskBlocked,
    TaskCompleted,
    GitCommitRecorded,
    GitCommitSuperseded,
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
            Self::SequenceCreated => "sequence_created",
            Self::CycleCreated => "cycle_created",
            Self::TaskAdded => "task_added",
            Self::EntityUpdated => "entity_updated",
            Self::EntityArchived => "entity_archived",
            Self::EntityRestored => "entity_restored",
            Self::SequenceSpecRevisionAdopted => "sequence_spec_revision_adopted",
            Self::CycleRebased => "cycle_rebased",
            Self::TaskCheckedIn => "task_checked_in",
            Self::TaskCheckedOut => "task_checked_out",
            Self::TaskBlocked => "task_blocked",
            Self::TaskCompleted => "task_completed",
            Self::GitCommitRecorded => "git_commit_recorded",
            Self::GitCommitSuperseded => "git_commit_superseded",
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EventRecord {
    pub sequence: i64,
    pub event_id: String,
    pub command_id: String,
    pub observed_at_ms: i64,
    pub workspace_id: String,
    pub actor_workspace_id: String,
    pub subject_id: String,
    pub kind: EventKind,
    pub payload: EventPayload,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RecordResult {
    pub event: EventRecord,
    pub workspace_sequence: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TimelineResult {
    pub events: Vec<EventRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SpecRevisionSnapshot {
    pub spec_revision_id: String,
    pub owner_kind: RevisionOwnerKind,
    pub owner_id: String,
    pub revision: String,
    pub artifact_uri: String,
    pub artifact_digest: String,
    pub published_sequence: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct GitCommitSnapshot {
    pub repository: String,
    pub commit_sha: String,
    pub attributed_entity_kind: EntityKind,
    pub attributed_entity_id: String,
    pub recorded_by_workspace_id: String,
    pub recorded_sequence: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TaskSnapshot {
    pub entity_id: String,
    pub code: String,
    pub ordinal: u32,
    pub title: String,
    pub path: String,
    pub status: TaskStatus,
    pub checked_in_by_workspace_id: Option<String>,
    pub blocked_reason: Option<String>,
    pub depends_on_task_ids: Vec<String>,
    pub dependencies_satisfied: bool,
    pub git_commits: Vec<GitCommitSnapshot>,
    pub archived: bool,
    pub last_sequence: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CyclePhase {
    Planned,
    InProgress,
    Blocked,
    Complete,
    Archived,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CycleSnapshot {
    pub entity_id: String,
    pub code: String,
    pub ordinal: u32,
    pub title: String,
    pub path: String,
    pub phase: CyclePhase,
    pub spec_revision: SpecRevisionSnapshot,
    pub git_commits: Vec<GitCommitSnapshot>,
    pub tasks: Vec<TaskSnapshot>,
    pub archived: bool,
    pub last_sequence: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SequenceSnapshot {
    pub entity_id: String,
    pub code: String,
    pub ordinal: u32,
    pub title: String,
    pub path: String,
    pub adopted_spec_revision: SpecRevisionSnapshot,
    pub git_commits: Vec<GitCommitSnapshot>,
    pub cycles: Vec<CycleSnapshot>,
    pub archived: bool,
    pub last_sequence: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct InitiativeSnapshot {
    pub entity_id: String,
    pub code: String,
    pub ordinal: u32,
    pub title: String,
    pub path: String,
    pub spec_revisions: Vec<SpecRevisionSnapshot>,
    pub git_commits: Vec<GitCommitSnapshot>,
    pub sequences: Vec<SequenceSnapshot>,
    pub archived: bool,
    pub last_sequence: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProjectSnapshot {
    pub entity_id: String,
    pub code: String,
    pub ordinal: u32,
    pub title: String,
    pub repository: String,
    pub path: String,
    pub spec_revisions: Vec<SpecRevisionSnapshot>,
    pub git_commits: Vec<GitCommitSnapshot>,
    pub initiatives: Vec<InitiativeSnapshot>,
    pub archived: bool,
    pub last_sequence: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkItemSnapshot {
    pub task_id: String,
    pub path: String,
    pub title: String,
    pub status: TaskStatus,
    pub project_id: String,
    pub initiative_id: String,
    pub sequence_id: String,
    pub cycle_id: String,
    pub spec_revision_id: String,
    pub spec_revision: String,
    pub artifact_uri: String,
    pub git_commits: Vec<GitCommitSnapshot>,
    pub checked_in_by_workspace_id: Option<String>,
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
    pub project_id: String,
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
    pub project_id: String,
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
    pub issuer_project_id: String,
    pub recipient_project_id: String,
    pub status: HandoffStatus,
    pub blocked_reason: Option<String>,
    pub candidates: Vec<CandidateSnapshot>,
    pub last_sequence: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CoordinationRunSnapshot {
    pub run_id: String,
    pub workspace_id: String,
    pub owner_project_id: String,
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
    pub entity_id: String,
    pub code: String,
    pub title: String,
    pub path: String,
    pub commits: Vec<GitCommitSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DashboardInfo {
    pub dashboard_url: String,
    pub binding: String,
    pub local_only: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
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
        code: String,
        ordinal: u32,
        title: String,
        repository: String,
    },
    CreateInitiative {
        header: CommandHeader,
        project_id: String,
        code: String,
        ordinal: u32,
        title: String,
    },
    PublishSpecRevision {
        header: CommandHeader,
        owner_kind: RevisionOwnerKind,
        owner_id: String,
        revision: String,
        artifact_uri: String,
        artifact_digest: String,
    },
    CreateSequence {
        header: CommandHeader,
        initiative_id: String,
        spec_revision_id: String,
        code: String,
        ordinal: u32,
        title: String,
    },
    CreateCycle {
        header: CommandHeader,
        sequence_id: String,
        code: String,
        ordinal: u32,
        title: String,
        tasks: Vec<NormalizedTaskInput>,
    },
    AddTask {
        header: CommandHeader,
        cycle_id: String,
        task: NormalizedTaskInput,
    },
    UpdateEntity {
        header: CommandHeader,
        entity_kind: EntityKind,
        entity_id: String,
        code: Option<String>,
        ordinal: Option<u32>,
        title: Option<String>,
    },
    SetEntityArchived {
        header: CommandHeader,
        entity_kind: EntityKind,
        entity_id: String,
        archived: bool,
        reason: String,
    },
    AdoptSpecRevision {
        header: CommandHeader,
        sequence_id: String,
        spec_revision_id: String,
    },
    RebaseCycle {
        header: CommandHeader,
        cycle_id: String,
        spec_revision_id: String,
        reason: String,
    },
    CheckInNextTask {
        header: CommandHeader,
        project_id: Option<String>,
        initiative_id: Option<String>,
        sequence_id: Option<String>,
        cycle_id: Option<String>,
    },
    CheckOutTask {
        header: CommandHeader,
        task_id: String,
        note: Option<String>,
    },
    SetTaskState {
        header: CommandHeader,
        task_id: String,
        transition: TaskTransition,
        note: Option<String>,
    },
    RecordGitCommit {
        header: CommandHeader,
        entity_kind: EntityKind,
        entity_id: String,
        commit: GitCommitDefinition,
    },
    SupersedeGitCommit {
        header: CommandHeader,
        commit: GitCommitDefinition,
        replacement: Option<GitCommitAttributionDefinition>,
        reason: String,
    },
    CreateCoordinationRun {
        header: CommandHeader,
        owner_project_id: String,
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
        issuer_project_id: String,
        recipient_project_id: String,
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
            | Self::CreateSequence { header, .. }
            | Self::CreateCycle { header, .. }
            | Self::AddTask { header, .. }
            | Self::UpdateEntity { header, .. }
            | Self::SetEntityArchived { header, .. }
            | Self::AdoptSpecRevision { header, .. }
            | Self::RebaseCycle { header, .. }
            | Self::CheckInNextTask { header, .. }
            | Self::CheckOutTask { header, .. }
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
    pub(crate) code: String,
    pub(crate) ordinal: u32,
    pub(crate) title: String,
    pub(crate) depends_on: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct NormalizedCoordinationParticipant {
    pub(crate) project_id: String,
    pub(crate) ordinal: u32,
    pub(crate) role: String,
}

#[derive(Debug, Clone)]
pub(crate) struct NormalizedWorkQueueRequest {
    workspace_id: WorkspaceId,
    project_id: Option<String>,
    initiative_id: Option<String>,
    sequence_id: Option<String>,
    include_archived: bool,
}

impl NormalizedWorkQueueRequest {
    pub(crate) fn workspace_id(&self) -> &str {
        &self.workspace_id.0
    }

    pub(crate) fn project_id(&self) -> Option<&str> {
        self.project_id.as_deref()
    }

    pub(crate) fn initiative_id(&self) -> Option<&str> {
        self.initiative_id.as_deref()
    }

    pub(crate) fn sequence_id(&self) -> Option<&str> {
        self.sequence_id.as_deref()
    }

    pub(crate) const fn include_archived(&self) -> bool {
        self.include_archived
    }
}

#[derive(Debug, Clone)]
pub(crate) struct NormalizedCoordinationRunsRequest {
    workspace_id: Option<WorkspaceId>,
    owner_project_id: Option<String>,
    include_terminal: bool,
}

impl NormalizedCoordinationRunsRequest {
    pub(crate) fn workspace_id(&self) -> Option<&str> {
        self.workspace_id.as_ref().map(|value| value.0.as_str())
    }

    pub(crate) fn owner_project_id(&self) -> Option<&str> {
        self.owner_project_id.as_deref()
    }

    pub(crate) const fn include_terminal(&self) -> bool {
        self.include_terminal
    }
}

#[derive(Debug, Clone)]
pub(crate) struct NormalizedTimelineRequest {
    workspace_id: WorkspaceId,
    subject_id: Option<String>,
    limit: u32,
}

#[derive(Debug, Clone)]
pub(crate) struct NormalizedReviewCommitsRequest {
    workspace_id: WorkspaceId,
    entity_kind: EntityKind,
    entity_id: String,
}

impl NormalizedReviewCommitsRequest {
    pub(crate) fn workspace_id(&self) -> &str {
        &self.workspace_id.0
    }

    pub(crate) const fn entity_kind(&self) -> EntityKind {
        self.entity_kind
    }

    pub(crate) fn entity_id(&self) -> &str {
        &self.entity_id
    }
}

impl NormalizedTimelineRequest {
    pub(crate) fn workspace_id(&self) -> &str {
        &self.workspace_id.0
    }

    pub(crate) fn subject_id(&self) -> Option<&str> {
        self.subject_id.as_deref()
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

impl CreateProjectRequest {
    pub(crate) fn normalize(self) -> Result<Command, ModelError> {
        validate_code("code", &self.code)?;
        validate_ordinal("ordinal", self.ordinal)?;
        validate_text("title", &self.title, MAX_TEXT_BYTES)?;
        validate_text("repository", &self.repository, MAX_WORKSPACE_BYTES)?;
        Ok(Command::CreateProject {
            header: normalize_header(
                self.command_id,
                self.workspace_id,
                self.actor_workspace_id,
                self.expected_workspace_sequence,
            )?,
            code: self.code,
            ordinal: self.ordinal,
            title: self.title,
            repository: self.repository,
        })
    }
}

impl CreateInitiativeRequest {
    pub(crate) fn normalize(self) -> Result<Command, ModelError> {
        validate_code("code", &self.code)?;
        validate_ordinal("ordinal", self.ordinal)?;
        validate_text("title", &self.title, MAX_TEXT_BYTES)?;
        Ok(Command::CreateInitiative {
            header: normalize_header(
                self.command_id,
                self.workspace_id,
                self.actor_workspace_id,
                self.expected_workspace_sequence,
            )?,
            project_id: parse_entity_id("project_id", &self.project_id)?,
            code: self.code,
            ordinal: self.ordinal,
            title: self.title,
        })
    }
}

impl PublishSpecRevisionRequest {
    pub(crate) fn normalize(self) -> Result<Command, ModelError> {
        validate_identifier("revision", &self.revision)?;
        validate_text("artifact_uri", &self.artifact_uri, MAX_WORKSPACE_BYTES)?;
        validate_sha256_digest("artifact_digest", &self.artifact_digest)?;
        Ok(Command::PublishSpecRevision {
            header: normalize_header(
                self.command_id,
                self.workspace_id,
                self.actor_workspace_id,
                self.expected_workspace_sequence,
            )?,
            owner_kind: self.owner_kind,
            owner_id: parse_entity_id("owner_id", &self.owner_id)?,
            revision: self.revision,
            artifact_uri: self.artifact_uri,
            artifact_digest: self.artifact_digest,
        })
    }
}

impl CreateSequenceRequest {
    pub(crate) fn normalize(self) -> Result<Command, ModelError> {
        validate_code("code", &self.code)?;
        validate_ordinal("ordinal", self.ordinal)?;
        validate_text("title", &self.title, MAX_TEXT_BYTES)?;
        Ok(Command::CreateSequence {
            header: normalize_header(
                self.command_id,
                self.workspace_id,
                self.actor_workspace_id,
                self.expected_workspace_sequence,
            )?,
            initiative_id: parse_entity_id("initiative_id", &self.initiative_id)?,
            spec_revision_id: parse_entity_id("spec_revision_id", &self.spec_revision_id)?,
            code: self.code,
            ordinal: self.ordinal,
            title: self.title,
        })
    }
}

impl CreateCycleRequest {
    pub(crate) fn normalize(self) -> Result<Command, ModelError> {
        validate_code("code", &self.code)?;
        validate_ordinal("ordinal", self.ordinal)?;
        validate_text("title", &self.title, MAX_TEXT_BYTES)?;
        let tasks = normalize_tasks(self.tasks)?;
        Ok(Command::CreateCycle {
            header: normalize_header(
                self.command_id,
                self.workspace_id,
                self.actor_workspace_id,
                self.expected_workspace_sequence,
            )?,
            sequence_id: parse_entity_id("sequence_id", &self.sequence_id)?,
            code: self.code,
            ordinal: self.ordinal,
            title: self.title,
            tasks,
        })
    }
}

impl AddTaskRequest {
    pub(crate) fn normalize(self) -> Result<Command, ModelError> {
        let task = normalize_task(TaskDefinitionInput {
            code: self.code,
            ordinal: self.ordinal,
            title: self.title,
            depends_on: self.depends_on,
        })?;
        Ok(Command::AddTask {
            header: normalize_header(
                self.command_id,
                self.workspace_id,
                self.actor_workspace_id,
                self.expected_workspace_sequence,
            )?,
            cycle_id: parse_entity_id("cycle_id", &self.cycle_id)?,
            task,
        })
    }
}

impl UpdateEntityRequest {
    pub(crate) fn normalize(self) -> Result<Command, ModelError> {
        if self.code.is_none() && self.ordinal.is_none() && self.title.is_none() {
            return Err(ModelError::MissingMutation);
        }
        if let Some(code) = &self.code {
            validate_code("code", code)?;
        }
        if let Some(ordinal) = self.ordinal {
            validate_ordinal("ordinal", ordinal)?;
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
            entity_kind: self.entity_kind,
            entity_id: parse_entity_id("entity_id", &self.entity_id)?,
            code: self.code,
            ordinal: self.ordinal,
            title: self.title,
        })
    }
}

impl SetEntityArchivedRequest {
    pub(crate) fn normalize(self) -> Result<Command, ModelError> {
        validate_text("reason", &self.reason, MAX_TEXT_BYTES)?;
        Ok(Command::SetEntityArchived {
            header: normalize_header(
                self.command_id,
                self.workspace_id,
                self.actor_workspace_id,
                self.expected_workspace_sequence,
            )?,
            entity_kind: self.entity_kind,
            entity_id: parse_entity_id("entity_id", &self.entity_id)?,
            archived: self.archived,
            reason: self.reason,
        })
    }
}

impl AdoptSpecRevisionRequest {
    pub(crate) fn normalize(self) -> Result<Command, ModelError> {
        Ok(Command::AdoptSpecRevision {
            header: normalize_header(
                self.command_id,
                self.workspace_id,
                self.actor_workspace_id,
                self.expected_workspace_sequence,
            )?,
            sequence_id: parse_entity_id("sequence_id", &self.sequence_id)?,
            spec_revision_id: parse_entity_id("spec_revision_id", &self.spec_revision_id)?,
        })
    }
}

impl RebaseCycleRequest {
    pub(crate) fn normalize(self) -> Result<Command, ModelError> {
        validate_text("reason", &self.reason, MAX_TEXT_BYTES)?;
        Ok(Command::RebaseCycle {
            header: normalize_header(
                self.command_id,
                self.workspace_id,
                self.actor_workspace_id,
                self.expected_workspace_sequence,
            )?,
            cycle_id: parse_entity_id("cycle_id", &self.cycle_id)?,
            spec_revision_id: parse_entity_id("spec_revision_id", &self.spec_revision_id)?,
            reason: self.reason,
        })
    }
}

impl CheckInNextTaskRequest {
    pub(crate) fn normalize(self) -> Result<Command, ModelError> {
        Ok(Command::CheckInNextTask {
            header: normalize_header(
                self.command_id,
                self.workspace_id,
                self.actor_workspace_id,
                self.expected_workspace_sequence,
            )?,
            project_id: self
                .project_id
                .map(|value| parse_entity_id("project_id", &value))
                .transpose()?,
            initiative_id: self
                .initiative_id
                .map(|value| parse_entity_id("initiative_id", &value))
                .transpose()?,
            sequence_id: self
                .sequence_id
                .map(|value| parse_entity_id("sequence_id", &value))
                .transpose()?,
            cycle_id: self
                .cycle_id
                .map(|value| parse_entity_id("cycle_id", &value))
                .transpose()?,
        })
    }
}

impl CheckOutTaskRequest {
    pub(crate) fn normalize(self) -> Result<Command, ModelError> {
        if let Some(note) = &self.note {
            validate_text("note", note, MAX_TEXT_BYTES)?;
        }
        Ok(Command::CheckOutTask {
            header: normalize_header(
                self.command_id,
                self.workspace_id,
                self.actor_workspace_id,
                self.expected_workspace_sequence,
            )?,
            task_id: parse_entity_id("task_id", &self.task_id)?,
            note: self.note,
        })
    }
}

impl SetTaskStateRequest {
    pub(crate) fn normalize(self) -> Result<Command, ModelError> {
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
            task_id: parse_entity_id("task_id", &self.task_id)?,
            transition: self.transition,
            note: self.note,
        })
    }
}

impl RecordGitCommitRequest {
    pub(crate) fn normalize(self) -> Result<Command, ModelError> {
        validate_text("repository", &self.repository, MAX_WORKSPACE_BYTES)?;
        let commit_sha = normalize_git_sha("commit_sha", &self.commit_sha)?;
        Ok(Command::RecordGitCommit {
            header: normalize_header(
                self.command_id,
                self.workspace_id,
                self.actor_workspace_id,
                self.expected_workspace_sequence,
            )?,
            entity_kind: self.entity_kind,
            entity_id: parse_entity_id("entity_id", &self.entity_id)?,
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
                Ok(GitCommitAttributionDefinition {
                    entity_kind: replacement.entity_kind,
                    entity_id: parse_entity_id("replacement.entity_id", &replacement.entity_id)?,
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
        Ok(NormalizedWorkQueueRequest {
            workspace_id: WorkspaceId::parse(self.workspace_id)?,
            project_id: self
                .project_id
                .map(|value| parse_entity_id("project_id", &value))
                .transpose()?,
            initiative_id: self
                .initiative_id
                .map(|value| parse_entity_id("initiative_id", &value))
                .transpose()?,
            sequence_id: self
                .sequence_id
                .map(|value| parse_entity_id("sequence_id", &value))
                .transpose()?,
            include_archived: self.include_archived.unwrap_or(false),
        })
    }
}

impl TimelineRequest {
    pub(crate) fn normalize(self) -> Result<NormalizedTimelineRequest, ModelError> {
        Ok(NormalizedTimelineRequest {
            workspace_id: WorkspaceId::parse(self.workspace_id)?,
            subject_id: self
                .subject_id
                .map(|value| parse_entity_id("subject_id", &value))
                .transpose()?,
            limit: self.limit.unwrap_or(250).clamp(1, 2_000),
        })
    }
}

impl ReviewCommitsRequest {
    pub(crate) fn normalize(self) -> Result<NormalizedReviewCommitsRequest, ModelError> {
        Ok(NormalizedReviewCommitsRequest {
            workspace_id: WorkspaceId::parse(self.workspace_id)?,
            entity_kind: self.entity_kind,
            entity_id: parse_entity_id("entity_id", &self.entity_id)?,
        })
    }
}

impl CreateCoordinationRunRequest {
    pub(crate) fn normalize(self) -> Result<Command, ModelError> {
        validate_code("code", &self.code)?;
        validate_ordinal("ordinal", self.ordinal)?;
        validate_text("title", &self.title, MAX_TEXT_BYTES)?;
        validate_identifier("kind", &self.kind)?;
        let owner_project_id = parse_entity_id("owner_project_id", &self.owner_project_id)?;
        let participants = normalize_participants(self.participants)?;
        if !participants
            .iter()
            .any(|participant| participant.project_id == owner_project_id)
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
            owner_project_id,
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
        let issuer_project_id = parse_entity_id("issuer_project_id", &self.issuer_project_id)?;
        let recipient_project_id =
            parse_entity_id("recipient_project_id", &self.recipient_project_id)?;
        if issuer_project_id == recipient_project_id {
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
            issuer_project_id,
            recipient_project_id,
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
        Ok(NormalizedCoordinationRunsRequest {
            workspace_id: self.workspace_id.map(WorkspaceId::parse).transpose()?,
            owner_project_id: self
                .owner_project_id
                .map(|value| parse_entity_id("owner_project_id", &value))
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
    let mut project_ids = HashSet::with_capacity(participants.len());
    let mut ordinals = HashSet::with_capacity(participants.len());
    let mut normalized = Vec::with_capacity(participants.len());
    for participant in participants {
        let project_id = parse_entity_id("participant.project_id", &participant.project_id)?;
        validate_ordinal("participant.ordinal", participant.ordinal)?;
        validate_identifier("participant.role", &participant.role)?;
        if !project_ids.insert(project_id.clone()) {
            return Err(ModelError::DuplicateValue {
                field: "participant.project_id",
                value: project_id,
            });
        }
        if !ordinals.insert(participant.ordinal) {
            return Err(ModelError::DuplicateValue {
                field: "participant.ordinal",
                value: participant.ordinal.to_string(),
            });
        }
        normalized.push(NormalizedCoordinationParticipant {
            project_id,
            ordinal: participant.ordinal,
            role: participant.role,
        });
    }
    normalized.sort_by_key(|participant| participant.ordinal);
    Ok(normalized)
}

fn normalize_tasks(
    tasks: Vec<TaskDefinitionInput>,
) -> Result<Vec<NormalizedTaskInput>, ModelError> {
    if tasks.len() > MAX_TASKS {
        return Err(ModelError::TooManyValues {
            field: "tasks",
            maximum: MAX_TASKS,
        });
    }
    let mut codes = HashSet::with_capacity(tasks.len());
    let mut ordinals = HashSet::with_capacity(tasks.len());
    let normalized = tasks
        .into_iter()
        .map(normalize_task)
        .collect::<Result<Vec<_>, _>>()?;
    for task in &normalized {
        if !codes.insert(task.code.clone()) {
            return Err(ModelError::DuplicateValue {
                field: "task.code",
                value: task.code.clone(),
            });
        }
        if !ordinals.insert(task.ordinal) {
            return Err(ModelError::DuplicateValue {
                field: "task.ordinal",
                value: task.ordinal.to_string(),
            });
        }
        if task
            .depends_on
            .iter()
            .any(|dependency| dependency == &task.code)
        {
            return Err(ModelError::SelfDependency(task.code.clone()));
        }
    }
    Ok(normalized)
}

fn normalize_task(task: TaskDefinitionInput) -> Result<NormalizedTaskInput, ModelError> {
    validate_code("task.code", &task.code)?;
    validate_ordinal("task.ordinal", task.ordinal)?;
    validate_text("task.title", &task.title, MAX_TEXT_BYTES)?;
    if task.depends_on.len() > MAX_DEPENDENCIES {
        return Err(ModelError::TooManyValues {
            field: "task.depends_on",
            maximum: MAX_DEPENDENCIES,
        });
    }
    let mut dependencies = HashSet::with_capacity(task.depends_on.len());
    for dependency in &task.depends_on {
        validate_identifier("task.depends_on", dependency)?;
        if !dependencies.insert(dependency.clone()) {
            return Err(ModelError::DuplicateValue {
                field: "task.depends_on",
                value: dependency.clone(),
            });
        }
    }
    Ok(NormalizedTaskInput {
        code: task.code,
        ordinal: task.ordinal,
        title: task.title,
        depends_on: task.depends_on,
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
    MissingField(&'static str),
    MissingMutation,
    MissingOwnerParticipant,
    SameHandoffProject,
    InvalidField {
        field: &'static str,
        reason: &'static str,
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
            Self::MissingField(field) => write!(formatter, "invalid input: {field} is required"),
            Self::MissingMutation => formatter.write_str(
                "invalid input: update_entity requires at least one of code, ordinal, or title",
            ),
            Self::MissingOwnerParticipant => formatter.write_str(
                "invalid input: coordination run participants must include owner_project_id",
            ),
            Self::SameHandoffProject => formatter
                .write_str("invalid input: handoff issuer and recipient projects must differ"),
            Self::InvalidField { field, reason } => {
                write!(formatter, "invalid input: {field} {reason}")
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
    fn cycle_rejects_duplicate_task_ordinals() {
        let (command_id, workspace_id, actor_workspace_id, expected_workspace_sequence) = header();
        let request = CreateCycleRequest {
            command_id,
            workspace_id,
            actor_workspace_id,
            expected_workspace_sequence,
            sequence_id: Uuid::now_v7().to_string(),
            code: "C01".into(),
            ordinal: 1,
            title: "First cycle".into(),
            tasks: vec![
                TaskDefinitionInput {
                    code: "T01".into(),
                    ordinal: 1,
                    title: "One".into(),
                    depends_on: Vec::new(),
                },
                TaskDefinitionInput {
                    code: "T02".into(),
                    ordinal: 1,
                    title: "Two".into(),
                    depends_on: Vec::new(),
                },
            ],
        };

        assert!(matches!(
            request.normalize(),
            Err(ModelError::DuplicateValue {
                field: "task.ordinal",
                ..
            })
        ));
    }

    #[test]
    fn non_v7_entity_reference_is_rejected() {
        let (command_id, workspace_id, actor_workspace_id, expected_workspace_sequence) = header();
        let request = PublishSpecRevisionRequest {
            command_id,
            workspace_id,
            actor_workspace_id,
            expected_workspace_sequence,
            owner_kind: RevisionOwnerKind::Initiative,
            owner_id: Uuid::nil().to_string(),
            revision: "R01".into(),
            artifact_uri: "plans/specs/I01.md".into(),
            artifact_digest: valid_digest(),
        };

        assert!(matches!(
            request.normalize(),
            Err(ModelError::InvalidField {
                field: "owner_id",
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
            task_id: Uuid::now_v7().to_string(),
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
            code: "P01".into(),
            ordinal: 1,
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
            code: "P01".into(),
            ordinal: 1,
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
            entity_kind: EntityKind::Task,
            entity_id: Uuid::now_v7().to_string(),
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
            owner_kind: RevisionOwnerKind::Initiative,
            owner_id: Uuid::now_v7().to_string(),
            revision: "R01".into(),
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
                owner_kind: RevisionOwnerKind::Initiative,
                owner_id: Uuid::now_v7().to_string(),
                revision: "R01".into(),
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
