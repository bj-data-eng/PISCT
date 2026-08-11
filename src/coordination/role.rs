use rmcp::schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{domain::WorkspaceProvenanceKey, path::EntityKind};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReadFormat {
    #[default]
    Summary,
    Json,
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
    /// Optional canonical project or descendant P/I/S/C/T focus.
    pub path: Option<String>,
    pub format: Option<ReadFormat>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CoordinatorStartRequest {
    /// Canonical project path, for example `P01`.
    pub path: String,
    /// Optional active repository provenance selected by the owning workspace.
    pub execution_workspace: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PathRequest {
    /// Canonical PISCT path.
    pub path: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PromptRequest {
    /// Canonical P/I/S/C/T assignment path. Never append a Vxx document revision.
    pub path: String,
    pub format: Option<ReadFormat>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CoordinatorPromptRequest {
    /// Canonical P/I/S/C/T coordinator assignment path. Never append a Vxx document revision.
    pub path: String,
    pub format: Option<ReadFormat>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CoordinatorCreateReference {
    pub path: String,
    #[serde(deserialize_with = "deserialize_public_cursor")]
    #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
    pub generation: u64,
    pub context_digest: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CoordinatorCreateRequest {
    /// Omit only to allocate a project in the caller workspace.
    pub parent: Option<String>,
    /// Normalized nonempty title for the allocated entity.
    pub title: String,
    /// Exact current target-workspace allocation cursor.
    #[serde(deserialize_with = "deserialize_public_cursor")]
    #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
    pub expected_workspace_cursor: u64,
    /// Exact frozen coordinator reference; required for children and forbidden for projects.
    pub authorization: Option<CoordinatorCreateReference>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CoordinatorCreateKind {
    Project,
    Initiative,
    Sequence,
    Cycle,
    Task,
}

impl CoordinatorCreateKind {
    pub(super) const fn from_entity_kind(kind: EntityKind) -> Self {
        match kind {
            EntityKind::Project => Self::Project,
            EntityKind::Initiative => Self::Initiative,
            EntityKind::Sequence => Self::Sequence,
            EntityKind::Cycle => Self::Cycle,
            EntityKind::Task => Self::Task,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CoordinatorCreateResult {
    pub kind: CoordinatorCreateKind,
    pub path: String,
    #[serde(deserialize_with = "deserialize_public_cursor")]
    #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
    pub workspace_cursor: u64,
    pub actor_workspace: WorkspaceProvenanceKey,
    pub target_workspace: WorkspaceProvenanceKey,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CoordinatorReopenRequest {
    /// Canonical project, initiative, sequence, or cycle path.
    pub path: String,
    /// Exact current reopen generation for this parent.
    #[serde(deserialize_with = "deserialize_public_cursor")]
    #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
    pub expected_generation: u64,
    /// Normalized nonempty reason, bounded to 2,048 UTF-8 bytes at runtime.
    #[schemars(length(min = 1, max = 2_048))]
    pub reason: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ParentReopenOperationView {
    ParentReopened,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CoordinatorReopenResult {
    pub path: String,
    pub project_path: String,
    #[serde(deserialize_with = "deserialize_public_positive")]
    #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
    pub generation: u64,
    #[serde(deserialize_with = "deserialize_public_cursor")]
    #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
    pub workspace_cursor: u64,
    pub operation: ParentReopenOperationView,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CoordinatorIssueRequest {
    pub command: CoordinatorIssueCommandInput,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum CoordinatorIssueCommandInput {
    Create {
        path: String,
        #[serde(deserialize_with = "deserialize_public_cursor")]
        #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
        expected_issue_cursor: u64,
        #[schemars(length(min = 1, max = 512))]
        title: String,
        #[schemars(length(min = 1, max = 16_384))]
        detail: String,
        priority: IssuePriorityInput,
    },
    Edit {
        path: String,
        #[schemars(regex(
            pattern = r"^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$"
        ))]
        issue_id: String,
        #[serde(deserialize_with = "deserialize_public_cursor")]
        #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
        expected_issue_cursor: u64,
        #[serde(deserialize_with = "deserialize_public_positive")]
        #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
        expected_revision: u64,
        #[schemars(length(min = 1, max = 512))]
        title: String,
        #[schemars(length(min = 1, max = 16_384))]
        detail: String,
        priority: IssuePriorityInput,
    },
    Comment {
        path: String,
        #[schemars(regex(
            pattern = r"^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$"
        ))]
        issue_id: String,
        #[serde(deserialize_with = "deserialize_public_cursor")]
        #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
        expected_issue_cursor: u64,
        #[serde(deserialize_with = "deserialize_public_positive")]
        #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
        expected_revision: u64,
        #[schemars(length(min = 1, max = 16_384))]
        body: String,
    },
    Transition {
        path: String,
        #[schemars(regex(
            pattern = r"^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$"
        ))]
        issue_id: String,
        #[serde(deserialize_with = "deserialize_public_cursor")]
        #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
        expected_issue_cursor: u64,
        #[serde(deserialize_with = "deserialize_public_positive")]
        #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
        expected_revision: u64,
        state: IssueStateInput,
        #[schemars(length(min = 1, max = 2_048))]
        reason: String,
    },
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum IssuePriorityInput {
    Low,
    Normal,
    High,
    Critical,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum IssueStateInput {
    Open,
    InProgress,
    Blocked,
    Resolved,
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum IssueMutationOperationView {
    Created,
    Edited,
    Commented,
    Transitioned,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct IssueMutationResult {
    #[schemars(regex(
        pattern = r"^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$"
    ))]
    pub issue_id: String,
    pub path: String,
    pub operation: IssueMutationOperationView,
    #[serde(deserialize_with = "deserialize_public_positive")]
    #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
    pub revision: u64,
    #[serde(deserialize_with = "deserialize_public_cursor")]
    #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
    pub issue_cursor: u64,
    pub state: IssueStateInput,
    pub priority: IssuePriorityInput,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct IssueReadRequest {
    pub path: String,
    pub query: IssueReadQueryInput,
    pub format: Option<ReadFormat>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum IssueReadQueryInput {
    List {
        include_descendants: bool,
        #[schemars(length(min = 1, max = 5))]
        states: Option<Vec<IssueStateInput>>,
        #[schemars(length(min = 1, max = 4))]
        priorities: Option<Vec<IssuePriorityInput>>,
        #[schemars(regex(
            pattern = r"^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$"
        ))]
        after: Option<String>,
        #[serde(deserialize_with = "deserialize_issue_limit")]
        #[schemars(range(min = 1, max = 128))]
        limit: u16,
        #[serde(default, deserialize_with = "deserialize_optional_public_cursor")]
        #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
        issue_cursor: Option<u64>,
    },
    Detail {
        #[schemars(regex(
            pattern = r"^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$"
        ))]
        issue_id: String,
        #[serde(default, deserialize_with = "deserialize_optional_public_positive")]
        #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
        history_after_revision: Option<u64>,
        #[serde(deserialize_with = "deserialize_issue_limit")]
        #[schemars(range(min = 1, max = 128))]
        limit: u16,
        #[serde(default, deserialize_with = "deserialize_optional_public_cursor")]
        #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
        issue_cursor: Option<u64>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct IssueReadResult {
    pub path: String,
    #[serde(deserialize_with = "deserialize_public_cursor")]
    #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
    pub issue_cursor: u64,
    pub result: IssueReadView,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum IssueReadView {
    List {
        #[schemars(length(max = 128))]
        items: Vec<IssueSummaryView>,
        #[serde(deserialize_with = "deserialize_public_cursor")]
        #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
        total: u64,
        #[schemars(regex(
            pattern = r"^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$"
        ))]
        next_issue_id: Option<String>,
    },
    Detail {
        issue: IssueDetailView,
        #[schemars(length(max = 128))]
        history: Vec<IssueHistoryEntryView>,
        #[serde(default, deserialize_with = "deserialize_optional_public_positive")]
        #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
        next_history_revision: Option<u64>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct IssueSummaryView {
    #[schemars(regex(
        pattern = r"^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$"
    ))]
    pub issue_id: String,
    pub path: String,
    #[schemars(length(min = 1, max = 512))]
    pub title: String,
    pub priority: IssuePriorityInput,
    pub state: IssueStateInput,
    #[serde(deserialize_with = "deserialize_public_positive")]
    #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
    pub revision: u64,
    #[serde(deserialize_with = "deserialize_public_positive")]
    #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
    pub created_role_sequence: u64,
    #[serde(deserialize_with = "deserialize_public_positive")]
    #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
    pub updated_role_sequence: u64,
    #[serde(deserialize_with = "deserialize_public_cursor")]
    #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
    pub comment_count: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct IssueDetailView {
    pub summary: IssueSummaryView,
    #[schemars(length(min = 1, max = 16_384))]
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct IssueHistoryEntryView {
    #[schemars(regex(
        pattern = r"^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$"
    ))]
    pub issue_id: String,
    #[serde(deserialize_with = "deserialize_public_positive")]
    #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
    pub revision: u64,
    pub actor_workspace: WorkspaceProvenanceKey,
    #[serde(deserialize_with = "deserialize_public_positive")]
    #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
    pub role_event_sequence: u64,
    #[serde(deserialize_with = "deserialize_public_positive")]
    #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
    pub workspace_sequence: u64,
    pub event: IssueHistoryEventView,
    pub resulting_priority: IssuePriorityInput,
    pub resulting_state: IssueStateInput,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum IssueHistoryEventView {
    Created {
        #[schemars(length(min = 1, max = 512))]
        title: String,
        #[schemars(length(min = 1, max = 16_384))]
        detail: String,
        priority: IssuePriorityInput,
    },
    Edited {
        #[schemars(length(min = 1, max = 512))]
        title: String,
        #[schemars(length(min = 1, max = 16_384))]
        detail: String,
        priority: IssuePriorityInput,
    },
    Commented {
        #[schemars(length(min = 1, max = 16_384))]
        body: String,
    },
    StateChanged {
        from: IssueStateInput,
        to: IssueStateInput,
        #[schemars(length(min = 1, max = 2_048))]
        reason: String,
    },
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CoordinatorEditRequest {
    pub path: String,
    pub expected_generation: u64,
    #[serde(default)]
    pub document_operations: Vec<DocumentEditInput>,
    #[serde(default)]
    pub dependency_operations: Vec<DependencyEditInput>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum DocumentEditInput {
    Insert {
        parent_section_id: Option<String>,
        ordinal: u32,
        heading: String,
        body: String,
        section_kind: SectionKindInput,
    },
    Replace {
        section_id: String,
        heading: String,
        body: String,
        section_kind: SectionKindInput,
    },
    Move {
        section_id: String,
        parent_section_id: Option<String>,
        ordinal: u32,
    },
    Archive {
        section_id: String,
    },
    Restore {
        section_id: String,
        parent_section_id: Option<String>,
        ordinal: u32,
    },
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum SectionKindInput {
    Purpose,
    Objective,
    Scope,
    Constraint,
    Acceptance,
    Evidence,
    Dependency,
    ReturnContract,
    Narrative,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum DependencyEditInput {
    Add { depends_on: String },
    Remove { depends_on: String },
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CoordinatorPublishRequest {
    pub command: CoordinatorPublishOperation,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum CoordinatorPublishOperation {
    DocumentRevision {
        path: String,
        expected_generation: u64,
    },
    PlanningSnapshot {
        path: String,
        revisions: Vec<String>,
    },
    PublicationPrepare {
        path: String,
        target: PublicationTargetInput,
        snapshot_digest: String,
    },
    PublicationAttestation {
        path: String,
        target: PublicationTargetInput,
        snapshot_digest: String,
        expected_head: String,
        prepared_operation_digest: String,
        one_use_proof: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LifecycleStageInput {
    Directive,
    AuthoredPlanning,
    Reauthoring,
    PlanningReview,
    Implementation,
    TaskReview,
    HolisticCycleReview,
    InitiativeSprawlReview,
    SemverClassification,
    GeneratedPlanningSnapshot,
    AuthorizedPublication,
    Complete,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "target", rename_all = "snake_case", deny_unknown_fields)]
pub enum PublicationTargetInput {
    Push { remote: String, destination: String },
    Fsck,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GenerationMode {
    Preview,
    Apply,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GenerationDriftKind {
    Added,
    Modified,
    Deleted,
    Unexpected,
}

impl GenerationDriftKind {
    pub(super) const fn code(self) -> char {
        match self {
            Self::Added => 'A',
            Self::Modified => 'M',
            Self::Deleted => 'D',
            Self::Unexpected => '?',
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GenerationDriftFact {
    pub kind: GenerationDriftKind,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GenerationApplyBasis {
    pub snapshot_digest: String,
    pub candidate_digest: String,
    pub drift_digest: String,
    pub drift: Vec<GenerationDriftFact>,
}

#[derive(Debug, Clone, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct CoordinatorGenerateRequest {
    pub path: String,
    pub mode: GenerationMode,
    pub basis: Option<GenerationApplyBasis>,
}

impl CoordinatorGenerateRequest {
    pub(super) fn path(&self) -> &str {
        &self.path
    }

    pub(super) const fn mode(&self) -> GenerationMode {
        self.mode
    }

    pub(super) const fn apply_basis(&self) -> Option<&GenerationApplyBasis> {
        self.basis.as_ref()
    }
}

impl<'de> Deserialize<'de> for CoordinatorGenerateRequest {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct WireRequest {
            path: String,
            mode: GenerationMode,
            basis: Option<GenerationApplyBasis>,
        }

        let request = WireRequest::deserialize(deserializer)?;
        match (request.mode, request.basis.is_some()) {
            (GenerationMode::Preview, false) | (GenerationMode::Apply, true) => Ok(Self {
                path: request.path,
                mode: request.mode,
                basis: request.basis,
            }),
            (GenerationMode::Preview, true) => Err(serde::de::Error::custom(
                "generation preview must omit apply basis",
            )),
            (GenerationMode::Apply, false) => Err(serde::de::Error::custom(
                "generation apply requires exact preview basis",
            )),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SubmissionOutcome {
    Blocked,
    Returned,
    Completed,
    Accepted,
}

impl SubmissionOutcome {
    pub(super) const fn terminally_advances(self) -> bool {
        matches!(self, Self::Completed | Self::Accepted)
    }
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CoordinatorSubmitRequest {
    /// Canonical P/I/S/C/T assignment path. Never append a Vxx document revision.
    pub path: String,
    pub generation: u64,
    pub context_digest: String,
    pub outcome: SubmissionOutcome,
    pub summary: Option<String>,
    pub review_report: Option<PlanningReviewReportInput>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlanningReviewReportInput {
    pub disposition: PlanningReviewDispositionInput,
    #[schemars(length(max = 64))]
    pub findings: Vec<PlanningReviewFindingInput>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlanningReviewFindingInput {
    pub revision_path: String,
    pub section_id: String,
    pub severity: FindingSeverityInput,
    pub summary: String,
    pub detail: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VerifyRequest {
    /// Canonical P/I/S/C/T assignment path. Never append a Vxx document revision.
    pub path: String,
    pub generation: u64,
    pub context_digest: String,
    pub check_ids: Option<Vec<String>>,
    pub format: Option<ReadFormat>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StatusRequest {
    /// Optional canonical P/I/S/C/T scope. Omit for non-creating workspace discovery.
    pub path: Option<String>,
    pub format: Option<ReadFormat>,
    pub review_page: Option<ReviewPageInput>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GitEvidenceRequest {
    /// Canonical P/I/S/C/T evidence scope.
    pub path: String,
    pub aggregation: GitEvidenceAggregation,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 128))]
    pub limit: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continuation: Option<GitEvidenceContinuationInput>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GitEvidenceContinuationInput {
    pub snapshot_digest: String,
    #[schemars(length(max = 128))]
    pub span_ids: Vec<String>,
    #[schemars(range(min = 0, max = 512))]
    pub next_commit_index: u32,
}

#[derive(Debug, Clone, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct DocumentReadRequest {
    /// Canonical document or immutable revision path.
    pub path: String,
    pub offset: Option<u32>,
    pub limit: Option<u32>,
    pub body_limit_bytes: Option<u32>,
    #[schemars(skip)]
    pub format: Option<ReadFormat>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocumentReadInput {
    pub selection: DocumentReadSelectionInput,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 128))]
    pub limit: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continuation: Option<DocumentReadContinuationInput>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum DocumentReadSelectionInput {
    Outline {
        source: DocumentSourceInput,
    },
    Sections {
        #[schemars(length(min = 1, max = 128))]
        items: Vec<DocumentReadItemInput>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocumentReadItemInput {
    pub source: DocumentSourceInput,
    pub locator: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocumentReadContinuationInput {
    pub read_basis_digest: String,
    #[schemars(range(max = 9_223_372_036_854_775_807_u64))]
    pub next_item_index: u64,
    #[serde(deserialize_with = "deserialize_required_option")]
    #[schemars(required)]
    pub body: Option<DocumentBodyContinuationInput>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocumentBodyContinuationInput {
    pub source: DocumentSourceInput,
    pub locator: String,
    pub body_digest: String,
    #[schemars(range(max = 9_223_372_036_854_775_807_u64))]
    pub next_utf8_byte_offset: u64,
}

impl<'de> Deserialize<'de> for DocumentReadRequest {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct WireRequest {
            path: String,
            offset: Option<u32>,
            limit: Option<u32>,
            body_limit_bytes: Option<u32>,
        }

        let request = WireRequest::deserialize(deserializer)?;
        Ok(Self {
            path: request.path,
            offset: request.offset,
            limit: request.limit,
            body_limit_bytes: request.body_limit_bytes,
            format: None,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocumentSearchInput {
    pub basis: DocumentSearchBasisInput,
    pub scope: String,
    pub query: DocumentSearchQueryInput,
    #[schemars(length(min = 1, max = 3))]
    pub fields: Vec<DocumentSearchFieldInput>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 9))]
    pub section_kinds: Option<Vec<SectionKindInput>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archived: Option<DocumentSearchArchivedInput>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 128))]
    pub limit: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continuation: Option<DocumentSearchContinuationInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum DocumentSearchBasisInput {
    Assignment {
        path: String,
        #[serde(deserialize_with = "deserialize_public_positive")]
        #[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))]
        generation: u64,
        context_digest: String,
    },
    Accepted {
        project_path: String,
        snapshot_id: String,
        snapshot_digest: String,
    },
    Candidate {
        project_path: String,
        snapshot_id: String,
        snapshot_digest: String,
    },
    Drafts {
        scope: String,
    },
    ExplicitRevisions {
        #[schemars(length(min = 1, max = 128))]
        revision_paths: Vec<String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum DocumentSearchQueryInput {
    Literal {
        #[schemars(length(min = 1, max = 256))]
        value: String,
    },
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum DocumentSearchFieldInput {
    Title,
    Heading,
    Body,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DocumentSearchArchivedInput {
    Exclude,
    Include,
    Only,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum DocumentSourceInput {
    Revision {
        revision_path: String,
    },
    Draft {
        path: String,
        #[schemars(range(max = 9_223_372_036_854_775_807_u64))]
        generation: u64,
        basis_digest: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocumentSearchContinuationInput {
    pub request_digest: String,
    pub basis_digest: String,
    pub after: DocumentSearchPositionInput,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocumentSearchPositionInput {
    #[schemars(range(max = 4))]
    pub rank: u8,
    pub source: DocumentSourceInput,
    pub locator: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AdminCorrectionRequest {
    pub correction: AdminCorrectionOperation,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum AdminCorrectionOperation {
    ReturnAssignment {
        path: String,
        generation: u64,
        context_digest: String,
        reason: String,
    },
    ReopenAccepted {
        path: String,
        generation: u64,
        context_digest: String,
        reason: String,
    },
    ResolveFinding {
        path: String,
        generation: u64,
        context_digest: String,
        finding_id: String,
        reason: String,
    },
    ReleaseReservation {
        path: String,
        generation: u64,
        reason: String,
    },
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AdminImportRequest {
    /// Exact normalized repository-relative plans/Pxx-* bootstrap project folder.
    pub project_folder: String,
    /// Exact current workspace allocation cursor; zero is the only bootstrap value.
    #[serde(deserialize_with = "deserialize_public_cursor")]
    #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
    pub expected_workspace_cursor: u64,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AdminPurgeRequest {
    /// Canonical project path used to resolve the owning workspace.
    pub path: String,
    /// Exact preview-bound confirmation. Omit for preview.
    pub confirmation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OperationResult {
    pub path: String,
    pub operation: String,
    #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
    pub workspace_cursor: u64,
    pub context_digest: Option<String>,
    pub detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review_report: Option<PlanningReviewReceiptView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub publication_preparation: Option<PublicationPreparationView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlanningReviewReceiptView {
    pub evidence_id: String,
    pub snapshot_id: String,
    pub disposition: PlanningReviewDispositionInput,
    #[schemars(length(max = 64))]
    pub finding_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct PublicationPreparationView {
    pub prepared_operation_digest: String,
    pub expected_head: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AssignmentView {
    pub path: String,
    pub generation: u64,
    pub role: RoleInput,
    pub action: ActionInput,
    pub stage: LifecycleStageInput,
    pub state: AssignmentStateInput,
    pub context_digest: String,
    pub planning_snapshot_digest: String,
    pub check_policy_blob: String,
    pub check_policy_digest: String,
    pub repository: RepositoryBasisView,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RoleInput {
    Coordinator,
    Worker,
    Reviewer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ActionInput {
    Author,
    Implement,
    Review,
    Verify,
    Generate,
    Publish,
    Complete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AssignmentStateInput {
    Pending,
    CheckedOut,
    Blocked,
    Completed,
    Accepted,
    Returned,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RepositoryBasisView {
    pub repository_root: String,
    pub worktree_root: String,
    pub branch: String,
    pub base_commit: String,
    pub base_tree: String,
    pub status_digest: String,
    pub authorized_write_paths: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GitEvidenceAggregation {
    Direct,
    Recursive,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GitCommitView {
    pub commit_id: String,
    pub tree_id: String,
    pub parents: Vec<String>,
    pub subject: String,
    pub changes: Vec<GitPathChangeView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GitPathChangeView {
    pub kind: super::git_span::GitPathChangeKind,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GitSpanView {
    pub path: String,
    pub repository_basis: RepositoryBasisView,
    pub head_commit: String,
    pub commit_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GitEvidenceSetView {
    pub aggregation: GitEvidenceAggregation,
    pub spans: Vec<GitSpanView>,
    pub commits: Vec<GitCommitView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GitEvidenceView {
    pub path: String,
    pub direct: GitEvidenceSetView,
    pub recursive: GitEvidenceSetView,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct GitEvidenceReadView {
    #[serde(skip)]
    #[schemars(skip)]
    pub(super) concise: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PromptSection {
    pub document_path: String,
    pub revision_path: String,
    pub section_id: String,
    pub number: String,
    pub kind: SectionKindInput,
    pub heading: String,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PromptCheck {
    pub id: String,
    pub disposition: CheckDispositionInput,
    pub provider: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CheckDispositionInput {
    Required,
    Advisory,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReturnContract {
    pub required_fields: Vec<String>,
    pub rejects_authored_commit_sha: bool,
    pub exact_generation: u64,
    pub exact_context_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PromptEnvelope {
    pub path: String,
    pub role: RoleInput,
    pub action: ActionInput,
    pub stage: LifecycleStageInput,
    pub context_digest: String,
    pub objective: String,
    pub constraints: Vec<String>,
    pub acceptance: Vec<String>,
    pub relevant_sections: Vec<PromptSection>,
    pub dependencies: Vec<String>,
    pub repository_basis: RepositoryBasisView,
    pub git_evidence: Option<GitEvidenceSetView>,
    pub checks: Vec<PromptCheck>,
    pub required_skills: Vec<String>,
    pub profile: String,
    pub return_contract: ReturnContract,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CoordinatorCreationContext {
    pub authorization: CoordinatorCreateReference,
    pub target_workspace: WorkspaceProvenanceKey,
    #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
    pub expected_workspace_cursor: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CoordinatorPromptResult {
    pub prompt: PromptEnvelope,
    #[schemars(required)]
    pub creation_context: Option<CoordinatorCreationContext>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct VerificationBundle {
    pub workspace_id: String,
    pub path: String,
    pub generation: u64,
    pub context_digest: String,
    pub policy_blob: String,
    pub policy_digest: String,
    pub repository_basis: RepositoryBasisView,
    pub role: RoleInput,
    pub stage: LifecycleStageInput,
    pub results: Vec<CheckResult>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub omitted_checks: Vec<OmittedCheck>,
    pub selected_passed: bool,
    pub required_check_count: u32,
    pub required_gate: RequiredGateOutcome,
    pub bundle_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct OmittedCheck {
    pub id: String,
    pub disposition: CheckDispositionInput,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RequiredGateOutcome {
    NotApplicable,
    Incomplete,
    Passed,
    Failed,
}

impl RequiredGateOutcome {
    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::NotApplicable => "not_applicable",
            Self::Incomplete => "incomplete",
            Self::Passed => "passed",
            Self::Failed => "failed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CheckResult {
    pub id: String,
    pub disposition: CheckDispositionInput,
    pub class: CheckResultClass,
    #[serde(
        default,
        skip_serializing_if = "VerificationCleanupState::is_not_applicable"
    )]
    pub cleanup: VerificationCleanupState,
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub output_truncated: bool,
    pub stdout: String,
    pub stderr: String,
    pub stdout_digest: String,
    pub stderr_digest: String,
    pub command: ProcessInvocation,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VerificationCleanupState {
    #[default]
    NotApplicable,
    Complete,
    Incomplete,
}

impl VerificationCleanupState {
    const fn is_not_applicable(&self) -> bool {
        matches!(self, Self::NotApplicable)
    }

    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::NotApplicable => "not_applicable",
            Self::Complete => "complete",
            Self::Incomplete => "incomplete",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CheckResultClass {
    Passed,
    Failed,
    TimedOut,
    SpawnFailed,
    InvalidWorkingDirectory,
    RejectedExecutable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProcessInvocation {
    pub provider: String,
    pub executable: String,
    pub arguments: Vec<String>,
    pub working_directory: String,
    pub accepted_blob_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct DocumentView {
    pub path: String,
    pub revision_path: Option<String>,
    pub title: String,
    pub generation: Option<u64>,
    pub total_sections: u32,
    pub sections: Vec<DocumentSectionView>,
    pub planning: Option<PlanningReadbackView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct DocumentSectionView {
    pub section_id: String,
    pub parent_section_id: Option<String>,
    pub number: Option<String>,
    pub heading: String,
    pub body: String,
    pub kind: SectionKindInput,
    pub archived: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct DocumentSearchView {
    #[serde(skip)]
    #[schemars(skip)]
    pub(super) concise: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct DocumentReadView {
    #[serde(skip)]
    #[schemars(skip)]
    pub(super) concise: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SnapshotBasisView {
    pub snapshot_id: String,
    pub snapshot_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlanningStatusView {
    pub accepted: Option<SnapshotBasisView>,
    pub candidate: Option<SnapshotBasisView>,
    pub interrupted_stage: Option<LifecycleStageInput>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DependencyEdgeView {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub precedent: Option<String>,
    pub dependent: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlanningReadbackView {
    pub selected_snapshot: Option<SnapshotBasisView>,
    pub planning: PlanningStatusView,
    pub dependencies: Vec<DependencyEdgeView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkspaceStatusView {
    pub registered: bool,
    pub workspace_key: WorkspaceProvenanceKey,
    #[schemars(required, range(min = 0, max = 9_223_372_036_854_775_807_u64))]
    pub cursor: Option<u64>,
    pub project_paths: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReservationStatusView {
    pub active: bool,
    pub worktree_root: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PersistedGateView {
    pub bundle_digest: String,
    pub required_gate: RequiredGateOutcome,
    pub git_observation_digest: String,
    pub recorded_sequence: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ActionStatusView {
    pub path: String,
    pub generation: u64,
    pub role: RoleInput,
    pub action: ActionInput,
    pub stage: LifecycleStageInput,
    pub state: AssignmentStateInput,
    pub selected_snapshot: Option<SnapshotBasisView>,
    pub dependencies: Vec<String>,
    pub assignment: Option<AssignmentView>,
    pub reservation: Option<ReservationStatusView>,
    pub persisted_gate: Option<PersistedGateView>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FindingKindInput {
    Planning,
    Implementation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FindingSeverityInput {
    Low,
    Medium,
    High,
    Critical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FindingDispositionInput {
    Open,
    Resolved,
    Rejected,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReviewPageInput {
    #[serde(deserialize_with = "deserialize_required_option")]
    #[schemars(required)]
    pub finding_after: Option<String>,
    #[serde(deserialize_with = "deserialize_required_option")]
    #[schemars(required)]
    pub evidence_after: Option<String>,
    #[schemars(range(min = 1, max = 128))]
    pub limit: u16,
    #[serde(deserialize_with = "deserialize_required_option")]
    #[schemars(required, range(min = 0, max = 9_223_372_036_854_775_807_u64))]
    pub review_cursor: Option<u64>,
}

impl Default for ReviewPageInput {
    fn default() -> Self {
        Self {
            finding_after: None,
            evidence_after: None,
            limit: 128,
            review_cursor: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReviewRecordStateInput {
    Current,
    Invalidated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlanningReviewDispositionInput {
    Clean,
    ChangesRequested,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReviewFindingView {
    pub finding_id: String,
    pub path: String,
    pub kind: FindingKindInput,
    #[schemars(required)]
    pub assignment_id: Option<String>,
    #[schemars(required)]
    pub evidence_id: Option<String>,
    pub severity: FindingSeverityInput,
    pub summary: String,
    pub detail: String,
    pub disposition: FindingDispositionInput,
    pub recorded_sequence: u64,
    pub state: ReviewRecordStateInput,
    #[schemars(required)]
    pub invalidated_sequence: Option<u64>,
    #[schemars(required)]
    pub snapshot_id: Option<String>,
    #[schemars(required)]
    pub revision_path: Option<String>,
    #[schemars(required)]
    pub section_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReviewEvidenceView {
    pub evidence_id: String,
    pub snapshot_id: String,
    pub disposition: PlanningReviewDispositionInput,
    pub recorded_sequence: u64,
    pub state: ReviewRecordStateInput,
    pub matching_finding_ids: Vec<String>,
    #[schemars(required)]
    pub invalidated_sequence: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReviewFindingPageView {
    pub items: Vec<ReviewFindingView>,
    pub total: u64,
    #[schemars(required)]
    pub next_after: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReviewEvidencePageView {
    pub items: Vec<ReviewEvidenceView>,
    pub total: u64,
    #[schemars(required)]
    pub next_after: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReviewRecordsView {
    #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
    pub review_cursor: u64,
    pub findings: ReviewFindingPageView,
    pub evidence: ReviewEvidencePageView,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FindingStatusView {
    pub finding_id: String,
    pub path: String,
    pub kind: FindingKindInput,
    pub severity: FindingSeverityInput,
    pub summary: String,
    pub disposition: FindingDispositionInput,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GitOperationKindInput {
    GeneratedPlans,
    Publication,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GitOperationStateInput {
    Prepared,
    GitCommitted,
    ExternalApplied,
    FailedNoMutation,
    Recorded,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PublicationAttestationStateInput {
    Available,
    Consuming,
    Retryable,
    Consumed,
    Cancelled,
    Superseded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RecoveryStateInput {
    Complete,
    Resume,
    Retry,
    AwaitAttestation,
    InspectExternal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GitOperationStatusView {
    pub kind: GitOperationKindInput,
    pub state: GitOperationStateInput,
    pub recovery: RecoveryStateInput,
    pub prepared_digest: String,
    pub expected_head: String,
    pub resulting_commit: Option<String>,
    pub snapshot_digest: String,
    pub target: Option<PublicationTargetInput>,
    pub failure: Option<String>,
    pub attestation_state: Option<PublicationAttestationStateInput>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ParentReopenStateInput {
    Incomplete,
    Eligible,
    Reauthoring,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ParentReopenStatusView {
    pub state: ParentReopenStateInput,
    #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
    pub generation: u64,
    #[schemars(required)]
    pub interrupted_stage: Option<LifecycleStageInput>,
    #[schemars(required, range(min = 1, max = 9_223_372_036_854_775_807_u64))]
    pub opened_sequence: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScopedStatusView {
    pub scope: String,
    pub lifecycle_stage: LifecycleStageInput,
    #[schemars(required)]
    pub reopen: Option<ParentReopenStatusView>,
    pub planning: PlanningStatusView,
    pub actions: Vec<ActionStatusView>,
    pub findings: Vec<FindingStatusView>,
    pub finding_count: u64,
    pub findings_truncated: bool,
    pub current_clean_evidence_count: u64,
    pub current_changes_requested_evidence_count: u64,
    pub review_records: ReviewRecordsView,
    pub git_evidence: GitEvidenceView,
    pub generated_operation: Option<GitOperationStatusView>,
    pub publication: Option<GitOperationStatusView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StatusView {
    pub workspace: WorkspaceStatusView,
    pub scope: Option<ScopedStatusView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GenerationResult {
    pub path: String,
    pub mode: GenerationMode,
    pub snapshot_digest: String,
    pub candidate_digest: String,
    pub clean: bool,
    pub drift: Vec<GenerationDriftFact>,
    pub resulting_commit: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImportResult {
    pub workspace: WorkspaceProvenanceKey,
    pub project_path: String,
    pub packet_digest: String,
    #[serde(deserialize_with = "deserialize_public_cursor")]
    #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
    pub workspace_cursor: u64,
    pub document_count: u32,
    pub retired_allocation_count: u32,
}

fn deserialize_public_cursor<'de, D>(deserializer: D) -> Result<u64, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = u64::deserialize(deserializer)?;
    if value > i64::MAX as u64 {
        return Err(serde::de::Error::custom(
            "workspace cursor exceeds the public integer bound",
        ));
    }
    Ok(value)
}

fn deserialize_public_positive<'de, D>(deserializer: D) -> Result<u64, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = deserialize_public_cursor(deserializer)?;
    if value == 0 {
        return Err(serde::de::Error::custom(
            "positive issue value must be at least one",
        ));
    }
    Ok(value)
}

fn deserialize_optional_public_cursor<'de, D>(deserializer: D) -> Result<Option<u64>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<u64>::deserialize(deserializer)?
        .map(|value| {
            if value > i64::MAX as u64 {
                Err(serde::de::Error::custom(
                    "issue cursor exceeds the public integer bound",
                ))
            } else {
                Ok(value)
            }
        })
        .transpose()
}

fn deserialize_optional_public_positive<'de, D>(deserializer: D) -> Result<Option<u64>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    deserialize_optional_public_cursor(deserializer)?.map_or(Ok(None), |value| {
        if value == 0 {
            Err(serde::de::Error::custom(
                "positive issue value must be at least one",
            ))
        } else {
            Ok(Some(value))
        }
    })
}

fn deserialize_issue_limit<'de, D>(deserializer: D) -> Result<u16, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = u16::deserialize(deserializer)?;
    if !(1..=128).contains(&value) {
        return Err(serde::de::Error::custom(
            "issue page limit must be between 1 and 128",
        ));
    }
    Ok(value)
}

fn deserialize_required_option<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct PurgePreview {
    pub workspace: String,
    pub incarnation: String,
    #[schemars(range(min = 0, max = 9_223_372_036_854_775_807_u64))]
    pub cursor: u64,
    pub project_paths: Vec<String>,
    pub confirmation: String,
    pub purged: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct DashboardOpenResult {
    pub dashboard: DashboardInfo,
    pub project_path: Option<String>,
}
