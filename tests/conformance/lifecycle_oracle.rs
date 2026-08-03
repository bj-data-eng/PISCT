use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Role {
    Coordinator,
    Worker,
    Reviewer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum ActionKind {
    Author,
    PlanningReview,
    Implement,
    TaskReview,
    Correct,
    HolisticReview,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PublicationAssignment {
    InitiativeSprawlReview,
    SemverClassification,
    GeneratedPlanningSnapshot,
    AuthorizedPublication,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Path {
    Project,
    Initiative,
    Sequence,
    Cycle,
    TaskOne,
    TaskTwo,
}

impl Path {
    pub(crate) const ALL: [Self; 6] = [
        Self::Project,
        Self::Initiative,
        Self::Sequence,
        Self::Cycle,
        Self::TaskOne,
        Self::TaskTwo,
    ];

    pub(crate) fn normalize(raw: &str) -> Option<Self> {
        match raw {
            "P01" => Some(Self::Project),
            "P01/I01" => Some(Self::Initiative),
            "P01/I01/S01" => Some(Self::Sequence),
            "P01/I01/S01/C01" => Some(Self::Cycle),
            "P01/I01/S01/C01/T01" => Some(Self::TaskOne),
            "P01/I01/S01/C01/T02" => Some(Self::TaskTwo),
            _ => None,
        }
    }

    pub(crate) const fn normalized(self) -> &'static str {
        match self {
            Self::Project => "P01",
            Self::Initiative => "P01/I01",
            Self::Sequence => "P01/I01/S01",
            Self::Cycle => "P01/I01/S01/C01",
            Self::TaskOne => "P01/I01/S01/C01/T01",
            Self::TaskTwo => "P01/I01/S01/C01/T02",
        }
    }

    const fn parent(self) -> Option<Self> {
        match self {
            Self::Project => None,
            Self::Initiative => Some(Self::Project),
            Self::Sequence => Some(Self::Initiative),
            Self::Cycle => Some(Self::Sequence),
            Self::TaskOne | Self::TaskTwo => Some(Self::Cycle),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OracleStage {
    NotStarted,
    AuthoredPlanning,
    PlanningReview,
    Implementation,
    TaskReview,
    HolisticReview,
    PublicationEligible,
    Published,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WorkState {
    Eligible,
    Reserved,
    Completed,
    Returned,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReservationState {
    None,
    Available,
    Reserved,
    Returned,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TaskReadiness {
    Blocked,
    Ready,
    Accepted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CursorEffect {
    Unchanged,
    AdvancedOnce,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CreateKind {
    Project,
    Initiative,
    Sequence,
    Cycle,
    Task,
}

impl CreateKind {
    pub(crate) const fn public_label(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::Initiative => "initiative",
            Self::Sequence => "sequence",
            Self::Cycle => "cycle",
            Self::Task => "task",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CreateEffect {
    kind: CreateKind,
    path: Path,
    expected_cursor: u64,
    resulting_cursor: u64,
}

impl CreateEffect {
    pub(crate) const fn path(&self) -> Path {
        self.path
    }

    pub(crate) const fn expected_cursor(&self) -> u64 {
        self.expected_cursor
    }

    pub(crate) const fn resulting_cursor(&self) -> u64 {
        self.resulting_cursor
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ImportEffect {
    project_path: Path,
    expected_cursor: u64,
    resulting_cursor: u64,
    packet_digest: String,
    document_count: u32,
    retired_allocation_count: u32,
}

impl ImportEffect {
    pub(crate) const fn expected_cursor(&self) -> u64 {
        self.expected_cursor
    }

    pub(crate) const fn resulting_cursor(&self) -> u64 {
        self.resulting_cursor
    }

    pub(crate) fn packet_digest(&self) -> &str {
        &self.packet_digest
    }

    pub(crate) const fn document_count(&self) -> u32 {
        self.document_count
    }

    pub(crate) const fn retired_allocation_count(&self) -> u32 {
        self.retired_allocation_count
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ImportFixtureAuthority {
    project_folder: String,
    project_path: Path,
    packet_digest: String,
    document_count: u32,
    retired_allocation_count: u32,
}

impl ImportFixtureAuthority {
    pub(crate) fn new(
        project_folder: impl Into<String>,
        project_path: &str,
        packet_digest: impl Into<String>,
        document_count: u32,
        retired_allocation_count: u32,
    ) -> Result<Self, String> {
        let project_folder = project_folder.into();
        if !project_folder.starts_with("plans/P")
            || project_folder.contains("..")
            || project_folder.starts_with('/')
        {
            return Err(format!(
                "fixture import project folder is not normalized: {project_folder:?}"
            ));
        }
        let project_path = Path::normalize(project_path)
            .filter(|path| *path == Path::Project)
            .ok_or_else(|| {
                format!("fixture import project path is not canonical: {project_path:?}")
            })?;
        let packet_digest = packet_digest.into();
        let digest = packet_digest
            .strip_prefix("sha256:")
            .filter(|digest| {
                digest.len() == 64
                    && digest
                        .bytes()
                        .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
            })
            .ok_or_else(|| {
                format!("fixture import packet digest is not canonical: {packet_digest:?}")
            })?;
        debug_assert_eq!(digest.len(), 64);
        Ok(Self {
            project_folder,
            project_path,
            packet_digest,
            document_count,
            retired_allocation_count,
        })
    }

    pub(crate) fn project_folder(&self) -> &str {
        &self.project_folder
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PurgeEffect {
    Preview {
        project_path: Path,
        cursor: u64,
    },
    Execute {
        project_path: Path,
        cursor: u64,
        confirmation: String,
    },
}

impl PurgeEffect {
    pub(crate) const fn project_path(&self) -> Path {
        match self {
            Self::Preview { project_path, .. } | Self::Execute { project_path, .. } => {
                *project_path
            }
        }
    }

    pub(crate) const fn cursor(&self) -> u64 {
        match self {
            Self::Preview { cursor, .. } | Self::Execute { cursor, .. } => *cursor,
        }
    }

    pub(crate) const fn purged(&self) -> bool {
        matches!(self, Self::Execute { .. })
    }

    pub(crate) fn confirmation(&self) -> Option<&str> {
        match self {
            Self::Preview { .. } => None,
            Self::Execute { confirmation, .. } => Some(confirmation),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MutationEffect {
    None,
    Lifecycle(LifecycleAction),
    Create(CreateEffect),
    Import(ImportEffect),
    Purge(PurgeEffect),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StableErrorCode {
    CoordinationRejected,
    StaleGeneration,
    AuthorizationDenied,
}

impl StableErrorCode {
    pub(crate) const fn public_code(self) -> &'static str {
        match self {
            Self::CoordinationRejected => "coordination_rejected",
            Self::StaleGeneration => "stale_generation",
            Self::AuthorizationDenied => "authorization_denied",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PublicResult {
    LifecycleStarted,
    ImportedReviewSeeded,
    AssignmentReserved,
    AssignmentReturned,
    SubmissionAccepted,
    ReviewAccepted,
    CorrectionRequested,
    AssignmentsInvalidated,
    PublicationAttested,
    Published,
}

impl PublicResult {
    pub(crate) fn mutated(self) -> Self {
        match self {
            Self::LifecycleStarted => Self::Published,
            _ => Self::LifecycleStarted,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FixtureMutation {
    Stage,
    LifecycleRevision,
    AssignmentGeneration,
    Action,
    TaskOneImplementation,
    TaskOneReview,
    TaskTwoImplementation,
    TaskTwoReview,
    DependencyReadiness,
    Reservation,
    Invalidation,
    StableError,
    CursorEffect,
    PublicationAttestation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum IntentBranch {
    CoordinatorCreate,
    CoordinatorEditDocumentInsert,
    CoordinatorEditDocumentReplace,
    CoordinatorEditDocumentMove,
    CoordinatorEditDocumentArchive,
    CoordinatorEditDocumentRestore,
    CoordinatorEditDependencyAdd,
    CoordinatorEditDependencyRemove,
    CoordinatorStart,
    CoordinatorNext,
    CoordinatorPrompt,
    CoordinatorVerify,
    CoordinatorSubmitBlocked,
    CoordinatorSubmitReturned,
    CoordinatorSubmitCompleted,
    CoordinatorSubmitAccepted,
    CoordinatorGeneratePreview,
    CoordinatorGenerateApply,
    CoordinatorPublishDocumentRevision,
    CoordinatorPublishPlanningSnapshot,
    CoordinatorPublishPreparePush,
    CoordinatorPublishPrepareFsck,
    CoordinatorPublishAttestationPush,
    CoordinatorPublishAttestationFsck,
    WorkerPrompt,
    WorkerVerify,
    ReviewerPrompt,
    ReviewerVerify,
    AdminCorrectReturnAssignment,
    AdminCorrectReopenAccepted,
    AdminCorrectResolveFinding,
    AdminCorrectReleaseReservation,
    AdminImport,
    AdminPurge,
}

impl IntentBranch {
    pub(crate) const ALL: [Self; 34] = [
        Self::CoordinatorCreate,
        Self::CoordinatorEditDocumentInsert,
        Self::CoordinatorEditDocumentReplace,
        Self::CoordinatorEditDocumentMove,
        Self::CoordinatorEditDocumentArchive,
        Self::CoordinatorEditDocumentRestore,
        Self::CoordinatorEditDependencyAdd,
        Self::CoordinatorEditDependencyRemove,
        Self::CoordinatorStart,
        Self::CoordinatorNext,
        Self::CoordinatorPrompt,
        Self::CoordinatorVerify,
        Self::CoordinatorSubmitBlocked,
        Self::CoordinatorSubmitReturned,
        Self::CoordinatorSubmitCompleted,
        Self::CoordinatorSubmitAccepted,
        Self::CoordinatorGeneratePreview,
        Self::CoordinatorGenerateApply,
        Self::CoordinatorPublishDocumentRevision,
        Self::CoordinatorPublishPlanningSnapshot,
        Self::CoordinatorPublishPreparePush,
        Self::CoordinatorPublishPrepareFsck,
        Self::CoordinatorPublishAttestationPush,
        Self::CoordinatorPublishAttestationFsck,
        Self::WorkerPrompt,
        Self::WorkerVerify,
        Self::ReviewerPrompt,
        Self::ReviewerVerify,
        Self::AdminCorrectReturnAssignment,
        Self::AdminCorrectReopenAccepted,
        Self::AdminCorrectResolveFinding,
        Self::AdminCorrectReleaseReservation,
        Self::AdminImport,
        Self::AdminPurge,
    ];

    pub(crate) const fn expected_operation(self) -> Option<&'static str> {
        match self {
            Self::CoordinatorStart => Some("coordinator_start"),
            Self::CoordinatorSubmitBlocked
            | Self::CoordinatorSubmitReturned
            | Self::CoordinatorSubmitCompleted
            | Self::CoordinatorSubmitAccepted => Some("coordinator_submit"),
            Self::CoordinatorPublishPreparePush | Self::CoordinatorPublishPrepareFsck => {
                Some("publication_prepare")
            }
            Self::CoordinatorPublishAttestationPush | Self::CoordinatorPublishAttestationFsck => {
                Some("authorized_publication")
            }
            _ => None,
        }
    }

    pub(crate) const fn expected_submit_detail(self) -> Option<&'static str> {
        match self {
            Self::CoordinatorSubmitBlocked => Some("Blocked"),
            Self::CoordinatorSubmitReturned => Some("Returned"),
            Self::CoordinatorSubmitCompleted => Some("Completed"),
            Self::CoordinatorSubmitAccepted => Some("Accepted"),
            _ => None,
        }
    }

    pub(crate) const fn has_raw_result_path(self) -> bool {
        matches!(
            self,
            Self::CoordinatorStart
                | Self::CoordinatorSubmitBlocked
                | Self::CoordinatorSubmitReturned
                | Self::CoordinatorSubmitCompleted
                | Self::CoordinatorSubmitAccepted
                | Self::CoordinatorPublishPreparePush
                | Self::CoordinatorPublishPrepareFsck
                | Self::CoordinatorPublishAttestationPush
                | Self::CoordinatorPublishAttestationFsck
        )
    }

    pub(crate) const fn prompt_shape(self) -> RawPromptWireShape {
        match self {
            Self::CoordinatorPrompt => RawPromptWireShape::CoordinatorEnvelope,
            Self::WorkerPrompt | Self::ReviewerPrompt => RawPromptWireShape::DirectEnvelope,
            _ => RawPromptWireShape::None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RawPromptWireShape {
    None,
    CoordinatorEnvelope,
    DirectEnvelope,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum IntentRejectionCode {
    UnknownTool,
    UnknownDiscriminator,
    MalformedArguments,
    CoordinationRejected,
    StaleGeneration,
    AuthorizationDenied,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct IntentRejection {
    code: IntentRejectionCode,
    branch: Option<IntentBranch>,
    requested_lifecycle_action: Option<LifecycleAction>,
}

impl IntentRejection {
    pub(crate) const fn code(&self) -> IntentRejectionCode {
        self.code
    }

    pub(crate) const fn branch(&self) -> Option<IntentBranch> {
        self.branch
    }

    pub(crate) const fn requested_lifecycle_action(&self) -> Option<&LifecycleAction> {
        self.requested_lifecycle_action.as_ref()
    }

    pub(crate) const fn stable_rejection(&self) -> Option<StableRejection> {
        let code = match self.code {
            IntentRejectionCode::CoordinationRejected => StableErrorCode::CoordinationRejected,
            IntentRejectionCode::StaleGeneration => StableErrorCode::StaleGeneration,
            IntentRejectionCode::AuthorizationDenied => StableErrorCode::AuthorizationDenied,
            IntentRejectionCode::UnknownTool
            | IntentRejectionCode::UnknownDiscriminator
            | IntentRejectionCode::MalformedArguments => return None,
        };
        Some(StableRejection {
            code,
            retryable: matches!(code, StableErrorCode::StaleGeneration),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum McpSemanticAction {
    Inspect {
        branch: IntentBranch,
    },
    Mutate {
        branch: IntentBranch,
        effect: MutationEffect,
    },
    Edit {
        branches: Vec<IntentBranch>,
    },
}

impl McpSemanticAction {
    pub(crate) fn branch(&self) -> IntentBranch {
        match self {
            Self::Inspect { branch } | Self::Mutate { branch, .. } => *branch,
            Self::Edit { branches } => branches[0],
        }
    }

    pub(crate) fn lifecycle_action(&self) -> Option<&LifecycleAction> {
        match self {
            Self::Mutate {
                effect: MutationEffect::Lifecycle(lifecycle),
                ..
            } => Some(lifecycle),
            Self::Mutate { .. } => None,
            Self::Inspect { .. } | Self::Edit { .. } => None,
        }
    }

    pub(crate) fn mutation_effect(&self) -> Option<&MutationEffect> {
        match self {
            Self::Mutate { effect, .. } => Some(effect),
            Self::Inspect { .. } | Self::Edit { .. } => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum IntentLowering {
    Action(McpSemanticAction),
    Rejected(IntentRejection),
}

impl IntentLowering {
    pub(crate) const fn is_action(&self) -> bool {
        matches!(self, Self::Action(_))
    }

    pub(crate) const fn is_rejected(&self) -> bool {
        matches!(self, Self::Rejected(_))
    }

    pub(crate) fn expect_action(self, message: &str) -> McpSemanticAction {
        match self {
            Self::Action(action) => action,
            Self::Rejected(rejection) => panic!("{message}: rejected as {:?}", rejection.code),
        }
    }

    pub(crate) fn expect_rejected(self, message: &str) -> IntentRejection {
        match self {
            Self::Rejected(rejection) => rejection,
            Self::Action(action) => panic!("{message}: lowered as {action:?}"),
        }
    }

    fn with_rejection_branch(mut self, branch: IntentBranch) -> Self {
        if let Self::Rejected(rejection) = &mut self {
            rejection.branch = Some(branch);
        }
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct IntentInventoryEntry {
    branch: IntentBranch,
    tool: &'static str,
    normalized_arguments: Value,
}

impl IntentInventoryEntry {
    pub(crate) const fn branch(&self) -> IntentBranch {
        self.branch
    }

    pub(crate) const fn tool(&self) -> &'static str {
        self.tool
    }

    pub(crate) const fn normalized_arguments(&self) -> &Value {
        &self.normalized_arguments
    }
}

#[derive(Debug)]
struct ParsedIntent {
    branches: Vec<IntentBranch>,
    path: Option<Path>,
    generation: Option<u64>,
    administrative: Option<ParsedAdministrativeIntent>,
}

#[derive(Debug)]
enum ParsedAdministrativeIntent {
    Create {
        parent: Option<Path>,
        expected_cursor: u64,
    },
    Import {
        project_folder: String,
        project_path: Path,
        expected_cursor: u64,
    },
    Purge {
        project_path: Path,
        confirmation: Option<String>,
    },
}

pub(crate) fn intent_branch_inventory() -> Vec<IntentInventoryEntry> {
    let envelope = |outcome| {
        json!({
            "path": "P01/I01/S01/C01/T01",
            "generation": 1,
            "context_digest": "sha256:fixture-context",
            "outcome": outcome
        })
    };
    let verify = || {
        json!({
            "path": "P01/I01/S01/C01/T01",
            "generation": 1,
            "context_digest": "sha256:fixture-context",
            "format": "json"
        })
    };
    let correction = |operation| {
        json!({
            "correction": {
                "operation": operation,
                "path": "P01/I01/S01/C01/T01",
                "generation": 1,
                "context_digest": "sha256:fixture-context",
                "reason": "fixture reason"
            }
        })
    };
    vec![
        inventory_entry(
            IntentBranch::CoordinatorCreate,
            "coordinator_create",
            json!({
                "parent": null,
                "title": "Fixture Project",
                "expected_workspace_cursor": 0,
                "authorization": null
            }),
        ),
        inventory_entry(
            IntentBranch::CoordinatorEditDocumentInsert,
            "coordinator_edit",
            edit_document(json!({
                "operation": "insert",
                "parent_section_id": null,
                "ordinal": 1,
                "heading": "Objective",
                "body": "Fixture body",
                "section_kind": "objective"
            })),
        ),
        inventory_entry(
            IntentBranch::CoordinatorEditDocumentReplace,
            "coordinator_edit",
            edit_document(json!({
                "operation": "replace",
                "section_id": "01",
                "heading": "Objective",
                "body": "Fixture body",
                "section_kind": "objective"
            })),
        ),
        inventory_entry(
            IntentBranch::CoordinatorEditDocumentMove,
            "coordinator_edit",
            edit_document(json!({
                "operation": "move",
                "section_id": "01",
                "parent_section_id": null,
                "ordinal": 1
            })),
        ),
        inventory_entry(
            IntentBranch::CoordinatorEditDocumentArchive,
            "coordinator_edit",
            edit_document(json!({"operation": "archive", "section_id": "01"})),
        ),
        inventory_entry(
            IntentBranch::CoordinatorEditDocumentRestore,
            "coordinator_edit",
            edit_document(json!({
                "operation": "restore",
                "section_id": "01",
                "parent_section_id": null,
                "ordinal": 1
            })),
        ),
        inventory_entry(
            IntentBranch::CoordinatorEditDependencyAdd,
            "coordinator_edit",
            edit_dependency(json!({
                "operation": "add",
                "depends_on": "P01/I01/S01/C01/T01"
            })),
        ),
        inventory_entry(
            IntentBranch::CoordinatorEditDependencyRemove,
            "coordinator_edit",
            edit_dependency(json!({
                "operation": "remove",
                "depends_on": "P01/I01/S01/C01/T01"
            })),
        ),
        inventory_entry(
            IntentBranch::CoordinatorStart,
            "coordinator_start",
            json!({"path": "P01"}),
        ),
        inventory_entry(
            IntentBranch::CoordinatorNext,
            "coordinator_next",
            json!({"path": "P01"}),
        ),
        inventory_entry(
            IntentBranch::CoordinatorPrompt,
            "coordinator_prompt",
            json!({"path": "P01", "format": "json"}),
        ),
        inventory_entry(
            IntentBranch::CoordinatorVerify,
            "coordinator_verify",
            verify(),
        ),
        inventory_entry(
            IntentBranch::CoordinatorSubmitBlocked,
            "coordinator_submit",
            envelope("blocked"),
        ),
        inventory_entry(
            IntentBranch::CoordinatorSubmitReturned,
            "coordinator_submit",
            envelope("returned"),
        ),
        inventory_entry(
            IntentBranch::CoordinatorSubmitCompleted,
            "coordinator_submit",
            envelope("completed"),
        ),
        inventory_entry(
            IntentBranch::CoordinatorSubmitAccepted,
            "coordinator_submit",
            envelope("accepted"),
        ),
        inventory_entry(
            IntentBranch::CoordinatorGeneratePreview,
            "coordinator_generate",
            json!({"path": "P01", "mode": "preview"}),
        ),
        inventory_entry(
            IntentBranch::CoordinatorGenerateApply,
            "coordinator_generate",
            json!({"path": "P01", "mode": "apply"}),
        ),
        inventory_entry(
            IntentBranch::CoordinatorPublishDocumentRevision,
            "coordinator_publish",
            json!({"command": {
                "operation": "document_revision",
                "path": "P01",
                "expected_generation": 7
            }}),
        ),
        inventory_entry(
            IntentBranch::CoordinatorPublishPlanningSnapshot,
            "coordinator_publish",
            json!({"command": {
                "operation": "planning_snapshot",
                "path": "P01",
                "revisions": ["P01/V01"]
            }}),
        ),
        inventory_entry(
            IntentBranch::CoordinatorPublishPreparePush,
            "coordinator_publish",
            publication_prepare(json!({
                "target": "push",
                "remote": "origin",
                "destination": "refs/heads/main"
            })),
        ),
        inventory_entry(
            IntentBranch::CoordinatorPublishPrepareFsck,
            "coordinator_publish",
            publication_prepare(json!({"target": "fsck"})),
        ),
        inventory_entry(
            IntentBranch::CoordinatorPublishAttestationPush,
            "coordinator_publish",
            publication_attestation(json!({
                "target": "push",
                "remote": "origin",
                "destination": "refs/heads/main"
            })),
        ),
        inventory_entry(
            IntentBranch::CoordinatorPublishAttestationFsck,
            "coordinator_publish",
            publication_attestation(json!({"target": "fsck"})),
        ),
        inventory_entry(
            IntentBranch::WorkerPrompt,
            "worker_prompt",
            json!({"path": "P01/I01/S01/C01/T01", "format": "json"}),
        ),
        inventory_entry(IntentBranch::WorkerVerify, "worker_verify", verify()),
        inventory_entry(
            IntentBranch::ReviewerPrompt,
            "reviewer_prompt",
            json!({"path": "P01/I01/S01/C01/T01", "format": "json"}),
        ),
        inventory_entry(IntentBranch::ReviewerVerify, "reviewer_verify", verify()),
        inventory_entry(
            IntentBranch::AdminCorrectReturnAssignment,
            "admin_correct",
            correction("return_assignment"),
        ),
        inventory_entry(
            IntentBranch::AdminCorrectReopenAccepted,
            "admin_correct",
            correction("reopen_accepted"),
        ),
        inventory_entry(
            IntentBranch::AdminCorrectResolveFinding,
            "admin_correct",
            json!({"correction": {
                "operation": "resolve_finding",
                "path": "P01/I01/S01/C01/T01",
                "generation": 1,
                "context_digest": "sha256:fixture-context",
                "finding_id": "F01",
                "reason": "fixture reason"
            }}),
        ),
        inventory_entry(
            IntentBranch::AdminCorrectReleaseReservation,
            "admin_correct",
            json!({"correction": {
                "operation": "release_reservation",
                "path": "P01/I01/S01/C01/T01",
                "generation": 1,
                "reason": "fixture reason"
            }}),
        ),
        inventory_entry(
            IntentBranch::AdminImport,
            "admin_import",
            json!({
                "project_folder": "plans/P01-fixture",
                "expected_workspace_cursor": 0
            }),
        ),
        inventory_entry(
            IntentBranch::AdminPurge,
            "admin_purge",
            json!({"path": "P01", "confirmation": null}),
        ),
    ]
}

fn inventory_entry(
    branch: IntentBranch,
    tool: &'static str,
    normalized_arguments: Value,
) -> IntentInventoryEntry {
    IntentInventoryEntry {
        branch,
        tool,
        normalized_arguments,
    }
}

fn edit_document(operation: Value) -> Value {
    json!({
        "path": "P01",
        "expected_generation": 7,
        "document_operations": [operation],
        "dependency_operations": []
    })
}

fn edit_dependency(operation: Value) -> Value {
    json!({
        "path": "P01/I01/S01/C01/T02",
        "expected_generation": 7,
        "document_operations": [],
        "dependency_operations": [operation]
    })
}

fn publication_prepare(target: Value) -> Value {
    json!({"command": {
        "operation": "publication_prepare",
        "path": "P01",
        "target": target,
        "snapshot_digest": "sha256:fixture-snapshot"
    }})
}

fn publication_attestation(target: Value) -> Value {
    json!({"command": {
        "operation": "publication_attestation",
        "path": "P01",
        "target": target,
        "snapshot_digest": "sha256:fixture-snapshot",
        "expected_head": "0123456789abcdef",
        "prepared_operation_digest": "sha256:fixture-operation",
        "one_use_proof": "fixture-proof"
    }})
}

pub(crate) fn lower_mcp_intent(
    tool: &str,
    normalized_arguments: &Value,
    before: &LifecycleOracle,
) -> IntentLowering {
    match parse_intent(tool, normalized_arguments) {
        Ok(intent) => lower_parsed_intent(intent, before),
        Err(code) => rejected_intent(code),
    }
}

fn parse_intent(tool: &str, arguments: &Value) -> Result<ParsedIntent, IntentRejectionCode> {
    match tool {
        "coordinator_create" => parse_create(arguments),
        "coordinator_edit" => parse_edit(arguments),
        "coordinator_start" => parse_path_only(
            arguments,
            &["path", "execution_workspace"],
            IntentBranch::CoordinatorStart,
        ),
        "coordinator_next" => parse_path_only(arguments, &["path"], IntentBranch::CoordinatorNext),
        "coordinator_prompt" => parse_prompt(arguments, IntentBranch::CoordinatorPrompt),
        "coordinator_verify" => parse_verify(arguments, IntentBranch::CoordinatorVerify),
        "coordinator_submit" => parse_submit(arguments),
        "coordinator_generate" => parse_generate(arguments),
        "coordinator_publish" => parse_publish(arguments),
        "worker_prompt" => parse_prompt(arguments, IntentBranch::WorkerPrompt),
        "worker_verify" => parse_verify(arguments, IntentBranch::WorkerVerify),
        "reviewer_prompt" => parse_prompt(arguments, IntentBranch::ReviewerPrompt),
        "reviewer_verify" => parse_verify(arguments, IntentBranch::ReviewerVerify),
        "admin_correct" => parse_correction(arguments),
        "admin_import" => parse_import(arguments),
        "admin_purge" => parse_purge(arguments),
        _ => Err(IntentRejectionCode::UnknownTool),
    }
}

fn parse_create(arguments: &Value) -> Result<ParsedIntent, IntentRejectionCode> {
    let object = exact_object(
        arguments,
        &[
            "parent",
            "title",
            "expected_workspace_cursor",
            "authorization",
        ],
        &["title", "expected_workspace_cursor"],
    )?;
    optional_string_or_null(object, "parent")?;
    let parent = object
        .get("parent")
        .filter(|value| !value.is_null())
        .map(|value| {
            value
                .as_str()
                .ok_or(IntentRejectionCode::MalformedArguments)
                .and_then(canonical_path)
        })
        .transpose()?;
    nonempty_string(object, "title")?;
    let expected_cursor = unsigned(object, "expected_workspace_cursor")?;
    if let Some(authorization) = object.get("authorization")
        && !authorization.is_null()
    {
        let authorization = exact_object(
            authorization,
            &["path", "generation", "context_digest"],
            &["path", "generation", "context_digest"],
        )?;
        canonical_path(nonempty_string(authorization, "path")?)?;
        unsigned(authorization, "generation")?;
        nonempty_string(authorization, "context_digest")?;
    }
    Ok(parsed_administrative(
        IntentBranch::CoordinatorCreate,
        ParsedAdministrativeIntent::Create {
            parent,
            expected_cursor,
        },
    ))
}

fn parse_edit(arguments: &Value) -> Result<ParsedIntent, IntentRejectionCode> {
    let object = exact_object(
        arguments,
        &[
            "path",
            "expected_generation",
            "document_operations",
            "dependency_operations",
        ],
        &["path", "expected_generation"],
    )?;
    let path = canonical_path(nonempty_string(object, "path")?)?;
    let generation = unsigned(object, "expected_generation")?;
    let mut branches = Vec::new();
    for operation in optional_array(object, "document_operations")? {
        branches.push(parse_document_edit(operation)?);
    }
    for operation in optional_array(object, "dependency_operations")? {
        branches.push(parse_dependency_edit(operation)?);
    }
    if branches.is_empty() {
        return Err(IntentRejectionCode::MalformedArguments);
    }
    Ok(ParsedIntent {
        branches,
        path: Some(path),
        generation: Some(generation),
        administrative: None,
    })
}

fn parse_document_edit(operation: &Value) -> Result<IntentBranch, IntentRejectionCode> {
    let object = operation
        .as_object()
        .ok_or(IntentRejectionCode::MalformedArguments)?;
    let discriminator = object
        .get("operation")
        .and_then(Value::as_str)
        .ok_or(IntentRejectionCode::MalformedArguments)?;
    let (branch, allowed, required): (IntentBranch, &[&str], &[&str]) = match discriminator {
        "insert" => (
            IntentBranch::CoordinatorEditDocumentInsert,
            &[
                "operation",
                "parent_section_id",
                "ordinal",
                "heading",
                "body",
                "section_kind",
            ],
            &["operation", "ordinal", "heading", "body", "section_kind"],
        ),
        "replace" => (
            IntentBranch::CoordinatorEditDocumentReplace,
            &["operation", "section_id", "heading", "body", "section_kind"],
            &["operation", "section_id", "heading", "body", "section_kind"],
        ),
        "move" => (
            IntentBranch::CoordinatorEditDocumentMove,
            &["operation", "section_id", "parent_section_id", "ordinal"],
            &["operation", "section_id", "ordinal"],
        ),
        "archive" => (
            IntentBranch::CoordinatorEditDocumentArchive,
            &["operation", "section_id"],
            &["operation", "section_id"],
        ),
        "restore" => (
            IntentBranch::CoordinatorEditDocumentRestore,
            &["operation", "section_id", "parent_section_id", "ordinal"],
            &["operation", "section_id", "ordinal"],
        ),
        _ => return Err(IntentRejectionCode::UnknownDiscriminator),
    };
    let object = exact_object(operation, allowed, required)?;
    if let Some(section_id) = object.get("section_id") {
        nonempty_value_string(section_id)?;
    }
    optional_string_or_null(object, "parent_section_id")?;
    if object.contains_key("ordinal") {
        unsigned(object, "ordinal")?;
    }
    for key in ["heading", "body"] {
        if let Some(value) = object.get(key) {
            nonempty_value_string(value)?;
        }
    }
    if object.contains_key("section_kind") {
        let kind = nonempty_string(object, "section_kind")?;
        if !matches!(
            kind,
            "purpose"
                | "objective"
                | "scope"
                | "constraint"
                | "acceptance"
                | "evidence"
                | "dependency"
                | "return_contract"
                | "narrative"
        ) {
            return Err(IntentRejectionCode::UnknownDiscriminator);
        }
    }
    Ok(branch)
}

fn parse_dependency_edit(operation: &Value) -> Result<IntentBranch, IntentRejectionCode> {
    let object = exact_object(
        operation,
        &["operation", "depends_on"],
        &["operation", "depends_on"],
    )?;
    canonical_path(nonempty_string(object, "depends_on")?)?;
    match object.get("operation").and_then(Value::as_str) {
        Some("add") => Ok(IntentBranch::CoordinatorEditDependencyAdd),
        Some("remove") => Ok(IntentBranch::CoordinatorEditDependencyRemove),
        Some(_) => Err(IntentRejectionCode::UnknownDiscriminator),
        None => Err(IntentRejectionCode::MalformedArguments),
    }
}

fn parse_path_only(
    arguments: &Value,
    allowed: &[&str],
    branch: IntentBranch,
) -> Result<ParsedIntent, IntentRejectionCode> {
    let object = exact_object(arguments, allowed, &["path"])?;
    let path = canonical_path(nonempty_string(object, "path")?)?;
    optional_string_or_null(object, "execution_workspace")?;
    Ok(parsed(branch, Some(path), None))
}

fn parse_prompt(
    arguments: &Value,
    branch: IntentBranch,
) -> Result<ParsedIntent, IntentRejectionCode> {
    let object = exact_object(arguments, &["path", "format"], &["path"])?;
    let path = canonical_path(nonempty_string(object, "path")?)?;
    validate_format(object)?;
    Ok(parsed(branch, Some(path), None))
}

fn parse_verify(
    arguments: &Value,
    branch: IntentBranch,
) -> Result<ParsedIntent, IntentRejectionCode> {
    let object = exact_object(
        arguments,
        &[
            "path",
            "generation",
            "context_digest",
            "check_ids",
            "format",
        ],
        &["path", "generation", "context_digest"],
    )?;
    let path = canonical_path(nonempty_string(object, "path")?)?;
    let generation = unsigned(object, "generation")?;
    nonempty_string(object, "context_digest")?;
    if let Some(check_ids) = object.get("check_ids")
        && !check_ids.is_null()
    {
        let check_ids = check_ids
            .as_array()
            .ok_or(IntentRejectionCode::MalformedArguments)?;
        if check_ids.iter().any(|value| {
            value
                .as_str()
                .is_none_or(|check_id| check_id.trim().is_empty())
        }) {
            return Err(IntentRejectionCode::MalformedArguments);
        }
    }
    validate_format(object)?;
    Ok(parsed(branch, Some(path), Some(generation)))
}

fn parse_submit(arguments: &Value) -> Result<ParsedIntent, IntentRejectionCode> {
    let object = exact_object(
        arguments,
        &["path", "generation", "context_digest", "outcome", "summary"],
        &["path", "generation", "context_digest", "outcome"],
    )?;
    let path = canonical_path(nonempty_string(object, "path")?)?;
    let generation = unsigned(object, "generation")?;
    nonempty_string(object, "context_digest")?;
    optional_string_or_null(object, "summary")?;
    let branch = match object.get("outcome").and_then(Value::as_str) {
        Some("blocked") => IntentBranch::CoordinatorSubmitBlocked,
        Some("returned") => IntentBranch::CoordinatorSubmitReturned,
        Some("completed") => IntentBranch::CoordinatorSubmitCompleted,
        Some("accepted") => IntentBranch::CoordinatorSubmitAccepted,
        Some(_) => return Err(IntentRejectionCode::UnknownDiscriminator),
        None => return Err(IntentRejectionCode::MalformedArguments),
    };
    Ok(parsed(branch, Some(path), Some(generation)))
}

fn parse_generate(arguments: &Value) -> Result<ParsedIntent, IntentRejectionCode> {
    let object = exact_object(arguments, &["path", "mode"], &["path", "mode"])?;
    let path = canonical_path(nonempty_string(object, "path")?)?;
    let branch = match object.get("mode").and_then(Value::as_str) {
        Some("preview") => IntentBranch::CoordinatorGeneratePreview,
        Some("apply") => IntentBranch::CoordinatorGenerateApply,
        Some(_) => return Err(IntentRejectionCode::UnknownDiscriminator),
        None => return Err(IntentRejectionCode::MalformedArguments),
    };
    Ok(parsed(branch, Some(path), None))
}

fn parse_publish(arguments: &Value) -> Result<ParsedIntent, IntentRejectionCode> {
    let outer = exact_object(arguments, &["command"], &["command"])?;
    let command = outer
        .get("command")
        .ok_or(IntentRejectionCode::MalformedArguments)?;
    let discriminator = command
        .get("operation")
        .and_then(Value::as_str)
        .ok_or(IntentRejectionCode::MalformedArguments)?;
    match discriminator {
        "document_revision" => {
            let command = exact_object(
                command,
                &["operation", "path", "expected_generation"],
                &["operation", "path", "expected_generation"],
            )?;
            let path = canonical_path(nonempty_string(command, "path")?)?;
            let generation = unsigned(command, "expected_generation")?;
            Ok(parsed(
                IntentBranch::CoordinatorPublishDocumentRevision,
                Some(path),
                Some(generation),
            ))
        }
        "planning_snapshot" => {
            let command = exact_object(
                command,
                &["operation", "path", "revisions"],
                &["operation", "path", "revisions"],
            )?;
            let path = canonical_path(nonempty_string(command, "path")?)?;
            let revisions = command
                .get("revisions")
                .and_then(Value::as_array)
                .ok_or(IntentRejectionCode::MalformedArguments)?;
            if revisions.is_empty()
                || revisions.iter().any(|value| {
                    value
                        .as_str()
                        .is_none_or(|revision| revision.trim().is_empty())
                })
            {
                return Err(IntentRejectionCode::MalformedArguments);
            }
            Ok(parsed(
                IntentBranch::CoordinatorPublishPlanningSnapshot,
                Some(path),
                None,
            ))
        }
        "publication_prepare" => parse_publication_operation(command, false),
        "publication_attestation" => parse_publication_operation(command, true),
        _ => Err(IntentRejectionCode::UnknownDiscriminator),
    }
}

fn parse_publication_operation(
    command: &Value,
    attestation: bool,
) -> Result<ParsedIntent, IntentRejectionCode> {
    let mut allowed = vec!["operation", "path", "target", "snapshot_digest"];
    let mut required = allowed.clone();
    if attestation {
        allowed.extend([
            "expected_head",
            "prepared_operation_digest",
            "one_use_proof",
        ]);
        required.extend([
            "expected_head",
            "prepared_operation_digest",
            "one_use_proof",
        ]);
    }
    let command = exact_object(command, &allowed, &required)?;
    let path = canonical_path(nonempty_string(command, "path")?)?;
    nonempty_string(command, "snapshot_digest")?;
    for key in [
        "expected_head",
        "prepared_operation_digest",
        "one_use_proof",
    ] {
        if command.contains_key(key) {
            nonempty_string(command, key)?;
        }
    }
    let target = command
        .get("target")
        .ok_or(IntentRejectionCode::MalformedArguments)?;
    let target_object = target
        .as_object()
        .ok_or(IntentRejectionCode::MalformedArguments)?;
    let is_push = match target_object.get("target").and_then(Value::as_str) {
        Some("push") => {
            let target = exact_object(
                target,
                &["target", "remote", "destination"],
                &["target", "remote", "destination"],
            )?;
            nonempty_string(target, "remote")?;
            nonempty_string(target, "destination")?;
            true
        }
        Some("fsck") => {
            exact_object(target, &["target"], &["target"])?;
            false
        }
        Some(_) => return Err(IntentRejectionCode::UnknownDiscriminator),
        None => return Err(IntentRejectionCode::MalformedArguments),
    };
    let branch = match (attestation, is_push) {
        (false, true) => IntentBranch::CoordinatorPublishPreparePush,
        (false, false) => IntentBranch::CoordinatorPublishPrepareFsck,
        (true, true) => IntentBranch::CoordinatorPublishAttestationPush,
        (true, false) => IntentBranch::CoordinatorPublishAttestationFsck,
    };
    Ok(parsed(branch, Some(path), None))
}

fn parse_correction(arguments: &Value) -> Result<ParsedIntent, IntentRejectionCode> {
    let outer = exact_object(arguments, &["correction"], &["correction"])?;
    let correction = outer
        .get("correction")
        .ok_or(IntentRejectionCode::MalformedArguments)?;
    let discriminator = correction
        .get("operation")
        .and_then(Value::as_str)
        .ok_or(IntentRejectionCode::MalformedArguments)?;
    let (branch, allowed, required): (IntentBranch, &[&str], &[&str]) = match discriminator {
        "return_assignment" => (
            IntentBranch::AdminCorrectReturnAssignment,
            &[
                "operation",
                "path",
                "generation",
                "context_digest",
                "reason",
            ],
            &[
                "operation",
                "path",
                "generation",
                "context_digest",
                "reason",
            ],
        ),
        "reopen_accepted" => (
            IntentBranch::AdminCorrectReopenAccepted,
            &[
                "operation",
                "path",
                "generation",
                "context_digest",
                "reason",
            ],
            &[
                "operation",
                "path",
                "generation",
                "context_digest",
                "reason",
            ],
        ),
        "resolve_finding" => (
            IntentBranch::AdminCorrectResolveFinding,
            &[
                "operation",
                "path",
                "generation",
                "context_digest",
                "finding_id",
                "reason",
            ],
            &[
                "operation",
                "path",
                "generation",
                "context_digest",
                "finding_id",
                "reason",
            ],
        ),
        "release_reservation" => (
            IntentBranch::AdminCorrectReleaseReservation,
            &["operation", "path", "generation", "reason"],
            &["operation", "path", "generation", "reason"],
        ),
        _ => return Err(IntentRejectionCode::UnknownDiscriminator),
    };
    let correction = exact_object(correction, allowed, required)?;
    let path = canonical_path(nonempty_string(correction, "path")?)?;
    let generation = unsigned(correction, "generation")?;
    nonempty_string(correction, "reason")?;
    if correction.contains_key("context_digest") {
        nonempty_string(correction, "context_digest")?;
    }
    if correction.contains_key("finding_id") {
        nonempty_string(correction, "finding_id")?;
    }
    Ok(parsed(branch, Some(path), Some(generation)))
}

fn parse_import(arguments: &Value) -> Result<ParsedIntent, IntentRejectionCode> {
    let object = exact_object(
        arguments,
        &["project_folder", "expected_workspace_cursor"],
        &["project_folder", "expected_workspace_cursor"],
    )?;
    let folder = nonempty_string(object, "project_folder")?;
    if !folder.starts_with("plans/P") || folder.contains("..") || folder.starts_with('/') {
        return Err(IntentRejectionCode::MalformedArguments);
    }
    let project = folder
        .strip_prefix("plans/")
        .and_then(|folder| folder.split('-').next())
        .and_then(Path::normalize)
        .filter(|path| *path == Path::Project)
        .ok_or(IntentRejectionCode::MalformedArguments)?;
    let expected_cursor = unsigned(object, "expected_workspace_cursor")?;
    Ok(parsed_administrative(
        IntentBranch::AdminImport,
        ParsedAdministrativeIntent::Import {
            project_folder: folder.to_owned(),
            project_path: project,
            expected_cursor,
        },
    ))
}

fn parse_purge(arguments: &Value) -> Result<ParsedIntent, IntentRejectionCode> {
    let object = exact_object(arguments, &["path", "confirmation"], &["path"])?;
    let path = canonical_path(nonempty_string(object, "path")?)?;
    optional_string_or_null(object, "confirmation")?;
    let confirmation = object
        .get("confirmation")
        .filter(|value| !value.is_null())
        .and_then(Value::as_str)
        .map(str::to_owned);
    Ok(parsed_administrative(
        IntentBranch::AdminPurge,
        ParsedAdministrativeIntent::Purge {
            project_path: path,
            confirmation,
        },
    ))
}

fn parsed(branch: IntentBranch, path: Option<Path>, generation: Option<u64>) -> ParsedIntent {
    ParsedIntent {
        branches: vec![branch],
        path,
        generation,
        administrative: None,
    }
}

fn parsed_administrative(
    branch: IntentBranch,
    administrative: ParsedAdministrativeIntent,
) -> ParsedIntent {
    ParsedIntent {
        branches: vec![branch],
        path: None,
        generation: None,
        administrative: Some(administrative),
    }
}

fn exact_object<'a>(
    value: &'a Value,
    allowed: &[&str],
    required: &[&str],
) -> Result<&'a Map<String, Value>, IntentRejectionCode> {
    let object = value
        .as_object()
        .ok_or(IntentRejectionCode::MalformedArguments)?;
    if object.keys().any(|key| !allowed.contains(&key.as_str()))
        || required.iter().any(|key| !object.contains_key(*key))
    {
        return Err(IntentRejectionCode::MalformedArguments);
    }
    Ok(object)
}

fn nonempty_string<'a>(
    object: &'a Map<String, Value>,
    key: &str,
) -> Result<&'a str, IntentRejectionCode> {
    object
        .get(key)
        .ok_or(IntentRejectionCode::MalformedArguments)
        .and_then(nonempty_value_string)
}

fn nonempty_value_string(value: &Value) -> Result<&str, IntentRejectionCode> {
    value
        .as_str()
        .filter(|text| !text.trim().is_empty())
        .ok_or(IntentRejectionCode::MalformedArguments)
}

fn optional_string_or_null(
    object: &Map<String, Value>,
    key: &str,
) -> Result<(), IntentRejectionCode> {
    if let Some(value) = object.get(key)
        && !value.is_null()
    {
        nonempty_value_string(value)?;
    }
    Ok(())
}

fn unsigned(object: &Map<String, Value>, key: &str) -> Result<u64, IntentRejectionCode> {
    object
        .get(key)
        .and_then(Value::as_u64)
        .ok_or(IntentRejectionCode::MalformedArguments)
}

fn optional_array<'a>(
    object: &'a Map<String, Value>,
    key: &str,
) -> Result<&'a [Value], IntentRejectionCode> {
    object.get(key).map_or(Ok(&[][..]), |value| {
        value
            .as_array()
            .map(Vec::as_slice)
            .ok_or(IntentRejectionCode::MalformedArguments)
    })
}

fn validate_format(object: &Map<String, Value>) -> Result<(), IntentRejectionCode> {
    match object.get("format") {
        None | Some(Value::Null) => Ok(()),
        Some(Value::String(format)) if matches!(format.as_str(), "summary" | "json") => Ok(()),
        Some(Value::String(_)) => Err(IntentRejectionCode::UnknownDiscriminator),
        Some(_) => Err(IntentRejectionCode::MalformedArguments),
    }
}

fn canonical_path(path: &str) -> Result<Path, IntentRejectionCode> {
    Path::normalize(path).ok_or(IntentRejectionCode::MalformedArguments)
}

fn lower_parsed_intent(intent: ParsedIntent, before: &LifecycleOracle) -> IntentLowering {
    let branch = intent.branches[0];
    let lowered = match branch {
        IntentBranch::CoordinatorCreate => {
            lower_create(branch, intent.administrative.as_ref(), before)
        }
        IntentBranch::CoordinatorEditDocumentInsert
        | IntentBranch::CoordinatorEditDocumentReplace
        | IntentBranch::CoordinatorEditDocumentMove
        | IntentBranch::CoordinatorEditDocumentArchive
        | IntentBranch::CoordinatorEditDocumentRestore
        | IntentBranch::CoordinatorEditDependencyAdd
        | IntentBranch::CoordinatorEditDependencyRemove => {
            if before.state == LifecycleState::Published {
                rejected_intent(IntentRejectionCode::CoordinationRejected)
            } else {
                IntentLowering::Action(McpSemanticAction::Edit {
                    branches: intent.branches,
                })
            }
        }
        IntentBranch::CoordinatorStart => {
            let lifecycle = if before.project_origin == Some(ProjectOrigin::Imported) {
                LifecycleAction::start_imported_candidate()
            } else {
                LifecycleAction::start_fresh()
            };
            if before.state == LifecycleState::NotStarted && intent.path == Some(Path::Project) {
                mutate_intent(branch, MutationEffect::Lifecycle(lifecycle))
            } else if before.state == LifecycleState::Published
                && intent.path == Some(Path::Project)
            {
                mutate_intent(
                    branch,
                    MutationEffect::Lifecycle(LifecycleAction::start_fresh()),
                )
            } else if intent.path == Some(Path::Project) {
                rejected_lifecycle_intent(IntentRejectionCode::CoordinationRejected, lifecycle)
            } else {
                rejected_intent(IntentRejectionCode::CoordinationRejected)
            }
        }
        IntentBranch::CoordinatorNext => lower_next(branch, intent.path, before),
        IntentBranch::CoordinatorPrompt => {
            lower_prompt(branch, intent.path, before, Role::Coordinator)
        }
        IntentBranch::CoordinatorVerify => {
            lower_verify(branch, intent.path, intent.generation, before, None)
        }
        IntentBranch::CoordinatorSubmitBlocked
        | IntentBranch::CoordinatorSubmitReturned
        | IntentBranch::CoordinatorSubmitCompleted
        | IntentBranch::CoordinatorSubmitAccepted => {
            lower_submit(branch, intent.path, intent.generation, before)
        }
        IntentBranch::CoordinatorGeneratePreview => {
            if generation_is_available(before, intent.path) {
                inspect_intent(branch)
            } else {
                rejected_intent(IntentRejectionCode::CoordinationRejected)
            }
        }
        IntentBranch::CoordinatorGenerateApply => {
            if generation_is_available(before, intent.path) {
                mutate_intent(branch, MutationEffect::None)
            } else {
                rejected_intent(IntentRejectionCode::CoordinationRejected)
            }
        }
        IntentBranch::CoordinatorPublishDocumentRevision
        | IntentBranch::CoordinatorPublishPlanningSnapshot => {
            if before.state != LifecycleState::Published {
                mutate_intent(branch, MutationEffect::None)
            } else {
                rejected_intent(IntentRejectionCode::CoordinationRejected)
            }
        }
        IntentBranch::CoordinatorPublishPreparePush
        | IntentBranch::CoordinatorPublishPrepareFsck => {
            if before.publication_is_authorized() {
                mutate_intent(branch, MutationEffect::None)
            } else {
                rejected_intent(IntentRejectionCode::CoordinationRejected)
            }
        }
        IntentBranch::CoordinatorPublishAttestationPush
        | IntentBranch::CoordinatorPublishAttestationFsck => {
            if before.publication_is_authorized() {
                mutate_intent(
                    branch,
                    MutationEffect::Lifecycle(LifecycleAction::attest_publication()),
                )
            } else {
                rejected_intent(IntentRejectionCode::CoordinationRejected)
            }
        }
        IntentBranch::WorkerPrompt => lower_prompt(branch, intent.path, before, Role::Worker),
        IntentBranch::WorkerVerify => lower_verify(
            branch,
            intent.path,
            intent.generation,
            before,
            Some(Role::Worker),
        ),
        IntentBranch::ReviewerPrompt => lower_prompt(branch, intent.path, before, Role::Reviewer),
        IntentBranch::ReviewerVerify => lower_verify(
            branch,
            intent.path,
            intent.generation,
            before,
            Some(Role::Reviewer),
        ),
        IntentBranch::AdminCorrectReturnAssignment
        | IntentBranch::AdminCorrectReleaseReservation => {
            lower_admin_return(branch, intent.path, intent.generation, before)
        }
        IntentBranch::AdminCorrectReopenAccepted => lower_admin_reopen(branch, intent.path, before),
        IntentBranch::AdminCorrectResolveFinding => {
            lower_admin_finding(branch, intent.path, intent.generation, before)
        }
        IntentBranch::AdminImport => lower_import(branch, intent.administrative.as_ref(), before),
        IntentBranch::AdminPurge => lower_purge(branch, intent.administrative.as_ref(), before),
    };
    lowered.with_rejection_branch(branch)
}

fn lower_create(
    branch: IntentBranch,
    parsed: Option<&ParsedAdministrativeIntent>,
    before: &LifecycleOracle,
) -> IntentLowering {
    let Some(ParsedAdministrativeIntent::Create {
        parent,
        expected_cursor,
    }) = parsed
    else {
        return rejected_intent(IntentRejectionCode::MalformedArguments);
    };
    if *expected_cursor != before.virtual_allocation_cursor() {
        return rejected_intent(IntentRejectionCode::StaleGeneration);
    }
    let Some((kind, path)) = before.next_create_target(*parent) else {
        return rejected_intent(IntentRejectionCode::CoordinationRejected);
    };
    let Some(resulting_cursor) = expected_cursor.checked_add(1) else {
        return rejected_intent(IntentRejectionCode::CoordinationRejected);
    };
    mutate_intent(
        branch,
        MutationEffect::Create(CreateEffect {
            kind,
            path,
            expected_cursor: *expected_cursor,
            resulting_cursor,
        }),
    )
}

fn lower_import(
    branch: IntentBranch,
    parsed: Option<&ParsedAdministrativeIntent>,
    before: &LifecycleOracle,
) -> IntentLowering {
    let Some(ParsedAdministrativeIntent::Import {
        project_folder,
        project_path,
        expected_cursor,
    }) = parsed
    else {
        return rejected_intent(IntentRejectionCode::MalformedArguments);
    };
    if before.state != LifecycleState::NotStarted || before.project_origin.is_some() {
        return rejected_intent(IntentRejectionCode::CoordinationRejected);
    }
    if *expected_cursor != before.virtual_allocation_cursor() {
        return rejected_intent(IntentRejectionCode::StaleGeneration);
    }
    let Some(resulting_cursor) = expected_cursor.checked_add(1) else {
        return rejected_intent(IntentRejectionCode::CoordinationRejected);
    };
    let Some(authority) = before.import_authority.as_ref() else {
        return rejected_intent(IntentRejectionCode::CoordinationRejected);
    };
    if authority.project_folder != *project_folder || authority.project_path != *project_path {
        return rejected_intent(IntentRejectionCode::CoordinationRejected);
    }
    mutate_intent(
        branch,
        MutationEffect::Import(ImportEffect {
            project_path: *project_path,
            expected_cursor: *expected_cursor,
            resulting_cursor,
            packet_digest: authority.packet_digest.clone(),
            document_count: authority.document_count,
            retired_allocation_count: authority.retired_allocation_count,
        }),
    )
}

fn lower_purge(
    branch: IntentBranch,
    parsed: Option<&ParsedAdministrativeIntent>,
    before: &LifecycleOracle,
) -> IntentLowering {
    let Some(ParsedAdministrativeIntent::Purge {
        project_path,
        confirmation,
    }) = parsed
    else {
        return rejected_intent(IntentRejectionCode::MalformedArguments);
    };
    let Some(cursor) = before.allocation_cursor else {
        return rejected_intent(IntentRejectionCode::CoordinationRejected);
    };
    if !before.allocated_paths.contains(project_path) {
        return rejected_intent(IntentRejectionCode::CoordinationRejected);
    }
    let effect = confirmation.as_ref().map_or(
        PurgeEffect::Preview {
            project_path: *project_path,
            cursor,
        },
        |confirmation| PurgeEffect::Execute {
            project_path: *project_path,
            cursor,
            confirmation: confirmation.clone(),
        },
    );
    mutate_intent(branch, MutationEffect::Purge(effect))
}

fn lower_next(
    branch: IntentBranch,
    path: Option<Path>,
    before: &LifecycleOracle,
) -> IntentLowering {
    if path != Some(Path::Project) {
        return rejected_intent(IntentRejectionCode::CoordinationRejected);
    }
    let Some(current) = before.current_action() else {
        return rejected_intent(IntentRejectionCode::CoordinationRejected);
    };
    if before.assignment_completed {
        return rejected_intent(IntentRejectionCode::CoordinationRejected);
    }
    let lifecycle = match before.reservation {
        ReservationState::Available | ReservationState::Reserved => {
            LifecycleAction::reserve(current)
        }
        ReservationState::Returned => LifecycleAction::reseed(current),
        ReservationState::None => {
            return rejected_intent(IntentRejectionCode::CoordinationRejected);
        }
    };
    mutate_intent(branch, MutationEffect::Lifecycle(lifecycle))
}

fn lower_prompt(
    branch: IntentBranch,
    path: Option<Path>,
    before: &LifecycleOracle,
    role: Role,
) -> IntentLowering {
    let Some(current) = before.current_action() else {
        return rejected_intent(IntentRejectionCode::CoordinationRejected);
    };
    if current.role != role || Some(current.path) != path {
        if branch == IntentBranch::CoordinatorPrompt
            && path == Some(Path::Project)
            && current.role != Role::Coordinator
            && before.reservation == ReservationState::Reserved
        {
            return rejected_intent(IntentRejectionCode::AuthorizationDenied);
        }
        return rejected_intent(IntentRejectionCode::CoordinationRejected);
    }
    if before.reservation == ReservationState::Returned {
        return rejected_intent(IntentRejectionCode::CoordinationRejected);
    }
    if before.reservation != ReservationState::Reserved {
        return rejected_intent(IntentRejectionCode::AuthorizationDenied);
    }
    inspect_intent(branch)
}

fn lower_verify(
    branch: IntentBranch,
    path: Option<Path>,
    generation: Option<u64>,
    before: &LifecycleOracle,
    role: Option<Role>,
) -> IntentLowering {
    let Some(current) = before.current_action() else {
        return rejected_intent(IntentRejectionCode::CoordinationRejected);
    };
    if generation != Some(current.generation) {
        return rejected_intent(IntentRejectionCode::StaleGeneration);
    }
    if Some(current.path) != path || role.is_some_and(|role| role != current.role) {
        return rejected_intent(IntentRejectionCode::CoordinationRejected);
    }
    if before.reservation != ReservationState::Reserved {
        return rejected_intent(IntentRejectionCode::AuthorizationDenied);
    }
    inspect_intent(branch)
}

fn lower_submit(
    branch: IntentBranch,
    path: Option<Path>,
    generation: Option<u64>,
    before: &LifecycleOracle,
) -> IntentLowering {
    let Some(current) = before.current_action() else {
        return rejected_intent(IntentRejectionCode::CoordinationRejected);
    };
    let requested_lifecycle = match branch {
        IntentBranch::CoordinatorSubmitReturned => {
            Some(if current.kind == ActionKind::PlanningReview {
                LifecycleAction::request_correction(current.clone())
            } else {
                LifecycleAction::return_assignment(current.clone())
            })
        }
        IntentBranch::CoordinatorSubmitCompleted => Some(
            if matches!(current.kind, ActionKind::Implement | ActionKind::Correct) {
                LifecycleAction::complete(current.clone())
            } else {
                LifecycleAction::record_completion(current.clone())
            },
        ),
        IntentBranch::CoordinatorSubmitAccepted => match current.kind {
            ActionKind::Author => Some(LifecycleAction::complete(current.clone())),
            ActionKind::PlanningReview | ActionKind::TaskReview | ActionKind::HolisticReview => {
                Some(LifecycleAction::accept_review(current.clone()))
            }
            ActionKind::Implement | ActionKind::Correct => None,
        },
        IntentBranch::CoordinatorSubmitBlocked => None,
        _ => unreachable!("submit lowerer only receives submit branches"),
    };
    let reject = |code| {
        requested_lifecycle.clone().map_or_else(
            || rejected_intent(code),
            |action| rejected_lifecycle_intent(code, action),
        )
    };
    if generation != Some(current.generation) {
        return reject(IntentRejectionCode::StaleGeneration);
    }
    if Some(current.path) != path {
        return reject(IntentRejectionCode::CoordinationRejected);
    }
    if before.reservation != ReservationState::Reserved {
        return reject(IntentRejectionCode::AuthorizationDenied);
    }
    if branch == IntentBranch::CoordinatorSubmitAccepted
        && current.publication_assignment == Some(PublicationAssignment::AuthorizedPublication)
        && !before.publication_attested
    {
        return reject(IntentRejectionCode::CoordinationRejected);
    }
    match branch {
        IntentBranch::CoordinatorSubmitBlocked => mutate_intent(branch, MutationEffect::None),
        IntentBranch::CoordinatorSubmitReturned => {
            let lifecycle = if current.kind == ActionKind::PlanningReview {
                LifecycleAction::request_correction(current)
            } else {
                LifecycleAction::return_assignment(current)
            };
            mutate_intent(branch, MutationEffect::Lifecycle(lifecycle))
        }
        IntentBranch::CoordinatorSubmitCompleted => {
            let lifecycle = if matches!(current.kind, ActionKind::Implement | ActionKind::Correct) {
                LifecycleAction::complete(current)
            } else {
                LifecycleAction::record_completion(current)
            };
            mutate_intent(branch, MutationEffect::Lifecycle(lifecycle))
        }
        IntentBranch::CoordinatorSubmitAccepted => match current.kind {
            ActionKind::Author => mutate_intent(
                branch,
                MutationEffect::Lifecycle(LifecycleAction::complete(current)),
            ),
            ActionKind::PlanningReview | ActionKind::TaskReview | ActionKind::HolisticReview => {
                mutate_intent(
                    branch,
                    MutationEffect::Lifecycle(LifecycleAction::accept_review(current)),
                )
            }
            ActionKind::Implement | ActionKind::Correct => {
                rejected_intent(IntentRejectionCode::CoordinationRejected)
            }
        },
        _ => unreachable!("submit lowerer only receives submit branches"),
    }
}

fn generation_is_available(before: &LifecycleOracle, path: Option<Path>) -> bool {
    path == Some(Path::Project)
        && !matches!(
            before.state,
            LifecycleState::NotStarted | LifecycleState::Published
        )
}

fn lower_admin_return(
    branch: IntentBranch,
    path: Option<Path>,
    generation: Option<u64>,
    before: &LifecycleOracle,
) -> IntentLowering {
    let Some(current) = before.current_action() else {
        return rejected_intent(IntentRejectionCode::CoordinationRejected);
    };
    if generation != Some(current.generation) {
        return rejected_intent(IntentRejectionCode::StaleGeneration);
    }
    if Some(current.path) != path {
        return rejected_intent(IntentRejectionCode::CoordinationRejected);
    }
    if before.reservation != ReservationState::Reserved {
        return rejected_intent(IntentRejectionCode::AuthorizationDenied);
    }
    mutate_intent(
        branch,
        MutationEffect::Lifecycle(LifecycleAction::return_assignment(current)),
    )
}

fn lower_admin_reopen(
    branch: IntentBranch,
    path: Option<Path>,
    before: &LifecycleOracle,
) -> IntentLowering {
    let Some(path) = path else {
        return rejected_intent(IntentRejectionCode::CoordinationRejected);
    };
    let lifecycle = LifecycleAction::invalidate_from(path);
    let allowed = match path {
        Path::TaskOne => before.planning_is_accepted(),
        Path::TaskTwo => {
            before.planning_is_accepted() && before.task_one == TaskProgress::ReviewAccepted
        }
        Path::Project | Path::Initiative | Path::Sequence | Path::Cycle => false,
    };
    if allowed {
        mutate_intent(branch, MutationEffect::Lifecycle(lifecycle))
    } else {
        rejected_lifecycle_intent(IntentRejectionCode::CoordinationRejected, lifecycle)
    }
}

fn lower_admin_finding(
    branch: IntentBranch,
    path: Option<Path>,
    generation: Option<u64>,
    before: &LifecycleOracle,
) -> IntentLowering {
    let Some(current) = before.current_action() else {
        return rejected_intent(IntentRejectionCode::CoordinationRejected);
    };
    if generation != Some(current.generation) {
        return rejected_intent(IntentRejectionCode::StaleGeneration);
    }
    if Some(current.path) != path
        || current.role != Role::Reviewer
        || before.reservation != ReservationState::Reserved
    {
        return rejected_intent(IntentRejectionCode::CoordinationRejected);
    }
    mutate_intent(
        branch,
        MutationEffect::Lifecycle(LifecycleAction::request_correction(current)),
    )
}

fn inspect_intent(branch: IntentBranch) -> IntentLowering {
    IntentLowering::Action(McpSemanticAction::Inspect { branch })
}

fn mutate_intent(branch: IntentBranch, effect: MutationEffect) -> IntentLowering {
    IntentLowering::Action(McpSemanticAction::Mutate { branch, effect })
}

const fn rejected_intent(code: IntentRejectionCode) -> IntentLowering {
    IntentLowering::Rejected(IntentRejection {
        code,
        branch: None,
        requested_lifecycle_action: None,
    })
}

const fn rejected_lifecycle_intent(
    code: IntentRejectionCode,
    requested_lifecycle_action: LifecycleAction,
) -> IntentLowering {
    IntentLowering::Rejected(IntentRejection {
        code,
        branch: None,
        requested_lifecycle_action: Some(requested_lifecycle_action),
    })
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct FixtureWorkspace(String);

impl FixtureWorkspace {
    fn new(workspace: impl Into<String>) -> Self {
        let workspace = workspace.into();
        assert!(
            !workspace.trim().is_empty(),
            "fixture workspace must be nonempty"
        );
        Self(workspace)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FixtureRequestAuthority<'a> {
    Unavailable,
    CanonicalWorkspace(&'a str),
    GeneratedWrongAssignmentKey(&'a str),
    GeneratedStaleGeneration(&'a str),
    GeneratedWrongWorkspace(&'a str),
    TestOwned,
}

impl<'a> FixtureRequestAuthority<'a> {
    fn assignment_workspace(self) -> Option<&'a str> {
        match self {
            Self::CanonicalWorkspace(workspace)
            | Self::GeneratedWrongAssignmentKey(workspace)
            | Self::GeneratedStaleGeneration(workspace)
            | Self::GeneratedWrongWorkspace(workspace) => Some(workspace),
            Self::Unavailable | Self::TestOwned => None,
        }
    }

    fn permits(self, workspace: &FixtureWorkspace) -> bool {
        match self {
            Self::Unavailable => false,
            Self::CanonicalWorkspace(candidate)
            | Self::GeneratedWrongAssignmentKey(candidate)
            | Self::GeneratedStaleGeneration(candidate)
            | Self::GeneratedWrongWorkspace(candidate) => candidate == workspace.0,
            Self::TestOwned => true,
        }
    }

    const fn generated_rejection(self) -> Option<StableErrorCode> {
        match self {
            Self::GeneratedWrongAssignmentKey(_) => Some(StableErrorCode::CoordinationRejected),
            Self::GeneratedStaleGeneration(_) => Some(StableErrorCode::StaleGeneration),
            Self::GeneratedWrongWorkspace(_) => Some(StableErrorCode::AuthorizationDenied),
            Self::Unavailable | Self::CanonicalWorkspace(_) | Self::TestOwned => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum NormalizedAssignmentKind {
    Author,
    PlanningReview,
    Implement,
    Correct,
    TaskReview,
    HolisticReview,
    InitiativeSprawlReview,
    SemverClassification,
    GeneratedPlanningSnapshot,
    AuthorizedPublication,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct AssignmentLedgerKey {
    workspace: FixtureWorkspace,
    path: Path,
    action: NormalizedAssignmentKind,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct AssignmentLedger {
    allocations: BTreeMap<AssignmentLedgerKey, u64>,
}

impl AssignmentLedger {
    fn allocate_new(&mut self, key: AssignmentLedgerKey) -> u64 {
        let generation = self
            .allocations
            .get(&key)
            .copied()
            .unwrap_or(0)
            .checked_add(1)
            .expect("fixture assignment generation overflow");
        self.allocations.insert(key, generation);
        generation
    }

    fn generation(&self, key: &AssignmentLedgerKey) -> Option<u64> {
        self.allocations.get(key).copied()
    }

    fn len(&self) -> usize {
        self.allocations.len()
    }

    fn diagnostic_value(&self) -> Value {
        Value::Array(
            self.allocations
                .iter()
                .map(|(key, generation)| {
                    json!({
                        "workspace": key.workspace.0,
                        "path": key.path.normalized(),
                        "action": normalized_assignment_kind_label(key.action),
                        "generation": generation,
                    })
                })
                .collect(),
        )
    }
}

const fn normalized_assignment_kind_label(kind: NormalizedAssignmentKind) -> &'static str {
    match kind {
        NormalizedAssignmentKind::Author => "author",
        NormalizedAssignmentKind::PlanningReview => "planning_review",
        NormalizedAssignmentKind::Implement => "implement",
        NormalizedAssignmentKind::Correct => "correct",
        NormalizedAssignmentKind::TaskReview => "task_review",
        NormalizedAssignmentKind::HolisticReview => "holistic_review",
        NormalizedAssignmentKind::InitiativeSprawlReview => "initiative_sprawl_review",
        NormalizedAssignmentKind::SemverClassification => "semver_classification",
        NormalizedAssignmentKind::GeneratedPlanningSnapshot => "generated_planning_snapshot",
        NormalizedAssignmentKind::AuthorizedPublication => "authorized_publication",
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EligibleAction {
    workspace: FixtureWorkspace,
    role: Role,
    kind: ActionKind,
    path: Path,
    generation: u64,
    state: WorkState,
    publication_assignment: Option<PublicationAssignment>,
}

impl EligibleAction {
    pub(crate) fn role(&self) -> Role {
        self.role
    }

    pub(crate) fn kind(&self) -> ActionKind {
        self.kind
    }

    pub(crate) fn path(&self) -> Path {
        self.path
    }

    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    pub(crate) fn state(&self) -> WorkState {
        self.state
    }

    pub(crate) fn publication_assignment(&self) -> Option<PublicationAssignment> {
        self.publication_assignment
    }

    pub(crate) fn stale(mut self) -> Self {
        self.generation = self.generation.saturating_sub(1);
        self
    }

    fn with_state(mut self, state: WorkState) -> Self {
        self.state = state;
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TaskObservation {
    implementation_accepted: bool,
    review_accepted: bool,
}

impl TaskObservation {
    pub(crate) fn implementation_accepted(self) -> bool {
        self.implementation_accepted
    }

    pub(crate) fn review_accepted(self) -> bool {
        self.review_accepted
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PublicObservation {
    stage: OracleStage,
    lifecycle_revision: u64,
    eligible_action: Option<EligibleAction>,
    generated_one_task_prefix: bool,
    task_one: TaskObservation,
    task_two: TaskObservation,
    task_two_readiness: TaskReadiness,
    reservation: ReservationState,
    wire_reservation_active: Option<bool>,
    invalidation: Invalidation,
    cursor_effect: CursorEffect,
    last_error: Option<StableErrorCode>,
    publication_attested: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PublicActionWireKey {
    role: &'static str,
    action: &'static str,
    stage: &'static str,
    path: &'static str,
    generation: u64,
}

impl PublicActionWireKey {
    pub(crate) const fn role(&self) -> &'static str {
        self.role
    }

    pub(crate) const fn action(&self) -> &'static str {
        self.action
    }

    pub(crate) const fn stage(&self) -> &'static str {
        self.stage
    }

    pub(crate) const fn path(&self) -> &'static str {
        self.path
    }

    pub(crate) const fn generation(&self) -> u64 {
        self.generation
    }

    pub(crate) fn value(&self) -> Value {
        json!({
            "role": self.role,
            "action": self.action,
            "stage": self.stage,
            "path": self.path,
            "generation": self.generation,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PublicActionWireExpectation {
    key: PublicActionWireKey,
    state: &'static str,
    dependencies: Vec<String>,
    reservation_active: Option<bool>,
    assignment_workspace: Option<String>,
}

impl PublicActionWireExpectation {
    pub(crate) const fn key(&self) -> &PublicActionWireKey {
        &self.key
    }

    pub(crate) fn value(&self) -> Value {
        let mut value = self.key.value();
        value["state"] = json!(self.state);
        value["dependencies"] = json!(self.dependencies);
        value["reservation_active"] = self.reservation_active.map_or(Value::Null, Value::from);
        if let Some(workspace) = self.assignment_workspace.as_ref() {
            value["assignment_workspace"] = json!(workspace);
        }
        value
    }

    pub(crate) const fn state(&self) -> &'static str {
        self.state
    }

    pub(crate) fn dependencies(&self) -> &[String] {
        &self.dependencies
    }

    pub(crate) fn assignment_workspace(&self) -> Option<&str> {
        self.assignment_workspace.as_deref()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PublicReadbackWireExpectation {
    lifecycle_stage: Option<&'static str>,
    action: Option<PublicActionWireExpectation>,
    selectable_action_states: &'static [&'static str],
    action_scope_exclusive: bool,
    last_error: Option<&'static str>,
    invalidated_paths: Vec<&'static str>,
    cursor_before: Option<u64>,
    cursor_after: Option<u64>,
    workspace: Option<WorkspaceReadbackWireExpectation>,
    workspace_result_pointer: Option<&'static str>,
    cursor_before_result_pointer: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WorkspaceReadbackWireExpectation {
    registered: bool,
    cursor: Option<u64>,
    project_paths: Vec<&'static str>,
}

impl PublicReadbackWireExpectation {
    pub(crate) const fn action(&self) -> Option<&PublicActionWireExpectation> {
        self.action.as_ref()
    }

    pub(crate) const fn workspace(&self) -> Option<&WorkspaceReadbackWireExpectation> {
        self.workspace.as_ref()
    }

    pub(crate) const fn workspace_result_pointer(&self) -> Option<&'static str> {
        self.workspace_result_pointer
    }

    pub(crate) const fn cursor_before_result_pointer(&self) -> Option<&'static str> {
        self.cursor_before_result_pointer
    }

    pub(crate) fn canonical_workspace_value(
        &self,
        workspace_key: Option<&str>,
        result_workspace_key: Option<&str>,
    ) -> Value {
        let is_expected_canonical = self
            .workspace
            .as_ref()
            .is_some_and(|workspace| workspace.value()["workspace_key"] == "<canonical-workspace>");
        let matches_result =
            result_workspace_key.is_none_or(|result| Some(result) == workspace_key);
        if is_expected_canonical
            && workspace_key.is_some_and(canonical_workspace_key)
            && matches_result
        {
            json!("<canonical-workspace>")
        } else {
            workspace_key.map_or(Value::Null, Value::from)
        }
    }

    pub(crate) fn action_row_is_selectable(&self, raw_state: Option<&str>) -> bool {
        raw_state.is_some_and(|state| self.selectable_action_states.contains(&state))
    }

    pub(crate) const fn action_scope_exclusive(&self) -> bool {
        self.action_scope_exclusive
    }

    pub(crate) fn value(&self) -> Value {
        json!({
            "lifecycle_stage": self.lifecycle_stage,
            "selected_action": self.action.as_ref().map(PublicActionWireExpectation::value),
            "last_error": self.last_error,
            "invalidated_paths": self.invalidated_paths,
            "cursor_before": self.cursor_before,
            "cursor_after": self.cursor_after,
            "workspace": self.workspace.as_ref().map(WorkspaceReadbackWireExpectation::value),
        })
    }

    pub(crate) fn comparison_value(&self) -> Value {
        let selected_action = self.action.as_ref().map(|action| {
            let mut value = action.key.value();
            value["state"] = json!(action.state);
            value
        });
        let mut comparable = json!({
            "public_readback_stage": self.lifecycle_stage,
            "eligible_action": selected_action,
            "eligible_dependencies": self.action.as_ref().map_or_else(|| json!([]), |action| json!(action.dependencies)),
            "reservation": self.action.as_ref().and_then(|action| action.reservation_active),
            "invalidated_paths": self.invalidated_paths,
            "cursor_before": self.cursor_before,
            "cursor_after": self.cursor_after,
            "last_error": self.last_error,
        });
        if let Some(workspace) = self
            .action
            .as_ref()
            .and_then(|action| action.assignment_workspace.as_ref())
        {
            comparable["assignment_workspace"] = json!(workspace);
        }
        if let Some(workspace) = self.workspace.as_ref() {
            comparable["workspace"] = workspace.value();
        }
        comparable
    }

    pub(crate) const fn unscoped() -> Self {
        Self {
            lifecycle_stage: None,
            action: None,
            selectable_action_states: &[],
            action_scope_exclusive: false,
            last_error: None,
            invalidated_paths: Vec::new(),
            cursor_before: None,
            cursor_after: None,
            workspace: None,
            workspace_result_pointer: None,
            cursor_before_result_pointer: None,
        }
    }
}

impl WorkspaceReadbackWireExpectation {
    pub(crate) fn value(&self) -> Value {
        json!({
            "registered": self.registered,
            "cursor": self.cursor,
            "workspace_key": "<canonical-workspace>",
            "project_paths": self.project_paths,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RawSuccessWireKind {
    Generic {
        path_key: Option<&'static str>,
        operation_key: Option<&'static str>,
        detail_key: Option<&'static str>,
        prompt: RawPromptWireShape,
    },
    Create,
    Import,
    Purge {
        cursor: u64,
        confirmation: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RawSuccessWireExpectation {
    expected: Value,
    kind: RawSuccessWireKind,
    selects_assignment: bool,
}

impl RawSuccessWireExpectation {
    pub(crate) fn expected(&self) -> &Value {
        &self.expected
    }

    pub(crate) const fn kind(&self) -> &RawSuccessWireKind {
        &self.kind
    }

    pub(crate) const fn selects_assignment(&self) -> bool {
        self.selects_assignment
    }

    pub(crate) fn canonical_success_workspace_value(
        &self,
        field: &str,
        workspace: Option<&str>,
    ) -> Value {
        if self.expected.get(field) == Some(&json!("<canonical-workspace>"))
            && workspace.is_some_and(canonical_workspace_key)
        {
            json!("<canonical-workspace>")
        } else {
            workspace.map_or(Value::Null, Value::from)
        }
    }

    pub(crate) fn create_workspace_values(
        &self,
        actor: Option<&str>,
        target: Option<&str>,
    ) -> (Value, Value) {
        let expects_same = self.expected["actor_workspace"] == "<same-canonical-workspace>"
            && self.expected["target_workspace"] == "<same-canonical-workspace>";
        if expects_same && actor == target && actor.is_some_and(canonical_workspace_key) {
            let normalized = json!("<same-canonical-workspace>");
            (normalized.clone(), normalized)
        } else {
            (
                actor.map_or(Value::Null, Value::from),
                target.map_or(Value::Null, Value::from),
            )
        }
    }

    pub(crate) fn purge_confirmation_value(
        &self,
        workspace: Option<&str>,
        incarnation: Option<&str>,
        confirmation: Option<&str>,
    ) -> Value {
        let RawSuccessWireKind::Purge {
            cursor,
            confirmation: bound_confirmation,
        } = &self.kind
        else {
            return confirmation.map_or(Value::Null, Value::from);
        };
        let expected_confirmation = bound_confirmation
            .as_deref()
            .map(str::to_owned)
            .or_else(|| Some(format!("purge:{}#{}@{}", workspace?, incarnation?, cursor)));
        if self.expected["confirmation"] == "<bound-confirmation>"
            && confirmation == expected_confirmation.as_deref()
        {
            json!("<bound-confirmation>")
        } else {
            confirmation.map_or(Value::Null, Value::from)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StableRejectionWireExpectation {
    expected: Value,
}

impl StableRejectionWireExpectation {
    pub(crate) fn expected(&self) -> &Value {
        &self.expected
    }

    pub(crate) fn canonical_actor_workspace_value(&self, observed: &mut Value) {
        if self.expected["actor_workspace"] == "<canonical-workspace>"
            && observed["actor_workspace"]
                .as_str()
                .is_some_and(canonical_workspace_key)
        {
            observed["actor_workspace"] = json!("<canonical-workspace>");
        }
    }
}

fn canonical_workspace_key(value: &str) -> bool {
    value.strip_prefix("repo-sha256:").is_some_and(|digest| {
        digest.len() == 64
            && digest
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReadbackRequirement {
    None,
    Exact,
    Administrative,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReadbackSource {
    None,
    Result,
    Captured,
    OptionalCapturedScope,
    OptionalCapturedWorkspace,
}

impl ReadbackSource {
    pub(crate) fn recognizes_optional_candidate(self, candidate: &Value) -> bool {
        match self {
            Self::OptionalCapturedScope => candidate
                .pointer("/structuredContent/scope/lifecycle_stage")
                .is_some(),
            Self::OptionalCapturedWorkspace => candidate
                .pointer("/structuredContent/workspace/registered")
                .is_some(),
            Self::None | Self::Result | Self::Captured => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LifecycleRequestOutcome {
    Untracked,
    Rejected {
        expectation: StableRejectionWireExpectation,
        readback: PublicReadbackWireExpectation,
        readback_source: ReadbackSource,
        receipts: Vec<&'static str>,
    },
    Accepted {
        raw_success: Option<RawSuccessWireExpectation>,
        successor: LifecycleOracle,
        readback: Box<PublicReadbackWireExpectation>,
        readback_requirement: ReadbackRequirement,
        readback_source: ReadbackSource,
        receipts: Vec<&'static str>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LifecycleRequestExpectation {
    before: LifecycleOracle,
    outcome: LifecycleRequestOutcome,
}

impl LifecycleRequestExpectation {
    pub(crate) const fn before(&self) -> &LifecycleOracle {
        &self.before
    }

    pub(crate) const fn outcome(&self) -> &LifecycleRequestOutcome {
        &self.outcome
    }

    pub(crate) fn bind_generated_preexecution_facts(
        &mut self,
        arguments: &Value,
        prior_public_state: Option<&Value>,
    ) {
        if arguments.get("outcome").and_then(Value::as_str) == Some("completed")
            && let LifecycleRequestOutcome::Accepted { readback, .. } = &mut self.outcome
            && let Some(expected) = readback.action.as_mut()
            && let Some(prior) = prior_public_state
                .and_then(|state| state.pointer("/structuredContent/scope/actions"))
                .and_then(Value::as_array)
                .and_then(|actions| {
                    actions.iter().find(|action| {
                        action.get("role").and_then(Value::as_str) == Some(expected.key.role)
                            && action.get("action").and_then(Value::as_str)
                                == Some(expected.key.action)
                            && action.get("stage").and_then(Value::as_str)
                                == Some(expected.key.stage)
                            && action.get("path").and_then(Value::as_str) == Some(expected.key.path)
                            && action.get("generation").and_then(Value::as_u64)
                                == Some(expected.key.generation)
                    })
                })
                .and_then(|action| action.get("dependencies"))
                .and_then(Value::as_array)
        {
            expected.dependencies = prior
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect();
        }
        let Some(generation) = arguments
            .pointer("/correction/generation")
            .and_then(Value::as_u64)
            .and_then(|generation| generation.checked_add(1))
        else {
            return;
        };
        if arguments
            .pointer("/correction/operation")
            .and_then(Value::as_str)
            != Some("reopen_accepted")
        {
            return;
        }
        let LifecycleRequestOutcome::Accepted {
            successor,
            readback,
            ..
        } = &mut self.outcome
        else {
            return;
        };
        successor.bind_current_generation_from_preexecution_fact(generation);
        if let Some(action) = readback.action.as_mut() {
            action.key.generation = generation;
        }
        readback.action_scope_exclusive = true;
        readback.invalidated_paths.clear();
    }
}

fn request_path(branch: IntentBranch, arguments: &Value) -> Value {
    if !branch.has_raw_result_path() {
        return Value::Null;
    }
    match branch {
        IntentBranch::CoordinatorPublishPreparePush
        | IntentBranch::CoordinatorPublishPrepareFsck
        | IntentBranch::CoordinatorPublishAttestationPush
        | IntentBranch::CoordinatorPublishAttestationFsck => arguments
            .pointer("/command/path")
            .cloned()
            .unwrap_or(Value::Null),
        _ => arguments.get("path").cloned().unwrap_or(Value::Null),
    }
}

fn expected_create_success(effect: &CreateEffect) -> RawSuccessWireExpectation {
    RawSuccessWireExpectation {
        expected: json!({
            "is_error": false,
            "field_count": 5,
            "kind": effect.kind.public_label(),
            "path": effect.path.normalized(),
            "workspace_cursor": effect.resulting_cursor,
            "actor_workspace": "<same-canonical-workspace>",
            "target_workspace": "<same-canonical-workspace>"
        }),
        kind: RawSuccessWireKind::Create,
        selects_assignment: false,
    }
}

fn expected_import_success(effect: &ImportEffect) -> RawSuccessWireExpectation {
    RawSuccessWireExpectation {
        expected: json!({
            "is_error": false,
            "field_count": 6,
            "workspace": "<canonical-workspace>",
            "project_path": effect.project_path.normalized(),
            "packet_digest": effect.packet_digest,
            "workspace_cursor": effect.resulting_cursor,
            "document_count": effect.document_count,
            "retired_allocation_count": effect.retired_allocation_count
        }),
        kind: RawSuccessWireKind::Import,
        selects_assignment: false,
    }
}

fn expected_purge_success(effect: &PurgeEffect) -> RawSuccessWireExpectation {
    RawSuccessWireExpectation {
        expected: json!({
            "is_error": false,
            "field_count": 6,
            "workspace": "<canonical-workspace>",
            "incarnation": "<nonempty>",
            "cursor": effect.cursor(),
            "project_paths": [effect.project_path().normalized()],
            "confirmation": "<bound-confirmation>",
            "purged": effect.purged()
        }),
        kind: RawSuccessWireKind::Purge {
            cursor: effect.cursor(),
            confirmation: effect.confirmation().map(str::to_owned),
        },
        selects_assignment: false,
    }
}

fn expected_raw_success(
    action: &McpSemanticAction,
    prior: &PublicObservation,
    arguments: &Value,
) -> RawSuccessWireExpectation {
    if let Some(effect) = action.mutation_effect() {
        match effect {
            MutationEffect::Create(effect) => return expected_create_success(effect),
            MutationEffect::Import(effect) => return expected_import_success(effect),
            MutationEffect::Purge(effect) => return expected_purge_success(effect),
            MutationEffect::None | MutationEffect::Lifecycle(_) => {}
        }
    }
    let branch = action.branch();
    let prompt = match branch.prompt_shape() {
        RawPromptWireShape::None => Value::Null,
        RawPromptWireShape::CoordinatorEnvelope | RawPromptWireShape::DirectEnvelope => prior
            .public_wire_expectation(None, false)
            .action()
            .map(|action| action.key().value())
            .unwrap_or(Value::Null),
    };
    RawSuccessWireExpectation {
        expected: json!({
            "is_error": false,
            "path": request_path(branch, arguments),
            "operation": branch.expected_operation(),
            "detail": branch.expected_submit_detail(),
            "prompt_assignment": prompt,
        }),
        kind: RawSuccessWireKind::Generic {
            path_key: branch.has_raw_result_path().then_some("path"),
            operation_key: branch.expected_operation().map(|_| "operation"),
            detail_key: branch.expected_submit_detail().map(|_| "detail"),
            prompt: branch.prompt_shape(),
        },
        selects_assignment: branch == IntentBranch::CoordinatorNext,
    }
}

fn expected_stable_rejection(
    rejection: StableRejection,
    normalized_arguments: &Value,
    oracle: &LifecycleOracle,
) -> StableRejectionWireExpectation {
    let code = rejection.code();
    let path = matches!(
        code,
        StableErrorCode::AuthorizationDenied | StableErrorCode::StaleGeneration
    )
    .then(|| normalized_arguments.get("path").cloned())
    .flatten()
    .unwrap_or(Value::Null);
    let expected_generation = (code == StableErrorCode::StaleGeneration)
        .then(|| {
            oracle
                .observation()
                .eligible_action()
                .map(|action| json!(action.generation()))
        })
        .flatten()
        .unwrap_or(Value::Null);
    let observed_generation = (code == StableErrorCode::StaleGeneration)
        .then(|| normalized_arguments.get("generation").cloned())
        .flatten()
        .unwrap_or(Value::Null);
    StableRejectionWireExpectation {
        expected: json!({
            "code": code.public_code(),
            "message": "<nonempty>",
            "retryable": rejection.retryable(),
            "path": path,
            "expected_generation": expected_generation,
            "observed_generation": observed_generation,
            "actor_workspace": if code == StableErrorCode::AuthorizationDenied { json!("<canonical-workspace>") } else { Value::Null },
            "target_workspace": null
        }),
    }
}

fn semantic_receipts(
    before: &LifecycleOracle,
    lowered: &IntentLowering,
    successful: bool,
) -> Vec<&'static str> {
    let mut receipts = Vec::new();
    match (lowered, successful) {
        (IntentLowering::Action(action), true) => {
            match action.branch() {
                IntentBranch::CoordinatorPrompt => receipts.push("coordinator-prompt"),
                IntentBranch::CoordinatorVerify => receipts.push("coordinator-verify"),
                IntentBranch::WorkerPrompt => receipts.push("worker-prompt"),
                IntentBranch::WorkerVerify => receipts.push("worker-verify"),
                IntentBranch::ReviewerPrompt => receipts.push("reviewer-prompt"),
                IntentBranch::ReviewerVerify => receipts.push("reviewer-verify"),
                IntentBranch::CoordinatorGeneratePreview
                | IntentBranch::CoordinatorGenerateApply => receipts.push("generation-eligible"),
                IntentBranch::CoordinatorPublishAttestationPush
                | IntentBranch::CoordinatorPublishAttestationFsck => {
                    receipts.push("publication-eligible");
                }
                IntentBranch::CoordinatorSubmitReturned => receipts.push("correction-return"),
                IntentBranch::AdminImport => receipts.push("administrative-import"),
                IntentBranch::AdminPurge => match action.mutation_effect() {
                    Some(MutationEffect::Purge(PurgeEffect::Preview { .. })) => {
                        receipts.push("administrative-purge-preview");
                    }
                    Some(MutationEffect::Purge(PurgeEffect::Execute { .. })) => {
                        receipts.push("administrative-purge-apply");
                    }
                    _ => {}
                },
                _ => {}
            }
            if let Some(lifecycle) = action.lifecycle_action() {
                match lifecycle {
                    LifecycleAction::StartImportedCandidate => {
                        receipts.push("imported-review-seed");
                    }
                    LifecycleAction::Complete(completed)
                        if matches!(
                            completed.kind(),
                            ActionKind::Implement | ActionKind::Correct
                        ) =>
                    {
                        receipts.push("immediate-task-review");
                    }
                    LifecycleAction::AcceptReview(review)
                        if review.kind() == ActionKind::TaskReview
                            && review.path() == Path::TaskOne =>
                    {
                        receipts.push("dependency-release-after-review");
                    }
                    LifecycleAction::AcceptReview(review)
                        if review.kind() == ActionKind::HolisticReview
                            && review.publication_assignment().is_none() =>
                    {
                        receipts.push("holistic-and-publication-gates");
                    }
                    LifecycleAction::Reserve(reserved) => {
                        if reserved.state() == WorkState::Reserved {
                            receipts.push("checked-out-same-key-retry-retained");
                        }
                        if before.lifecycle_revision == 2 && reserved.generation() == 1 {
                            receipts.push("generation-divergence-2-vs-1");
                        }
                        if before.lifecycle_revision == 7 && reserved.generation() == 1 {
                            receipts.push("generation-divergence-7-vs-1");
                        }
                        if reserved.state() == WorkState::Eligible
                            && reserved.path() == Path::Project
                            && reserved.kind() == ActionKind::Author
                            && reserved.generation() == 1
                        {
                            receipts.push("same-path-generation-one");
                        }
                    }
                    LifecycleAction::Reseed(returned)
                        if returned.state() == WorkState::Returned =>
                    {
                        receipts.push("returned-reseed-generation-advanced");
                    }
                    LifecycleAction::RequestCorrection(_) => {
                        receipts.push("request-correction");
                    }
                    _ => {}
                }
            }
        }
        (IntentLowering::Rejected(rejection), false) => match rejection.branch() {
            Some(IntentBranch::WorkerPrompt) => receipts.push("illegal-role-stage"),
            Some(IntentBranch::CoordinatorPrompt | IntentBranch::ReviewerPrompt) => {
                receipts.push("stale-prompt");
            }
            Some(IntentBranch::CoordinatorNext) => {
                receipts.push("dependency-release-after-review");
            }
            Some(
                IntentBranch::CoordinatorPublishPreparePush
                | IntentBranch::CoordinatorPublishPrepareFsck,
            ) => receipts.push("holistic-and-publication-gates"),
            _ => {}
        },
        _ => {}
    }
    receipts
}

impl PublicObservation {
    pub(crate) fn diagnostic_value(&self) -> Value {
        json!({
            "stage": oracle_stage_label(self.stage),
            "public_readback_stage": self.public_readback_stage(),
            "lifecycle_revision": self.lifecycle_revision,
            "eligible_action": self.eligible_action.as_ref().map(eligible_action_diagnostic),
            "eligible_dependencies": self
                .eligible_dependencies()
                .iter()
                .map(|path| path.normalized())
                .collect::<Vec<_>>(),
            "task_one": {
                "implementation_accepted": self.task_one.implementation_accepted,
                "review_accepted": self.task_one.review_accepted,
            },
            "task_two": {
                "implementation_accepted": self.task_two.implementation_accepted,
                "review_accepted": self.task_two.review_accepted,
            },
            "task_two_readiness": task_readiness_label(self.task_two_readiness),
            "reservation": reservation_state_label(self.reservation),
            "invalidated_paths": self
                .invalidation
                .paths()
                .iter()
                .map(|path| path.normalized())
                .collect::<Vec<_>>(),
            "cursor_effect": cursor_effect_label(self.cursor_effect),
            "last_error": self.last_error.map(|error| format!("{error:?}")),
        })
    }

    pub(crate) fn stage(&self) -> OracleStage {
        self.stage
    }

    pub(crate) fn lifecycle_revision(&self) -> u64 {
        self.lifecycle_revision
    }

    pub(crate) fn public_readback_stage(&self) -> &'static str {
        match self.stage {
            OracleStage::NotStarted => "not_started",
            OracleStage::AuthoredPlanning => "authored_planning",
            OracleStage::PlanningReview => "planning_review",
            OracleStage::Implementation | OracleStage::TaskReview => "implementation",
            OracleStage::HolisticReview => "holistic_cycle_review",
            OracleStage::PublicationEligible => match self
                .eligible_action
                .as_ref()
                .and_then(EligibleAction::publication_assignment)
            {
                Some(PublicationAssignment::InitiativeSprawlReview) => "initiative_sprawl_review",
                Some(PublicationAssignment::SemverClassification) => "semver_classification",
                Some(PublicationAssignment::GeneratedPlanningSnapshot) => {
                    "generated_planning_snapshot"
                }
                Some(PublicationAssignment::AuthorizedPublication) => "authorized_publication",
                None => "publication_eligible",
            },
            OracleStage::Published => "complete",
        }
    }

    pub(crate) fn public_wire_expectation(
        &self,
        assignment_workspace: Option<&str>,
        completed_assignment: bool,
    ) -> PublicReadbackWireExpectation {
        self.public_wire_expectation_with_reservation(
            assignment_workspace,
            completed_assignment,
            None,
        )
    }

    fn public_wire_expectation_with_reservation(
        &self,
        assignment_workspace: Option<&str>,
        completed_assignment: bool,
        reservation_active_override: Option<bool>,
    ) -> PublicReadbackWireExpectation {
        let action = self.eligible_action.as_ref().map(|action| {
            let (wire_action, wire_stage) = action_wire_identity(action);
            let state = if completed_assignment {
                "completed"
            } else {
                match action.state {
                    WorkState::Eligible => "pending",
                    WorkState::Reserved => "checked_out",
                    WorkState::Completed => "completed",
                    WorkState::Returned => "returned",
                }
            };
            let reservation_active = reservation_active_override.or_else(|| {
                if completed_assignment {
                    Some(false)
                } else {
                    self.wire_reservation_active.or(match action.state {
                        WorkState::Eligible => None,
                        WorkState::Reserved => Some(true),
                        WorkState::Completed => Some(false),
                        WorkState::Returned => Some(false),
                    })
                }
            });
            let assignment_workspace = matches!(
                action.state,
                WorkState::Reserved | WorkState::Completed | WorkState::Returned
            )
            .then(|| assignment_workspace.map(str::to_owned))
            .flatten();
            PublicActionWireExpectation {
                key: PublicActionWireKey {
                    role: role_wire_label(action.role),
                    action: wire_action,
                    stage: wire_stage,
                    path: action.path.normalized(),
                    generation: action.generation,
                },
                state,
                dependencies: self
                    .eligible_dependencies()
                    .iter()
                    .map(|path| path.normalized())
                    .map(str::to_owned)
                    .collect(),
                reservation_active,
                assignment_workspace,
            }
        });
        PublicReadbackWireExpectation {
            lifecycle_stage: Some(self.public_readback_stage()),
            action,
            selectable_action_states: &["pending", "checked_out", "completed", "returned"],
            action_scope_exclusive: false,
            last_error: self.last_error.map(StableErrorCode::public_code),
            invalidated_paths: self
                .invalidation
                .paths()
                .iter()
                .map(|path| path.normalized())
                .collect(),
            cursor_before: None,
            cursor_after: None,
            workspace: None,
            workspace_result_pointer: None,
            cursor_before_result_pointer: None,
        }
    }

    pub(crate) fn eligible_action(&self) -> Option<&EligibleAction> {
        self.eligible_action.as_ref()
    }

    pub(crate) fn eligible_dependencies(&self) -> &'static [Path] {
        match self.eligible_action.as_ref().map(|action| {
            (
                action.path(),
                action.kind(),
                action.publication_assignment(),
            )
        }) {
            Some((Path::TaskTwo, ActionKind::Implement | ActionKind::Correct, _)) => {
                &[Path::TaskOne]
            }
            Some((Path::Cycle, ActionKind::HolisticReview, _))
                if self.generated_one_task_prefix =>
            {
                &[Path::TaskOne]
            }
            Some((Path::Cycle, ActionKind::HolisticReview, _)) => &[Path::TaskOne, Path::TaskTwo],
            Some((Path::Initiative, ActionKind::HolisticReview, _)) => &[Path::Cycle],
            Some((Path::Initiative, ActionKind::Author, _)) => &[Path::Initiative],
            Some((
                Path::Project,
                ActionKind::Author,
                Some(
                    PublicationAssignment::GeneratedPlanningSnapshot
                    | PublicationAssignment::AuthorizedPublication,
                ),
            )) => &[Path::TaskOne, Path::TaskTwo],
            _ => &[],
        }
    }

    pub(crate) fn task_one(&self) -> TaskObservation {
        self.task_one
    }

    pub(crate) fn task_two(&self) -> TaskObservation {
        self.task_two
    }

    pub(crate) fn task_two_readiness(&self) -> TaskReadiness {
        self.task_two_readiness
    }

    pub(crate) fn reservation(&self) -> ReservationState {
        self.reservation
    }

    pub(crate) fn invalidated_paths(&self) -> &[Path] {
        self.invalidation.paths()
    }

    pub(crate) fn cursor_effect(&self) -> CursorEffect {
        self.cursor_effect
    }

    pub(crate) fn last_error(&self) -> Option<StableErrorCode> {
        self.last_error
    }

    pub(crate) fn is_terminal(&self) -> bool {
        self.stage == OracleStage::Published
    }

    pub(crate) fn publication_attested(&self) -> bool {
        self.publication_attested
    }

    pub(crate) fn mutated(mut self, mutation: FixtureMutation) -> Self {
        match mutation {
            FixtureMutation::Stage => self.stage = OracleStage::NotStarted,
            FixtureMutation::LifecycleRevision => {
                self.lifecycle_revision = self.lifecycle_revision.saturating_add(1);
            }
            FixtureMutation::AssignmentGeneration => {
                if let Some(action) = self.eligible_action.as_mut() {
                    action.generation = action.generation.saturating_add(1);
                }
            }
            FixtureMutation::Action => {
                self.eligible_action = Some(EligibleAction {
                    workspace: FixtureWorkspace::new("fixture-workspace/mutation"),
                    role: Role::Coordinator,
                    kind: ActionKind::Author,
                    path: Path::Project,
                    generation: self.lifecycle_revision,
                    state: WorkState::Eligible,
                    publication_assignment: None,
                });
            }
            FixtureMutation::TaskOneImplementation => {
                self.task_one.implementation_accepted = !self.task_one.implementation_accepted;
            }
            FixtureMutation::TaskOneReview => {
                self.task_one.review_accepted = !self.task_one.review_accepted;
            }
            FixtureMutation::TaskTwoImplementation => {
                self.task_two.implementation_accepted = !self.task_two.implementation_accepted;
            }
            FixtureMutation::TaskTwoReview => {
                self.task_two.review_accepted = !self.task_two.review_accepted;
            }
            FixtureMutation::DependencyReadiness => {
                self.task_two_readiness = match self.task_two_readiness {
                    TaskReadiness::Blocked => TaskReadiness::Ready,
                    TaskReadiness::Ready | TaskReadiness::Accepted => TaskReadiness::Blocked,
                };
            }
            FixtureMutation::Reservation => {
                self.reservation = match self.reservation {
                    ReservationState::Reserved => ReservationState::Returned,
                    ReservationState::None
                    | ReservationState::Available
                    | ReservationState::Returned => ReservationState::Reserved,
                };
            }
            FixtureMutation::Invalidation => {
                self.invalidation = match self.invalidation {
                    Invalidation::None => Invalidation::TaskTwo,
                    Invalidation::TaskOne
                    | Invalidation::TaskTwo
                    | Invalidation::TaskOneAndDependent => Invalidation::None,
                };
            }
            FixtureMutation::StableError => {
                self.last_error = match self.last_error {
                    None => Some(StableErrorCode::CoordinationRejected),
                    Some(_) => None,
                };
            }
            FixtureMutation::CursorEffect => {
                self.cursor_effect = match self.cursor_effect {
                    CursorEffect::Unchanged => CursorEffect::AdvancedOnce,
                    CursorEffect::AdvancedOnce => CursorEffect::Unchanged,
                };
            }
            FixtureMutation::PublicationAttestation => {
                self.publication_attested = !self.publication_attested;
            }
        }
        self
    }
}

const fn role_wire_label(role: Role) -> &'static str {
    match role {
        Role::Coordinator => "coordinator",
        Role::Worker => "worker",
        Role::Reviewer => "reviewer",
    }
}

fn eligible_action_diagnostic(action: &EligibleAction) -> Value {
    json!({
        "role": role_wire_label(action.role),
        "kind": action.publication_assignment.map_or_else(
            || action_kind_diagnostic_label(action.kind),
            publication_assignment_diagnostic_label,
        ),
        "path": action.path.normalized(),
        "generation": action.generation,
        "state": work_state_diagnostic_label(action.state),
    })
}

const fn action_kind_diagnostic_label(kind: ActionKind) -> &'static str {
    match kind {
        ActionKind::Author => "author",
        ActionKind::PlanningReview => "planning_review",
        ActionKind::Implement => "implement",
        ActionKind::TaskReview => "task_review",
        ActionKind::Correct => "correct",
        ActionKind::HolisticReview => "holistic_review",
    }
}

const fn publication_assignment_diagnostic_label(
    assignment: PublicationAssignment,
) -> &'static str {
    match assignment {
        PublicationAssignment::InitiativeSprawlReview => "initiative_sprawl_review",
        PublicationAssignment::SemverClassification => "semver_classification",
        PublicationAssignment::GeneratedPlanningSnapshot => "generated_planning_snapshot",
        PublicationAssignment::AuthorizedPublication => "authorized_publication",
    }
}

const fn oracle_stage_label(stage: OracleStage) -> &'static str {
    match stage {
        OracleStage::NotStarted => "not_started",
        OracleStage::AuthoredPlanning => "authored_planning",
        OracleStage::PlanningReview => "planning_review",
        OracleStage::Implementation => "implementation",
        OracleStage::TaskReview => "task_review",
        OracleStage::HolisticReview => "holistic_review",
        OracleStage::PublicationEligible => "publication_eligible",
        OracleStage::Published => "published",
    }
}

const fn work_state_diagnostic_label(state: WorkState) -> &'static str {
    match state {
        WorkState::Eligible => "eligible",
        WorkState::Reserved => "reserved",
        WorkState::Completed => "completed",
        WorkState::Returned => "returned",
    }
}

const fn reservation_state_label(state: ReservationState) -> &'static str {
    match state {
        ReservationState::None => "none",
        ReservationState::Available => "available",
        ReservationState::Reserved => "reserved",
        ReservationState::Returned => "returned",
    }
}

const fn task_readiness_label(state: TaskReadiness) -> &'static str {
    match state {
        TaskReadiness::Blocked => "blocked",
        TaskReadiness::Ready => "ready",
        TaskReadiness::Accepted => "accepted",
    }
}

const fn cursor_effect_label(state: CursorEffect) -> &'static str {
    match state {
        CursorEffect::Unchanged => "unchanged",
        CursorEffect::AdvancedOnce => "advanced_once",
    }
}

const fn action_wire_identity(action: &EligibleAction) -> (&'static str, &'static str) {
    match action.publication_assignment {
        Some(PublicationAssignment::InitiativeSprawlReview) => {
            ("review", "initiative_sprawl_review")
        }
        Some(PublicationAssignment::SemverClassification) => ("verify", "semver_classification"),
        Some(PublicationAssignment::GeneratedPlanningSnapshot) => {
            ("generate", "generated_planning_snapshot")
        }
        Some(PublicationAssignment::AuthorizedPublication) => ("publish", "authorized_publication"),
        None => match action.kind {
            ActionKind::Author => ("author", "authored_planning"),
            ActionKind::PlanningReview => ("review", "planning_review"),
            ActionKind::Implement | ActionKind::Correct => ("implement", "implementation"),
            ActionKind::TaskReview => ("review", "task_review"),
            ActionKind::HolisticReview => ("review", "holistic_cycle_review"),
        },
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct StableRejection {
    code: StableErrorCode,
    retryable: bool,
}

impl StableRejection {
    pub(crate) fn code(self) -> StableErrorCode {
        self.code
    }

    pub(crate) fn retryable(self) -> bool {
        self.retryable
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LifecycleAction {
    StartFresh,
    StartImportedCandidate,
    Reserve(EligibleAction),
    Reseed(EligibleAction),
    RecordCompletion(EligibleAction),
    Complete(EligibleAction),
    AcceptReview(EligibleAction),
    RequestCorrection(EligibleAction),
    ReturnAssignment(EligibleAction),
    InvalidateFrom(Path),
    AttestPublication,
    Publish,
}

impl LifecycleAction {
    pub(crate) fn start_fresh() -> Self {
        Self::StartFresh
    }

    pub(crate) fn start_imported_candidate() -> Self {
        Self::StartImportedCandidate
    }

    pub(crate) fn reserve(action: EligibleAction) -> Self {
        Self::Reserve(action)
    }

    pub(crate) fn reseed(action: EligibleAction) -> Self {
        Self::Reseed(action)
    }

    pub(crate) fn complete(action: EligibleAction) -> Self {
        Self::Complete(action)
    }

    pub(crate) fn record_completion(action: EligibleAction) -> Self {
        Self::RecordCompletion(action)
    }

    pub(crate) fn accept_review(action: EligibleAction) -> Self {
        Self::AcceptReview(action)
    }

    pub(crate) fn request_correction(action: EligibleAction) -> Self {
        Self::RequestCorrection(action)
    }

    pub(crate) fn return_assignment(action: EligibleAction) -> Self {
        Self::ReturnAssignment(action)
    }

    pub(crate) fn invalidate_from(path: Path) -> Self {
        Self::InvalidateFrom(path)
    }

    pub(crate) fn publish() -> Self {
        Self::Publish
    }

    pub(crate) fn attest_publication() -> Self {
        Self::AttestPublication
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LifecycleMatrixCase {
    before: LifecycleOracle,
    action: LifecycleAction,
    expected_result: Option<PublicResult>,
    expected_rejection: Option<StableRejection>,
    expected_next: LifecycleOracle,
    expected_observation: PublicObservation,
}

impl LifecycleMatrixCase {
    pub(crate) fn before(&self) -> &LifecycleOracle {
        &self.before
    }

    pub(crate) fn action(&self) -> &LifecycleAction {
        &self.action
    }

    pub(crate) fn expected_result(&self) -> Option<PublicResult> {
        self.expected_result
    }

    pub(crate) fn expected_rejection(&self) -> Option<StableRejection> {
        self.expected_rejection
    }

    pub(crate) fn expected_next(&self) -> &LifecycleOracle {
        &self.expected_next
    }

    pub(crate) fn expected_observation(&self) -> &PublicObservation {
        &self.expected_observation
    }

    pub(crate) fn is_self_consistent(&self) -> bool {
        self == &self.before.matrix_case(self.action.clone())
    }

    #[cfg(test)]
    pub(crate) fn mutate_expected_result_for_test(&mut self) {
        self.expected_result = self.expected_result.map(PublicResult::mutated);
    }

    #[cfg(test)]
    pub(crate) fn replace_before_for_test(&mut self, before: LifecycleOracle) {
        self.before = before;
    }

    #[cfg(test)]
    pub(crate) fn mutate_assignment_role_for_test(&mut self, role: Role) {
        let assignment = match &mut self.action {
            LifecycleAction::Reserve(action)
            | LifecycleAction::Reseed(action)
            | LifecycleAction::RecordCompletion(action)
            | LifecycleAction::Complete(action)
            | LifecycleAction::AcceptReview(action)
            | LifecycleAction::RequestCorrection(action)
            | LifecycleAction::ReturnAssignment(action) => action,
            LifecycleAction::StartFresh
            | LifecycleAction::StartImportedCandidate
            | LifecycleAction::InvalidateFrom(_)
            | LifecycleAction::AttestPublication
            | LifecycleAction::Publish => return,
        };
        assignment.role = role;
    }

    #[cfg(test)]
    pub(crate) fn mutate_before_lifecycle_revision_for_test(&mut self) {
        self.before.lifecycle_revision = self.before.lifecycle_revision.saturating_add(1);
    }

    #[cfg(test)]
    pub(crate) fn mutate_before_assignment_generation_for_test(&mut self) {
        for generation in self.before.assignment_ledger.allocations.values_mut() {
            *generation = generation.saturating_add(1);
        }
    }
}

pub(crate) fn diagnostic_transition_matches_model(transition: &Value) -> bool {
    let Some(transition) = transition.as_object() else {
        return false;
    };
    let (Some(before), Some(after), Some(selected), Some(outcome)) = (
        transition.get("before"),
        transition.get("after"),
        transition.get("selected").and_then(Value::as_object),
        transition.get("outcome").and_then(Value::as_str),
    ) else {
        return false;
    };
    let (Some(selected_action), Some(selected_role), Some(selected_target)) = (
        selected.get("action").and_then(Value::as_str),
        selected.get("role").and_then(Value::as_str),
        selected.get("target").and_then(Value::as_str),
    ) else {
        return false;
    };

    let generated_one_task_invalidation = LifecycleOracle::generated_one_task_correction_fixture()
        .matrix_case(LifecycleAction::InvalidateFrom(Path::TaskOne));
    LifecycleOracle::closed_action_matrix()
        .into_iter()
        .chain(std::iter::once(generated_one_task_invalidation))
        .filter(|case| {
            diagnostic_observation_content_matches(
                before,
                &case.before().observation().diagnostic_value(),
            ) && diagnostic_action_identity(case.action())
                == Some((selected_action, selected_role, selected_target))
        })
        .any(|case| match outcome {
            "accepted" => {
                case.expected_result().is_some()
                    && diagnostic_observation_content_matches(
                        after,
                        &case.expected_next().observation().diagnostic_value(),
                    )
                    && diagnostic_revision_transition_matches(
                        before,
                        after,
                        &case.before().observation().diagnostic_value(),
                        &case.expected_next().observation().diagnostic_value(),
                    )
            }
            "rejected" => after == before,
            _ => false,
        })
}

fn diagnostic_observation_content_matches(actual: &Value, expected: &Value) -> bool {
    let mut actual = actual.clone();
    let mut expected = expected.clone();
    for observation in [&mut actual, &mut expected] {
        observation
            .as_object_mut()
            .map(|observation| observation.remove("lifecycle_revision"));
        if let Some(generation) = observation.pointer_mut("/eligible_action/generation")
            && generation.is_u64()
        {
            *generation = json!("<generation>");
        }
    }
    if actual == expected {
        return true;
    }
    let mut completed_assignment_equivalent = actual.clone();
    if completed_assignment_equivalent
        .pointer("/eligible_action/state")
        .and_then(Value::as_str)
        == Some("completed")
    {
        completed_assignment_equivalent["eligible_action"]["state"] = json!("reserved");
        if completed_assignment_equivalent == expected {
            return true;
        }
    }
    let mut public_state_equivalent = expected;
    let Some(state) = public_state_equivalent
        .pointer_mut("/eligible_action/state")
        .and_then(|state| state.as_str().map(str::to_owned))
    else {
        return false;
    };
    let public_state = match state.as_str() {
        "eligible" => "pending",
        "reserved" => "checked_out",
        "returned" => "returned",
        _ => return false,
    };
    public_state_equivalent["eligible_action"]["state"] = json!(public_state);
    actual == public_state_equivalent
}

fn diagnostic_revision_transition_matches(
    actual_before: &Value,
    actual_after: &Value,
    model_before: &Value,
    model_after: &Value,
) -> bool {
    let revisions = |before: &Value, after: &Value| {
        Some((
            before.get("lifecycle_revision")?.as_u64()?,
            after.get("lifecycle_revision")?.as_u64()?,
        ))
    };
    let (Some((actual_before, actual_after)), Some((model_before, model_after))) = (
        revisions(actual_before, actual_after),
        revisions(model_before, model_after),
    ) else {
        return false;
    };
    if model_after == model_before {
        actual_after == actual_before
    } else if model_before.checked_add(1) == Some(model_after) {
        actual_before.checked_add(1) == Some(actual_after)
    } else {
        false
    }
}

fn diagnostic_action_identity(action: &LifecycleAction) -> Option<(&str, &str, &str)> {
    let assignment = |label, action: &EligibleAction| {
        Some((
            label,
            role_wire_label(action.role()),
            action.path().normalized(),
        ))
    };
    match action {
        LifecycleAction::StartFresh => Some(("fresh_start", "coordinator", "P01")),
        LifecycleAction::StartImportedCandidate => {
            Some(("imported_candidate_start", "coordinator", "P01"))
        }
        LifecycleAction::Reserve(action) => assignment("reserve", action),
        LifecycleAction::Reseed(action) => assignment("reseed", action),
        LifecycleAction::RecordCompletion(action) => assignment("record_completion", action),
        LifecycleAction::Complete(action)
            if action.publication_assignment()
                == Some(PublicationAssignment::AuthorizedPublication) =>
        {
            assignment("publish", action)
        }
        LifecycleAction::Complete(action) => assignment("complete", action),
        LifecycleAction::AcceptReview(action) => assignment("accept_review", action),
        LifecycleAction::RequestCorrection(action) => assignment("request_correction", action),
        LifecycleAction::ReturnAssignment(action) => assignment("return_assignment", action),
        LifecycleAction::InvalidateFrom(path) => {
            Some(("invalidate", "coordinator", path.normalized()))
        }
        LifecycleAction::AttestPublication => Some(("attest_publication", "coordinator", "P01")),
        LifecycleAction::Publish => Some(("publish", "coordinator", "P01")),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LifecycleOracle {
    workspace: FixtureWorkspace,
    import_authority: Option<ImportFixtureAuthority>,
    allocation_cursor: Option<u64>,
    allocated_paths: BTreeSet<Path>,
    project_origin: Option<ProjectOrigin>,
    state: LifecycleState,
    lifecycle_revision: u64,
    assignment_ledger: AssignmentLedger,
    reservation: ReservationState,
    wire_reservation_active: Option<bool>,
    assignment_completed: bool,
    task_one: TaskProgress,
    task_two: TaskProgress,
    invalidation: Invalidation,
    publication_attested: bool,
}

impl LifecycleOracle {
    pub(crate) fn initial() -> Self {
        Self::initial_for_fixture_authority(
            "fixture-workspace/default",
            Some(
                ImportFixtureAuthority::new(
                    "plans/P01-fixture",
                    "P01",
                    "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                    1,
                    0,
                )
                .expect("synthetic fixture import authority is canonical"),
            ),
        )
    }

    pub(crate) fn initial_for_fixture(workspace: impl Into<String>) -> Self {
        Self::initial_for_fixture_authority(workspace, None)
    }

    pub(crate) fn initial_for_fixture_authority(
        workspace: impl Into<String>,
        import_authority: Option<ImportFixtureAuthority>,
    ) -> Self {
        Self {
            workspace: FixtureWorkspace::new(workspace),
            import_authority,
            allocation_cursor: None,
            allocated_paths: BTreeSet::new(),
            project_origin: None,
            state: LifecycleState::NotStarted,
            lifecycle_revision: 0,
            assignment_ledger: AssignmentLedger::default(),
            reservation: ReservationState::None,
            wire_reservation_active: None,
            assignment_completed: false,
            task_one: TaskProgress::Pending,
            task_two: TaskProgress::Pending,
            invalidation: Invalidation::None,
            publication_attested: false,
        }
    }

    pub(crate) fn observation(&self) -> PublicObservation {
        self.observation_with_error(None)
    }

    fn public_wire_expectation_for_request(
        &self,
        readback: &PublicObservation,
        action: Option<&McpSemanticAction>,
        normalized_arguments: &Value,
        assignment_workspace: Option<&str>,
        public_readback_scoped: bool,
        after: &LifecycleOracle,
    ) -> PublicReadbackWireExpectation {
        let completed_assignment =
            normalized_arguments.get("outcome").and_then(Value::as_str) == Some("completed");
        let reservation_active_override = action
            .filter(|action| action.branch() == IntentBranch::CoordinatorGenerateApply)
            .map(|_| false);
        let mut wire = if public_readback_scoped {
            readback.public_wire_expectation_with_reservation(
                assignment_workspace,
                completed_assignment,
                reservation_active_override,
            )
        } else {
            PublicReadbackWireExpectation::unscoped()
        };
        if self.registered() || after.registered() {
            wire.cursor_before = self.allocation_cursor;
            wire.cursor_after = after.allocation_cursor;
            wire.workspace = Some(WorkspaceReadbackWireExpectation {
                registered: after.registered(),
                cursor: after.allocation_cursor,
                project_paths: after
                    .project_paths()
                    .into_iter()
                    .map(Path::normalized)
                    .collect(),
            });
        }
        match action.and_then(McpSemanticAction::mutation_effect) {
            Some(MutationEffect::Create(_)) => {
                wire.workspace_result_pointer = Some("/structuredContent/actor_workspace");
            }
            Some(MutationEffect::Import(_)) => {
                wire.workspace_result_pointer = Some("/structuredContent/workspace");
            }
            Some(MutationEffect::Purge(_)) => {
                wire.workspace_result_pointer = Some("/structuredContent/workspace");
                wire.cursor_before_result_pointer = Some("/structuredContent/cursor");
            }
            Some(MutationEffect::None | MutationEffect::Lifecycle(_)) | None => {}
        }
        wire
    }

    pub(crate) fn prepare_request(
        &self,
        tool: &str,
        normalized_arguments: &Value,
        authority: FixtureRequestAuthority<'_>,
    ) -> LifecycleRequestExpectation {
        let untracked = || LifecycleRequestExpectation {
            before: self.clone(),
            outcome: LifecycleRequestOutcome::Untracked,
        };
        if !authority.permits(&self.workspace) {
            return untracked();
        }
        let assignment_workspace = authority.assignment_workspace();
        if tool == "coordinator_status" {
            let scoped = normalized_arguments
                .get("path")
                .and_then(Value::as_str)
                .and_then(Path::normalize)
                .is_some();
            if !scoped {
                return untracked();
            }
            let observation = self.observation();
            let readback = self.public_wire_expectation_for_request(
                &observation,
                None,
                normalized_arguments,
                assignment_workspace,
                true,
                self,
            );
            return LifecycleRequestExpectation {
                before: self.clone(),
                outcome: LifecycleRequestOutcome::Accepted {
                    raw_success: None,
                    successor: self.clone(),
                    readback: Box::new(readback),
                    readback_requirement: ReadbackRequirement::Exact,
                    readback_source: ReadbackSource::Result,
                    receipts: Vec::new(),
                },
            };
        }

        let lowered = lower_mcp_intent(tool, normalized_arguments, self);
        if let Some(code) = authority.generated_rejection()
            && matches!(lowered, IntentLowering::Action(_))
        {
            let stable = StableRejection {
                code,
                retryable: code == StableErrorCode::StaleGeneration,
            };
            let mut readback = self.public_wire_expectation_for_request(
                &self.observation_with_error(Some(stable.code())),
                None,
                normalized_arguments,
                assignment_workspace,
                true,
                self,
            );
            readback.last_error = Some(stable.code().public_code());
            return LifecycleRequestExpectation {
                before: self.clone(),
                outcome: LifecycleRequestOutcome::Rejected {
                    expectation: expected_stable_rejection(stable, normalized_arguments, self),
                    readback,
                    readback_source: ReadbackSource::OptionalCapturedScope,
                    receipts: semantic_receipts(self, &lowered, false),
                },
            };
        }
        match lowered {
            IntentLowering::Rejected(rejection) => {
                let Some(stable) = rejection.stable_rejection() else {
                    return untracked();
                };
                let mut readback = self.public_wire_expectation_for_request(
                    &self.observation_with_error(Some(stable.code())),
                    None,
                    normalized_arguments,
                    assignment_workspace,
                    normalized_arguments
                        .get("path")
                        .and_then(Value::as_str)
                        .and_then(Path::normalize)
                        .is_some(),
                    self,
                );
                readback.last_error = Some(stable.code().public_code());
                let readback_source = match rejection.branch() {
                    Some(
                        IntentBranch::CoordinatorCreate
                        | IntentBranch::AdminImport
                        | IntentBranch::AdminPurge,
                    ) => ReadbackSource::OptionalCapturedWorkspace,
                    _ => ReadbackSource::OptionalCapturedScope,
                };
                LifecycleRequestExpectation {
                    before: self.clone(),
                    outcome: LifecycleRequestOutcome::Rejected {
                        expectation: expected_stable_rejection(stable, normalized_arguments, self),
                        readback,
                        readback_source,
                        receipts: semantic_receipts(
                            self,
                            &IntentLowering::Rejected(rejection),
                            false,
                        ),
                    },
                }
            }
            IntentLowering::Action(action) => {
                let mut readback_observation = None;
                let successor = match action.mutation_effect() {
                    Some(MutationEffect::Lifecycle(lifecycle)) => {
                        if let LifecycleAction::Complete(completed) = lifecycle
                            && matches!(
                                completed.kind(),
                                ActionKind::Implement | ActionKind::Correct
                            )
                            && normalized_arguments.get("outcome").and_then(Value::as_str)
                                == Some("completed")
                        {
                            readback_observation =
                                Some(self.pending_completion_observation(completed));
                        }
                        self.clone()
                            .transition(lifecycle.clone())
                            .expect_accepted("normalized admitted action has an oracle successor")
                    }
                    Some(_) => self
                        .clone()
                        .apply_request_effect(&action)
                        .expect("normalized administrative action has an oracle successor"),
                    None => self.clone(),
                };
                let readback_observation =
                    readback_observation.unwrap_or_else(|| successor.observation());
                let public_readback_scoped = match action.mutation_effect() {
                    Some(MutationEffect::Create(effect)) => effect.path() != Path::Project,
                    Some(MutationEffect::Import(_)) => false,
                    Some(MutationEffect::Purge(effect)) => !effect.purged(),
                    _ => true,
                };
                let readback = self.public_wire_expectation_for_request(
                    &readback_observation,
                    Some(&action),
                    normalized_arguments,
                    assignment_workspace,
                    public_readback_scoped,
                    &successor,
                );
                let readback_requirement = match action.mutation_effect() {
                    Some(MutationEffect::Create(_))
                    | Some(MutationEffect::Import(_))
                    | Some(MutationEffect::Purge(_)) => ReadbackRequirement::Administrative,
                    _ if successor != *self => ReadbackRequirement::Exact,
                    _ => ReadbackRequirement::None,
                };
                let readback_source = match readback_requirement {
                    ReadbackRequirement::None => ReadbackSource::None,
                    ReadbackRequirement::Exact | ReadbackRequirement::Administrative => {
                        ReadbackSource::Captured
                    }
                };
                LifecycleRequestExpectation {
                    before: self.clone(),
                    outcome: LifecycleRequestOutcome::Accepted {
                        raw_success: Some(expected_raw_success(
                            &action,
                            &self.observation(),
                            normalized_arguments,
                        )),
                        successor,
                        readback: Box::new(readback),
                        readback_requirement,
                        readback_source,
                        receipts: semantic_receipts(self, &IntentLowering::Action(action), true),
                    },
                }
            }
        }
    }

    pub(crate) fn assignment_ledger_len(&self) -> usize {
        self.assignment_ledger.len()
    }

    pub(crate) fn assignment_ledger_value(&self) -> Value {
        self.assignment_ledger.diagnostic_value()
    }

    pub(crate) const fn allocation_cursor(&self) -> Option<u64> {
        self.allocation_cursor
    }

    pub(crate) fn registered(&self) -> bool {
        self.project_origin.is_some()
    }

    pub(crate) fn project_paths(&self) -> Vec<Path> {
        self.allocated_paths
            .iter()
            .copied()
            .filter(|path| path.parent().is_none())
            .collect()
    }

    pub(crate) fn is_imported_candidate(&self) -> bool {
        self.state == LifecycleState::NotStarted
            && matches!(self.project_origin, Some(ProjectOrigin::Imported))
    }

    pub(crate) fn apply_mutation_effect(self, effect: &MutationEffect) -> Option<Self> {
        match effect {
            MutationEffect::None => Some(self),
            MutationEffect::Lifecycle(action) => match self.transition(action.clone()) {
                Transition::Accepted(accepted) => Some(accepted.next),
                Transition::Rejected(_) => None,
            },
            MutationEffect::Create(effect) => self.apply_create_effect(effect),
            MutationEffect::Import(effect) => self.apply_import_effect(effect),
            MutationEffect::Purge(PurgeEffect::Preview { .. }) => Some(self),
            MutationEffect::Purge(PurgeEffect::Execute { .. }) => {
                let workspace = self.workspace.0.clone();
                let import_authority = self.import_authority.clone();
                Some(Self::initial_for_fixture_authority(
                    workspace,
                    import_authority,
                ))
            }
        }
    }

    pub(crate) fn apply_request_effect(self, action: &McpSemanticAction) -> Option<Self> {
        let mut next = self.apply_mutation_effect(action.mutation_effect()?)?;
        if action.branch() == IntentBranch::CoordinatorGenerateApply {
            next.wire_reservation_active = Some(false);
        }
        Some(next)
    }

    fn apply_create_effect(mut self, effect: &CreateEffect) -> Option<Self> {
        if self.virtual_allocation_cursor() != effect.expected_cursor
            || effect.resulting_cursor != effect.expected_cursor.checked_add(1)?
            || self.next_create_target(effect.path.parent()) != Some((effect.kind, effect.path))
        {
            return None;
        }
        self.allocation_cursor = Some(effect.resulting_cursor);
        self.allocated_paths.insert(effect.path);
        if effect.path == Path::Project {
            self.project_origin = Some(ProjectOrigin::Created);
        }
        Some(self)
    }

    fn apply_import_effect(mut self, effect: &ImportEffect) -> Option<Self> {
        if self.state != LifecycleState::NotStarted
            || self.project_origin.is_some()
            || self.virtual_allocation_cursor() != effect.expected_cursor
            || effect.resulting_cursor != effect.expected_cursor.checked_add(1)?
            || effect.project_path != Path::Project
        {
            return None;
        }
        self.allocation_cursor = Some(effect.resulting_cursor);
        self.allocated_paths.insert(effect.project_path);
        self.project_origin = Some(ProjectOrigin::Imported);
        Some(self)
    }

    fn virtual_allocation_cursor(&self) -> u64 {
        self.allocation_cursor.unwrap_or(0)
    }

    fn next_create_target(&self, parent: Option<Path>) -> Option<(CreateKind, Path)> {
        let candidate = match parent {
            None if self.project_origin.is_none() => (CreateKind::Project, Path::Project),
            Some(Path::Project) if self.allocated_paths.contains(&Path::Project) => {
                (CreateKind::Initiative, Path::Initiative)
            }
            Some(Path::Initiative) if self.allocated_paths.contains(&Path::Initiative) => {
                (CreateKind::Sequence, Path::Sequence)
            }
            Some(Path::Sequence) if self.allocated_paths.contains(&Path::Sequence) => {
                (CreateKind::Cycle, Path::Cycle)
            }
            Some(Path::Cycle) if self.allocated_paths.contains(&Path::Cycle) => {
                let task = if self.allocated_paths.contains(&Path::TaskOne) {
                    Path::TaskTwo
                } else {
                    Path::TaskOne
                };
                (CreateKind::Task, task)
            }
            _ => return None,
        };
        (!self.allocated_paths.contains(&candidate.1)).then_some(candidate)
    }

    pub(crate) fn pending_completion_observation(
        &self,
        action: &EligibleAction,
    ) -> PublicObservation {
        let successor = self
            .clone()
            .transition(LifecycleAction::complete(action.clone()))
            .expect_accepted("reserved implementation completion must have a successor");
        let mut pending = self.observation();
        let successor = successor.observation();
        pending.lifecycle_revision = successor.lifecycle_revision;
        pending.task_one = successor.task_one;
        pending.task_two = successor.task_two;
        pending.task_two_readiness = successor.task_two_readiness;
        pending.invalidation = successor.invalidation;
        pending
    }

    pub(crate) fn transition(self, action: LifecycleAction) -> Transition {
        if self.state == LifecycleState::Published {
            if action == LifecycleAction::StartFresh {
                return self.accept(PublicResult::LifecycleStarted);
            }
            return self.reject(StableErrorCode::CoordinationRejected);
        }
        match action {
            LifecycleAction::StartFresh
                if self.state == LifecycleState::NotStarted
                    && self.project_origin != Some(ProjectOrigin::Imported) =>
            {
                self.advance_to(
                    LifecycleState::Work(Work::Author),
                    PublicResult::LifecycleStarted,
                )
            }
            LifecycleAction::StartImportedCandidate
                if self.state == LifecycleState::NotStarted
                    && self.project_origin == Some(ProjectOrigin::Imported) =>
            {
                self.advance_to(
                    LifecycleState::Work(Work::PlanningReview),
                    PublicResult::ImportedReviewSeeded,
                )
            }
            LifecycleAction::Reserve(action) => self.reserve_current(action),
            LifecycleAction::Reseed(action) => self.reseed_current(action),
            LifecycleAction::RecordCompletion(action) => self.record_current_completion(action),
            LifecycleAction::Complete(action) => self.complete_current(action),
            LifecycleAction::AcceptReview(action) => self.accept_current_review(action),
            LifecycleAction::RequestCorrection(action) => self.request_current_correction(action),
            LifecycleAction::ReturnAssignment(action) => self.return_current(action),
            LifecycleAction::InvalidateFrom(path) => self.invalidate_from(path),
            LifecycleAction::AttestPublication => self.attest_publication(),
            LifecycleAction::StartFresh
            | LifecycleAction::StartImportedCandidate
            | LifecycleAction::Publish => self.reject(StableErrorCode::CoordinationRejected),
        }
    }

    pub(crate) fn illegal_adjacent_actions(&self) -> Vec<LifecycleAction> {
        self.constructible_normalized_actions()
            .into_iter()
            .filter(|action| self.expected_matrix_effect(action).1.is_some())
            .collect()
    }

    pub(crate) fn closed_action_matrix() -> Vec<LifecycleMatrixCase> {
        Self::fixtures_for_each_stage()
            .into_iter()
            .flat_map(|before| {
                before
                    .constructible_normalized_actions()
                    .into_iter()
                    .map(move |action| before.matrix_case(action))
            })
            .collect()
    }

    pub(crate) fn exact_matrix_case_for_compatibility(
        &self,
        action: LifecycleAction,
    ) -> LifecycleMatrixCase {
        self.matrix_case(action)
    }

    pub(crate) fn fixtures_for_each_stage() -> Vec<Self> {
        let mut imported = Self::initial();
        imported.allocation_cursor = Some(1);
        imported.allocated_paths.insert(Path::Project);
        imported.project_origin = Some(ProjectOrigin::Imported);
        let mut fixtures = vec![Self::initial(), imported];
        for (state, task_one, task_two) in [
            (
                LifecycleState::Work(Work::Author),
                TaskProgress::Pending,
                TaskProgress::Pending,
            ),
            (
                LifecycleState::Work(Work::PlanningReview),
                TaskProgress::Pending,
                TaskProgress::Pending,
            ),
            (
                LifecycleState::Work(Work::TaskOneImplementation),
                TaskProgress::Pending,
                TaskProgress::Pending,
            ),
            (
                LifecycleState::Work(Work::TaskOneCorrection),
                TaskProgress::Pending,
                TaskProgress::Pending,
            ),
            (
                LifecycleState::Work(Work::TaskOneReview),
                TaskProgress::ImplementationAccepted,
                TaskProgress::Pending,
            ),
            (
                LifecycleState::Work(Work::TaskTwoImplementation),
                TaskProgress::ReviewAccepted,
                TaskProgress::Pending,
            ),
            (
                LifecycleState::Work(Work::TaskTwoCorrection),
                TaskProgress::ReviewAccepted,
                TaskProgress::Pending,
            ),
            (
                LifecycleState::Work(Work::TaskTwoReview),
                TaskProgress::ReviewAccepted,
                TaskProgress::ImplementationAccepted,
            ),
            (
                LifecycleState::Work(Work::HolisticReview),
                TaskProgress::ReviewAccepted,
                TaskProgress::ReviewAccepted,
            ),
            (
                LifecycleState::Work(Work::InitiativeSprawlReview),
                TaskProgress::ReviewAccepted,
                TaskProgress::ReviewAccepted,
            ),
            (
                LifecycleState::Work(Work::SemverClassification),
                TaskProgress::ReviewAccepted,
                TaskProgress::ReviewAccepted,
            ),
            (
                LifecycleState::Work(Work::GeneratedPlanningSnapshot),
                TaskProgress::ReviewAccepted,
                TaskProgress::ReviewAccepted,
            ),
            (
                LifecycleState::Work(Work::AuthorizedPublication),
                TaskProgress::ReviewAccepted,
                TaskProgress::ReviewAccepted,
            ),
        ] {
            for reservation in [
                ReservationState::Available,
                ReservationState::Reserved,
                ReservationState::Returned,
            ] {
                fixtures.push(Self::fixture(state, reservation, task_one, task_two));
            }
        }
        for reservation in [ReservationState::Reserved, ReservationState::Returned] {
            let mut attested = Self::fixture(
                LifecycleState::Work(Work::AuthorizedPublication),
                reservation,
                TaskProgress::ReviewAccepted,
                TaskProgress::ReviewAccepted,
            );
            attested.publication_attested = true;
            fixtures.push(attested);
        }
        fixtures.push(Self::fixture(
            LifecycleState::Published,
            ReservationState::None,
            TaskProgress::ReviewAccepted,
            TaskProgress::ReviewAccepted,
        ));
        fixtures
    }

    pub(crate) fn generated_request_correction_fixture(workspace: impl Into<String>) -> Self {
        let mut oracle = Self {
            workspace: FixtureWorkspace::new(workspace),
            import_authority: None,
            allocation_cursor: Some(5),
            allocated_paths: Path::ALL.into_iter().collect(),
            project_origin: Some(ProjectOrigin::Imported),
            state: LifecycleState::Work(Work::PlanningReview),
            lifecycle_revision: 3,
            assignment_ledger: AssignmentLedger::default(),
            reservation: ReservationState::Reserved,
            wire_reservation_active: Some(true),
            assignment_completed: false,
            task_one: TaskProgress::Pending,
            task_two: TaskProgress::Pending,
            invalidation: Invalidation::None,
            publication_attested: false,
        };
        for state in [
            LifecycleState::Work(Work::Author),
            LifecycleState::Work(Work::PlanningReview),
            LifecycleState::Work(Work::PlanningReview),
            LifecycleState::Work(Work::PlanningReview),
        ] {
            oracle.allocate_assignment_for_state(state);
        }
        oracle
    }

    pub(crate) fn into_generated_one_task_correction_prestate(self) -> Option<Self> {
        (self.allocation_cursor == Some(5)
            && self.has_generated_one_task_prefix()
            && self.project_origin == Some(ProjectOrigin::Imported)
            && self.state == LifecycleState::Work(Work::HolisticReview)
            && self.reservation == ReservationState::Available
            && !self.assignment_completed
            && self.task_one == TaskProgress::ReviewAccepted
            && self.task_two == TaskProgress::Pending
            && self.invalidation == Invalidation::None
            && !self.publication_attested)
            .then_some(self)
    }

    fn generated_one_task_correction_fixture() -> Self {
        let mut oracle = Self::fixture(
            LifecycleState::Work(Work::HolisticReview),
            ReservationState::Available,
            TaskProgress::ReviewAccepted,
            TaskProgress::Pending,
        );
        oracle.allocation_cursor = Some(5);
        oracle.allocated_paths = BTreeSet::from([
            Path::Project,
            Path::Initiative,
            Path::Sequence,
            Path::Cycle,
            Path::TaskOne,
        ]);
        oracle.project_origin = Some(ProjectOrigin::Imported);
        oracle
    }

    fn has_generated_one_task_prefix(&self) -> bool {
        self.allocated_paths
            == BTreeSet::from([
                Path::Project,
                Path::Initiative,
                Path::Sequence,
                Path::Cycle,
                Path::TaskOne,
            ])
    }

    pub(crate) fn reachable_reservation_histories() -> Vec<(ReservationState, Vec<WorkState>)> {
        ReservationHistory::reachable()
            .into_iter()
            .map(|history| (history.current, history.retained))
            .collect()
    }

    fn constructible_normalized_actions(&self) -> Vec<LifecycleAction> {
        let mut actions = vec![
            LifecycleAction::start_fresh(),
            LifecycleAction::start_imported_candidate(),
        ];
        if let Some(current) = self.current_action() {
            for retained in self.reachable_same_generation_envelopes(&current) {
                actions.extend(Self::assignment_actions(retained));
            }
            let stale = current.clone().stale();
            actions.extend(Self::assignment_actions(stale));
        }
        actions.extend([
            LifecycleAction::invalidate_from(Path::Project),
            LifecycleAction::invalidate_from(Path::Initiative),
            LifecycleAction::invalidate_from(Path::Sequence),
            LifecycleAction::invalidate_from(Path::Cycle),
            LifecycleAction::invalidate_from(Path::TaskOne),
            LifecycleAction::invalidate_from(Path::TaskTwo),
            LifecycleAction::attest_publication(),
            LifecycleAction::publish(),
        ]);
        actions
    }

    fn reachable_same_generation_envelopes(&self, current: &EligibleAction) -> Vec<EligibleAction> {
        let mut states = Vec::new();
        for history in ReservationHistory::reachable()
            .into_iter()
            .filter(|history| history.current == self.reservation)
        {
            for state in history.retained {
                if !states.contains(&state) {
                    states.push(state);
                }
            }
        }
        states
            .into_iter()
            .map(|state| current.clone().with_state(state))
            .collect()
    }

    fn assignment_actions(action: EligibleAction) -> [LifecycleAction; 7] {
        [
            LifecycleAction::reserve(action.clone()),
            LifecycleAction::reseed(action.clone()),
            LifecycleAction::record_completion(action.clone()),
            LifecycleAction::complete(action.clone()),
            LifecycleAction::accept_review(action.clone()),
            LifecycleAction::request_correction(action.clone()),
            LifecycleAction::return_assignment(action),
        ]
    }

    fn matrix_case(&self, action: LifecycleAction) -> LifecycleMatrixCase {
        let (expected_result, expected_rejection, expected_next) =
            self.expected_matrix_effect(&action);
        let expected_observation = match expected_rejection {
            Some(rejection) => expected_next.observation_with_error(Some(rejection.code())),
            None => expected_next.observation(),
        };
        LifecycleMatrixCase {
            before: self.clone(),
            action,
            expected_result,
            expected_rejection,
            expected_next,
            expected_observation,
        }
    }

    fn expected_matrix_effect(
        &self,
        action: &LifecycleAction,
    ) -> (
        Option<PublicResult>,
        Option<StableRejection>,
        LifecycleOracle,
    ) {
        if self.state == LifecycleState::Published {
            if action == &LifecycleAction::StartFresh {
                return self.expected_matrix_accept(self.clone(), PublicResult::LifecycleStarted);
            }
            return self.expected_matrix_rejection(StableErrorCode::CoordinationRejected);
        }

        match action {
            LifecycleAction::StartFresh
                if self.state == LifecycleState::NotStarted
                    && self.project_origin != Some(ProjectOrigin::Imported) =>
            {
                self.expected_matrix_advance(
                    LifecycleState::Work(Work::Author),
                    PublicResult::LifecycleStarted,
                )
            }
            LifecycleAction::StartImportedCandidate
                if self.state == LifecycleState::NotStarted
                    && self.project_origin == Some(ProjectOrigin::Imported) =>
            {
                self.expected_matrix_advance(
                    LifecycleState::Work(Work::PlanningReview),
                    PublicResult::ImportedReviewSeeded,
                )
            }
            LifecycleAction::Reserve(supplied) => {
                if let Some(error) = self.expected_assignment_error(supplied, false) {
                    return self.expected_matrix_rejection(error);
                }
                match self.reservation {
                    ReservationState::Reserved => {
                        self.expected_matrix_accept(self.clone(), PublicResult::AssignmentReserved)
                    }
                    ReservationState::Available | ReservationState::Returned => {
                        let mut next = self.clone();
                        next.reservation = ReservationState::Reserved;
                        next.wire_reservation_active = Some(true);
                        self.expected_matrix_accept(next, PublicResult::AssignmentReserved)
                    }
                    ReservationState::None => {
                        self.expected_matrix_rejection(StableErrorCode::CoordinationRejected)
                    }
                }
            }
            LifecycleAction::Reseed(supplied) => {
                if let Some(error) = self.expected_assignment_error(supplied, false) {
                    return self.expected_matrix_rejection(error);
                }
                if self.reservation != ReservationState::Returned {
                    return self.expected_matrix_rejection(StableErrorCode::CoordinationRejected);
                }
                let mut next = self.clone();
                next.allocate_assignment_for_state(next.state);
                next.reservation = ReservationState::Reserved;
                next.wire_reservation_active = Some(true);
                self.expected_matrix_accept(next, PublicResult::AssignmentReserved)
            }
            LifecycleAction::RecordCompletion(supplied) => {
                if let Some(error) = self.expected_assignment_error(supplied, true) {
                    return self.expected_matrix_rejection(error);
                }
                if self.assignment_completed
                    || matches!(supplied.kind, ActionKind::Implement | ActionKind::Correct)
                {
                    return self.expected_matrix_rejection(StableErrorCode::CoordinationRejected);
                }
                let mut next = self.clone();
                next.assignment_completed = true;
                next.wire_reservation_active = Some(false);
                self.expected_matrix_accept(next, PublicResult::SubmissionAccepted)
            }
            LifecycleAction::Complete(supplied) => {
                if let Some(error) = self.expected_assignment_error(supplied, true) {
                    return self.expected_matrix_rejection(error);
                }
                if self.state == LifecycleState::Work(Work::AuthorizedPublication)
                    && !self.publication_attested
                {
                    return self.expected_matrix_rejection(StableErrorCode::CoordinationRejected);
                }
                match self.state {
                    LifecycleState::Work(Work::Author) => self.expected_matrix_advance(
                        LifecycleState::Work(Work::PlanningReview),
                        PublicResult::SubmissionAccepted,
                    ),
                    LifecycleState::Work(Work::SemverClassification) => self
                        .expected_matrix_advance(
                            LifecycleState::Work(Work::GeneratedPlanningSnapshot),
                            PublicResult::SubmissionAccepted,
                        ),
                    LifecycleState::Work(Work::GeneratedPlanningSnapshot) => self
                        .expected_matrix_advance(
                            LifecycleState::Work(Work::AuthorizedPublication),
                            PublicResult::SubmissionAccepted,
                        ),
                    LifecycleState::Work(Work::AuthorizedPublication) => self
                        .expected_matrix_advance(
                            LifecycleState::Published,
                            PublicResult::Published,
                        ),
                    LifecycleState::Work(Work::TaskOneImplementation | Work::TaskOneCorrection) => {
                        let mut next = self.clone();
                        next.task_one = TaskProgress::ImplementationAccepted;
                        next.invalidation = match next.invalidation {
                            Invalidation::TaskOne => Invalidation::None,
                            Invalidation::TaskOneAndDependent => Invalidation::TaskTwo,
                            other => other,
                        };
                        next.expected_matrix_advance(
                            LifecycleState::Work(Work::TaskOneReview),
                            PublicResult::SubmissionAccepted,
                        )
                    }
                    LifecycleState::Work(Work::TaskTwoImplementation | Work::TaskTwoCorrection) => {
                        let mut next = self.clone();
                        next.task_two = TaskProgress::ImplementationAccepted;
                        next.invalidation = Invalidation::None;
                        next.expected_matrix_advance(
                            LifecycleState::Work(Work::TaskTwoReview),
                            PublicResult::SubmissionAccepted,
                        )
                    }
                    _ => self.expected_matrix_rejection(StableErrorCode::CoordinationRejected),
                }
            }
            LifecycleAction::AcceptReview(supplied) => {
                if let Some(error) = self.expected_assignment_error(supplied, true) {
                    return self.expected_matrix_rejection(error);
                }
                match self.state {
                    LifecycleState::Work(Work::PlanningReview) => self.expected_matrix_advance(
                        LifecycleState::Work(Work::TaskOneImplementation),
                        PublicResult::ReviewAccepted,
                    ),
                    LifecycleState::Work(Work::TaskOneReview) => {
                        let mut next = self.clone();
                        next.task_one = TaskProgress::ReviewAccepted;
                        let next_state = if next.has_generated_one_task_prefix() {
                            LifecycleState::Work(Work::HolisticReview)
                        } else {
                            LifecycleState::Work(Work::TaskTwoImplementation)
                        };
                        next.expected_matrix_advance(next_state, PublicResult::ReviewAccepted)
                    }
                    LifecycleState::Work(Work::TaskTwoReview) => {
                        let mut next = self.clone();
                        next.task_two = TaskProgress::ReviewAccepted;
                        next.expected_matrix_advance(
                            LifecycleState::Work(Work::HolisticReview),
                            PublicResult::ReviewAccepted,
                        )
                    }
                    LifecycleState::Work(Work::HolisticReview) => self.expected_matrix_advance(
                        LifecycleState::Work(Work::InitiativeSprawlReview),
                        PublicResult::ReviewAccepted,
                    ),
                    LifecycleState::Work(Work::InitiativeSprawlReview) => self
                        .expected_matrix_advance(
                            LifecycleState::Work(Work::SemverClassification),
                            PublicResult::ReviewAccepted,
                        ),
                    _ => self.expected_matrix_rejection(StableErrorCode::CoordinationRejected),
                }
            }
            LifecycleAction::RequestCorrection(supplied) => {
                if let Some(error) = self.expected_assignment_error(supplied, true) {
                    return self.expected_matrix_rejection(error);
                }
                match self.state {
                    LifecycleState::Work(Work::PlanningReview) => self.expected_matrix_advance(
                        LifecycleState::Work(Work::Author),
                        PublicResult::CorrectionRequested,
                    ),
                    LifecycleState::Work(Work::TaskOneReview) => {
                        let mut next = self.clone();
                        next.task_one = TaskProgress::Pending;
                        next.expected_matrix_advance(
                            LifecycleState::Work(Work::TaskOneCorrection),
                            PublicResult::CorrectionRequested,
                        )
                    }
                    LifecycleState::Work(Work::TaskTwoReview | Work::HolisticReview) => {
                        let mut next = self.clone();
                        next.task_two = TaskProgress::Pending;
                        next.expected_matrix_advance(
                            LifecycleState::Work(Work::TaskTwoCorrection),
                            PublicResult::CorrectionRequested,
                        )
                    }
                    _ => self.expected_matrix_rejection(StableErrorCode::CoordinationRejected),
                }
            }
            LifecycleAction::ReturnAssignment(supplied) => {
                if let Some(error) = self.expected_assignment_error(supplied, true) {
                    return self.expected_matrix_rejection(error);
                }
                let mut next = self.clone();
                next.reservation = ReservationState::Returned;
                next.wire_reservation_active = Some(false);
                self.expected_matrix_accept(next, PublicResult::AssignmentReturned)
            }
            LifecycleAction::AttestPublication if self.publication_is_authorized() => {
                let mut next = self.clone();
                next.publication_attested = true;
                self.expected_matrix_accept(next, PublicResult::PublicationAttested)
            }
            LifecycleAction::InvalidateFrom(Path::TaskOne) if self.planning_is_accepted() => {
                let mut next = self.clone();
                next.publication_attested = false;
                next.task_one = TaskProgress::Pending;
                next.task_two = TaskProgress::Pending;
                next.invalidation = if next.has_generated_one_task_prefix() {
                    Invalidation::TaskOne
                } else {
                    Invalidation::TaskOneAndDependent
                };
                next.expected_matrix_advance(
                    LifecycleState::Work(Work::TaskOneCorrection),
                    PublicResult::AssignmentsInvalidated,
                )
            }
            LifecycleAction::InvalidateFrom(Path::TaskTwo)
                if self.planning_is_accepted() && self.task_one == TaskProgress::ReviewAccepted =>
            {
                let mut next = self.clone();
                next.publication_attested = false;
                next.task_two = TaskProgress::Pending;
                next.invalidation = Invalidation::TaskTwo;
                next.expected_matrix_advance(
                    LifecycleState::Work(Work::TaskTwoCorrection),
                    PublicResult::AssignmentsInvalidated,
                )
            }
            LifecycleAction::StartFresh
            | LifecycleAction::StartImportedCandidate
            | LifecycleAction::InvalidateFrom(_)
            | LifecycleAction::AttestPublication
            | LifecycleAction::Publish => {
                self.expected_matrix_rejection(StableErrorCode::CoordinationRejected)
            }
        }
    }

    fn expected_assignment_error(
        &self,
        supplied: &EligibleAction,
        requires_reservation: bool,
    ) -> Option<StableErrorCode> {
        let Some(current) = self.current_action() else {
            return Some(StableErrorCode::CoordinationRejected);
        };
        if supplied.generation != current.generation {
            return Some(StableErrorCode::StaleGeneration);
        }
        if supplied.workspace != current.workspace
            || supplied.role != current.role
            || supplied.kind != current.kind
            || supplied.path != current.path
            || supplied.publication_assignment != current.publication_assignment
        {
            return Some(StableErrorCode::CoordinationRejected);
        }
        if requires_reservation && self.reservation != ReservationState::Reserved {
            return Some(StableErrorCode::AuthorizationDenied);
        }
        None
    }

    fn expected_matrix_advance(
        &self,
        state: LifecycleState,
        result: PublicResult,
    ) -> (
        Option<PublicResult>,
        Option<StableRejection>,
        LifecycleOracle,
    ) {
        let mut next = self.clone();
        next.state = state;
        next.lifecycle_revision += 1;
        next.allocate_assignment_for_state(state);
        next.assignment_completed = false;
        next.reservation = if matches!(state, LifecycleState::Work(_)) {
            ReservationState::Available
        } else {
            ReservationState::None
        };
        next.wire_reservation_active = None;
        self.expected_matrix_accept(next, result)
    }

    fn expected_matrix_accept(
        &self,
        next: LifecycleOracle,
        result: PublicResult,
    ) -> (
        Option<PublicResult>,
        Option<StableRejection>,
        LifecycleOracle,
    ) {
        (Some(result), None, next)
    }

    fn expected_matrix_rejection(
        &self,
        code: StableErrorCode,
    ) -> (
        Option<PublicResult>,
        Option<StableRejection>,
        LifecycleOracle,
    ) {
        (
            None,
            Some(StableRejection {
                code,
                retryable: code == StableErrorCode::StaleGeneration,
            }),
            self.clone(),
        )
    }

    fn fixture(
        state: LifecycleState,
        reservation: ReservationState,
        task_one: TaskProgress,
        task_two: TaskProgress,
    ) -> Self {
        Self {
            workspace: FixtureWorkspace::new("fixture-workspace/matrix"),
            import_authority: None,
            allocation_cursor: Some(6),
            allocated_paths: Path::ALL.into_iter().collect(),
            project_origin: Some(ProjectOrigin::Created),
            state,
            lifecycle_revision: 7,
            assignment_ledger: Self::fixture_assignment_ledger(state),
            reservation,
            wire_reservation_active: match reservation {
                ReservationState::Reserved => Some(true),
                ReservationState::Returned => Some(false),
                ReservationState::None | ReservationState::Available => None,
            },
            assignment_completed: false,
            task_one,
            task_two,
            invalidation: Invalidation::None,
            publication_attested: false,
        }
    }

    fn reserve_current(mut self, action: EligibleAction) -> Transition {
        if let Err(error) = self.validate_current(&action) {
            return self.reject(error);
        }
        if self.assignment_completed {
            return self.reject(StableErrorCode::CoordinationRejected);
        }
        if self.reservation == ReservationState::Reserved {
            return self.accept(PublicResult::AssignmentReserved);
        }
        if matches!(
            self.reservation,
            ReservationState::Available | ReservationState::Returned
        ) {
            self.reservation = ReservationState::Reserved;
            self.wire_reservation_active = Some(true);
            return self.accept(PublicResult::AssignmentReserved);
        }
        self.reject(StableErrorCode::CoordinationRejected)
    }

    fn reseed_current(mut self, action: EligibleAction) -> Transition {
        if let Err(error) = self.validate_current(&action) {
            return self.reject(error);
        }
        if self.reservation != ReservationState::Returned {
            return self.reject(StableErrorCode::CoordinationRejected);
        }
        self.allocate_assignment_for_state(self.state);
        self.reservation = ReservationState::Reserved;
        self.wire_reservation_active = Some(true);
        self.assignment_completed = false;
        self.accept(PublicResult::AssignmentReserved)
    }

    fn record_current_completion(mut self, action: EligibleAction) -> Transition {
        if let Err(error) = self.validate_reserved(&action) {
            return self.reject(error);
        }
        if self.assignment_completed
            || matches!(action.kind, ActionKind::Implement | ActionKind::Correct)
        {
            return self.reject(StableErrorCode::CoordinationRejected);
        }
        self.assignment_completed = true;
        self.wire_reservation_active = Some(false);
        self.accept(PublicResult::SubmissionAccepted)
    }

    fn complete_current(mut self, action: EligibleAction) -> Transition {
        if let Err(error) = self.validate_reserved(&action) {
            return self.reject(error);
        }
        if self.state == LifecycleState::Work(Work::AuthorizedPublication)
            && !self.publication_attested
        {
            return self.reject(StableErrorCode::CoordinationRejected);
        }
        match self.state {
            LifecycleState::Work(Work::Author) => self.advance_to(
                LifecycleState::Work(Work::PlanningReview),
                PublicResult::SubmissionAccepted,
            ),
            LifecycleState::Work(Work::SemverClassification) => self.advance_to(
                LifecycleState::Work(Work::GeneratedPlanningSnapshot),
                PublicResult::SubmissionAccepted,
            ),
            LifecycleState::Work(Work::GeneratedPlanningSnapshot) => self.advance_to(
                LifecycleState::Work(Work::AuthorizedPublication),
                PublicResult::SubmissionAccepted,
            ),
            LifecycleState::Work(Work::AuthorizedPublication) => {
                self.advance_to(LifecycleState::Published, PublicResult::Published)
            }
            LifecycleState::Work(Work::TaskOneImplementation | Work::TaskOneCorrection) => {
                self.task_one = TaskProgress::ImplementationAccepted;
                self.invalidation = match self.invalidation {
                    Invalidation::TaskOne => Invalidation::None,
                    Invalidation::TaskOneAndDependent => Invalidation::TaskTwo,
                    other => other,
                };
                self.advance_to(
                    LifecycleState::Work(Work::TaskOneReview),
                    PublicResult::SubmissionAccepted,
                )
            }
            LifecycleState::Work(Work::TaskTwoImplementation | Work::TaskTwoCorrection) => {
                self.task_two = TaskProgress::ImplementationAccepted;
                self.invalidation = Invalidation::None;
                self.advance_to(
                    LifecycleState::Work(Work::TaskTwoReview),
                    PublicResult::SubmissionAccepted,
                )
            }
            _ => self.reject(StableErrorCode::CoordinationRejected),
        }
    }

    fn accept_current_review(mut self, action: EligibleAction) -> Transition {
        if let Err(error) = self.validate_reserved(&action) {
            return self.reject(error);
        }
        match self.state {
            LifecycleState::Work(Work::PlanningReview) => self.advance_to(
                LifecycleState::Work(Work::TaskOneImplementation),
                PublicResult::ReviewAccepted,
            ),
            LifecycleState::Work(Work::TaskOneReview) => {
                self.task_one = TaskProgress::ReviewAccepted;
                let next_state = if self.has_generated_one_task_prefix() {
                    LifecycleState::Work(Work::HolisticReview)
                } else {
                    LifecycleState::Work(Work::TaskTwoImplementation)
                };
                self.advance_to(next_state, PublicResult::ReviewAccepted)
            }
            LifecycleState::Work(Work::TaskTwoReview) => {
                self.task_two = TaskProgress::ReviewAccepted;
                self.advance_to(
                    LifecycleState::Work(Work::HolisticReview),
                    PublicResult::ReviewAccepted,
                )
            }
            LifecycleState::Work(Work::HolisticReview) => self.advance_to(
                LifecycleState::Work(Work::InitiativeSprawlReview),
                PublicResult::ReviewAccepted,
            ),
            LifecycleState::Work(Work::InitiativeSprawlReview) => self.advance_to(
                LifecycleState::Work(Work::SemverClassification),
                PublicResult::ReviewAccepted,
            ),
            _ => self.reject(StableErrorCode::CoordinationRejected),
        }
    }

    fn request_current_correction(mut self, action: EligibleAction) -> Transition {
        if let Err(error) = self.validate_reserved(&action) {
            return self.reject(error);
        }
        match self.state {
            LifecycleState::Work(Work::PlanningReview) => self.advance_to(
                LifecycleState::Work(Work::Author),
                PublicResult::CorrectionRequested,
            ),
            LifecycleState::Work(Work::TaskOneReview) => {
                self.task_one = TaskProgress::Pending;
                self.advance_to(
                    LifecycleState::Work(Work::TaskOneCorrection),
                    PublicResult::CorrectionRequested,
                )
            }
            LifecycleState::Work(Work::TaskTwoReview | Work::HolisticReview) => {
                self.task_two = TaskProgress::Pending;
                self.advance_to(
                    LifecycleState::Work(Work::TaskTwoCorrection),
                    PublicResult::CorrectionRequested,
                )
            }
            _ => self.reject(StableErrorCode::CoordinationRejected),
        }
    }

    fn return_current(mut self, action: EligibleAction) -> Transition {
        if let Err(error) = self.validate_reserved(&action) {
            return self.reject(error);
        }
        self.reservation = ReservationState::Returned;
        self.wire_reservation_active = Some(false);
        self.accept(PublicResult::AssignmentReturned)
    }

    fn attest_publication(mut self) -> Transition {
        if !self.publication_is_authorized() {
            return self.reject(StableErrorCode::CoordinationRejected);
        }
        self.publication_attested = true;
        self.accept(PublicResult::PublicationAttested)
    }

    fn invalidate_from(mut self, path: Path) -> Transition {
        if !self.planning_is_accepted() {
            return self.reject(StableErrorCode::CoordinationRejected);
        }
        match path {
            Path::TaskOne => {
                self.publication_attested = false;
                self.task_one = TaskProgress::Pending;
                self.task_two = TaskProgress::Pending;
                self.invalidation = if self.has_generated_one_task_prefix() {
                    Invalidation::TaskOne
                } else {
                    Invalidation::TaskOneAndDependent
                };
                self.advance_to(
                    LifecycleState::Work(Work::TaskOneCorrection),
                    PublicResult::AssignmentsInvalidated,
                )
            }
            Path::TaskTwo if self.task_one == TaskProgress::ReviewAccepted => {
                self.publication_attested = false;
                self.task_two = TaskProgress::Pending;
                self.invalidation = Invalidation::TaskTwo;
                self.advance_to(
                    LifecycleState::Work(Work::TaskTwoCorrection),
                    PublicResult::AssignmentsInvalidated,
                )
            }
            _ => self.reject(StableErrorCode::CoordinationRejected),
        }
    }

    fn validate_current(&self, supplied: &EligibleAction) -> Result<(), StableErrorCode> {
        let Some(current) = self.current_action() else {
            return Err(StableErrorCode::CoordinationRejected);
        };
        if supplied.generation != current.generation {
            return Err(StableErrorCode::StaleGeneration);
        }
        if supplied.workspace != current.workspace
            || supplied.role != current.role
            || supplied.kind != current.kind
            || supplied.path != current.path
            || supplied.publication_assignment != current.publication_assignment
        {
            return Err(StableErrorCode::CoordinationRejected);
        }
        Ok(())
    }

    fn validate_reserved(&self, supplied: &EligibleAction) -> Result<(), StableErrorCode> {
        self.validate_current(supplied)?;
        if self.reservation != ReservationState::Reserved {
            return Err(StableErrorCode::AuthorizationDenied);
        }
        Ok(())
    }

    fn advance_to(mut self, state: LifecycleState, result: PublicResult) -> Transition {
        self.state = state;
        self.lifecycle_revision += 1;
        self.allocate_assignment_for_state(state);
        self.assignment_completed = false;
        self.reservation = if matches!(state, LifecycleState::Work(_)) {
            ReservationState::Available
        } else {
            ReservationState::None
        };
        self.wire_reservation_active = None;
        self.accept(result)
    }

    fn accept(self, result: PublicResult) -> Transition {
        Transition::Accepted(AcceptedTransition { next: self, result })
    }

    fn reject(self, code: StableErrorCode) -> Transition {
        Transition::Rejected(RejectedTransition {
            next: self,
            error: StableRejection {
                code,
                retryable: code == StableErrorCode::StaleGeneration,
            },
        })
    }

    fn observation_with_error(&self, last_error: Option<StableErrorCode>) -> PublicObservation {
        PublicObservation {
            stage: self.stage(),
            lifecycle_revision: self.lifecycle_revision,
            eligible_action: self.current_action(),
            generated_one_task_prefix: self.has_generated_one_task_prefix(),
            task_one: self.task_one.observation(),
            task_two: self.task_two.observation(),
            task_two_readiness: self.task_two_readiness(),
            reservation: self.reservation,
            wire_reservation_active: self.wire_reservation_active,
            invalidation: self.invalidation,
            cursor_effect: CursorEffect::Unchanged,
            last_error,
            publication_attested: self.publication_attested,
        }
    }

    fn stage(&self) -> OracleStage {
        match self.state {
            LifecycleState::NotStarted => OracleStage::NotStarted,
            LifecycleState::Work(Work::Author) => OracleStage::AuthoredPlanning,
            LifecycleState::Work(Work::PlanningReview) => OracleStage::PlanningReview,
            LifecycleState::Work(
                Work::TaskOneImplementation
                | Work::TaskOneCorrection
                | Work::TaskTwoImplementation
                | Work::TaskTwoCorrection,
            ) => OracleStage::Implementation,
            LifecycleState::Work(Work::TaskOneReview | Work::TaskTwoReview) => {
                OracleStage::TaskReview
            }
            LifecycleState::Work(Work::HolisticReview) => OracleStage::HolisticReview,
            LifecycleState::Work(
                Work::InitiativeSprawlReview
                | Work::SemverClassification
                | Work::GeneratedPlanningSnapshot
                | Work::AuthorizedPublication,
            ) => OracleStage::PublicationEligible,
            LifecycleState::Published => OracleStage::Published,
        }
    }

    fn current_action(&self) -> Option<EligibleAction> {
        let LifecycleState::Work(work) = self.state else {
            return None;
        };
        let (role, kind, path, publication_assignment) = match work {
            Work::Author => (Role::Coordinator, ActionKind::Author, Path::Project, None),
            Work::PlanningReview => (
                Role::Reviewer,
                ActionKind::PlanningReview,
                Path::Project,
                None,
            ),
            Work::TaskOneImplementation => {
                (Role::Worker, ActionKind::Implement, Path::TaskOne, None)
            }
            Work::TaskOneCorrection => (Role::Worker, ActionKind::Correct, Path::TaskOne, None),
            Work::TaskOneReview => (Role::Reviewer, ActionKind::TaskReview, Path::TaskOne, None),
            Work::TaskTwoImplementation => {
                (Role::Worker, ActionKind::Implement, Path::TaskTwo, None)
            }
            Work::TaskTwoCorrection => (Role::Worker, ActionKind::Correct, Path::TaskTwo, None),
            Work::TaskTwoReview => (Role::Reviewer, ActionKind::TaskReview, Path::TaskTwo, None),
            Work::HolisticReview => (
                Role::Reviewer,
                ActionKind::HolisticReview,
                Path::Cycle,
                None,
            ),
            Work::InitiativeSprawlReview => (
                Role::Reviewer,
                ActionKind::HolisticReview,
                Path::Initiative,
                Some(PublicationAssignment::InitiativeSprawlReview),
            ),
            Work::SemverClassification => (
                Role::Coordinator,
                ActionKind::Author,
                Path::Initiative,
                Some(PublicationAssignment::SemverClassification),
            ),
            Work::GeneratedPlanningSnapshot => (
                Role::Coordinator,
                ActionKind::Author,
                Path::Project,
                Some(PublicationAssignment::GeneratedPlanningSnapshot),
            ),
            Work::AuthorizedPublication => (
                Role::Coordinator,
                ActionKind::Author,
                Path::Project,
                Some(PublicationAssignment::AuthorizedPublication),
            ),
        };
        let state = if self.assignment_completed {
            WorkState::Completed
        } else {
            match self.reservation {
                ReservationState::Reserved => WorkState::Reserved,
                ReservationState::Returned => WorkState::Returned,
                ReservationState::Available | ReservationState::None => WorkState::Eligible,
            }
        };
        Some(EligibleAction {
            workspace: self.workspace.clone(),
            role,
            kind,
            path,
            generation: self
                .assignment_ledger
                .generation(&self.assignment_key(path, normalized_assignment_kind(work)))
                .expect("every live fixture assignment is allocated"),
            state,
            publication_assignment,
        })
    }

    fn bind_current_generation_from_preexecution_fact(&mut self, generation: u64) {
        let LifecycleState::Work(work) = self.state else {
            return;
        };
        let key = self.assignment_key(work_path(work), normalized_assignment_kind(work));
        self.assignment_ledger.allocations.insert(key, generation);
    }

    fn assignment_key(&self, path: Path, action: NormalizedAssignmentKind) -> AssignmentLedgerKey {
        AssignmentLedgerKey {
            workspace: self.workspace.clone(),
            path,
            action,
        }
    }

    fn allocate_assignment_for_state(&mut self, state: LifecycleState) {
        let LifecycleState::Work(work) = state else {
            return;
        };
        let path = work_path(work);
        let key = self.assignment_key(path, normalized_assignment_kind(work));
        self.assignment_ledger.allocate_new(key);
    }

    fn fixture_assignment_ledger(state: LifecycleState) -> AssignmentLedger {
        let mut ledger = AssignmentLedger::default();
        if let LifecycleState::Work(work) = state {
            ledger.allocate_new(AssignmentLedgerKey {
                workspace: FixtureWorkspace::new("fixture-workspace/matrix"),
                path: work_path(work),
                action: normalized_assignment_kind(work),
            });
        }
        ledger
    }

    fn planning_is_accepted(&self) -> bool {
        matches!(
            self.state,
            LifecycleState::Work(
                Work::TaskOneImplementation
                    | Work::TaskOneCorrection
                    | Work::TaskOneReview
                    | Work::TaskTwoImplementation
                    | Work::TaskTwoCorrection
                    | Work::TaskTwoReview
                    | Work::HolisticReview
                    | Work::InitiativeSprawlReview
                    | Work::SemverClassification
                    | Work::GeneratedPlanningSnapshot
                    | Work::AuthorizedPublication
            )
        )
    }

    fn publication_is_authorized(&self) -> bool {
        self.state == LifecycleState::Work(Work::AuthorizedPublication)
            && self.reservation == ReservationState::Reserved
            && !self.publication_attested
    }

    fn task_two_readiness(&self) -> TaskReadiness {
        if self.task_two == TaskProgress::ReviewAccepted {
            TaskReadiness::Accepted
        } else if self.task_one == TaskProgress::ReviewAccepted {
            TaskReadiness::Ready
        } else {
            TaskReadiness::Blocked
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Transition {
    Accepted(AcceptedTransition),
    Rejected(RejectedTransition),
}

impl Transition {
    pub(crate) fn result(&self) -> Option<PublicResult> {
        match self {
            Self::Accepted(accepted) => Some(accepted.result),
            Self::Rejected(_) => None,
        }
    }

    pub(crate) fn expect_accepted(self, message: &str) -> LifecycleOracle {
        match self {
            Self::Accepted(accepted) => accepted.next,
            Self::Rejected(rejected) => panic!("{message}: {:?}", rejected.error),
        }
    }

    pub(crate) fn expect_rejected(self, message: &str) -> RejectedTransition {
        match self {
            Self::Rejected(rejected) => rejected,
            Self::Accepted(accepted) => panic!("{message}: accepted as {:?}", accepted.result),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AcceptedTransition {
    next: LifecycleOracle,
    result: PublicResult,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RejectedTransition {
    next: LifecycleOracle,
    error: StableRejection,
}

impl RejectedTransition {
    pub(crate) fn next_state(&self) -> &LifecycleOracle {
        &self.next
    }

    pub(crate) fn error(&self) -> StableRejection {
        self.error
    }

    pub(crate) fn observation(&self) -> PublicObservation {
        self.next.observation_with_error(Some(self.error.code))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LifecycleState {
    NotStarted,
    Work(Work),
    Published,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProjectOrigin {
    Created,
    Imported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Work {
    Author,
    PlanningReview,
    TaskOneImplementation,
    TaskOneCorrection,
    TaskOneReview,
    TaskTwoImplementation,
    TaskTwoCorrection,
    TaskTwoReview,
    HolisticReview,
    InitiativeSprawlReview,
    SemverClassification,
    GeneratedPlanningSnapshot,
    AuthorizedPublication,
}

const fn work_path(work: Work) -> Path {
    match work {
        Work::TaskOneImplementation | Work::TaskOneCorrection | Work::TaskOneReview => {
            Path::TaskOne
        }
        Work::TaskTwoImplementation | Work::TaskTwoCorrection | Work::TaskTwoReview => {
            Path::TaskTwo
        }
        Work::HolisticReview => Path::Cycle,
        Work::InitiativeSprawlReview | Work::SemverClassification => Path::Initiative,
        Work::Author
        | Work::PlanningReview
        | Work::GeneratedPlanningSnapshot
        | Work::AuthorizedPublication => Path::Project,
    }
}

const fn normalized_assignment_kind(work: Work) -> NormalizedAssignmentKind {
    match work {
        Work::Author => NormalizedAssignmentKind::Author,
        Work::PlanningReview => NormalizedAssignmentKind::PlanningReview,
        Work::TaskOneImplementation | Work::TaskTwoImplementation => {
            NormalizedAssignmentKind::Implement
        }
        Work::TaskOneCorrection | Work::TaskTwoCorrection => NormalizedAssignmentKind::Correct,
        Work::TaskOneReview | Work::TaskTwoReview => NormalizedAssignmentKind::TaskReview,
        Work::HolisticReview => NormalizedAssignmentKind::HolisticReview,
        Work::InitiativeSprawlReview => NormalizedAssignmentKind::InitiativeSprawlReview,
        Work::SemverClassification => NormalizedAssignmentKind::SemverClassification,
        Work::GeneratedPlanningSnapshot => NormalizedAssignmentKind::GeneratedPlanningSnapshot,
        Work::AuthorizedPublication => NormalizedAssignmentKind::AuthorizedPublication,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TaskProgress {
    Pending,
    ImplementationAccepted,
    ReviewAccepted,
}

impl TaskProgress {
    fn observation(self) -> TaskObservation {
        TaskObservation {
            implementation_accepted: matches!(
                self,
                Self::ImplementationAccepted | Self::ReviewAccepted
            ),
            review_accepted: self == Self::ReviewAccepted,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Invalidation {
    None,
    TaskOne,
    TaskTwo,
    TaskOneAndDependent,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ReservationHistory {
    current: ReservationState,
    retained: Vec<WorkState>,
}

impl ReservationHistory {
    fn reachable() -> Vec<Self> {
        let available = Self {
            current: ReservationState::Available,
            retained: vec![WorkState::Eligible],
        };
        let reserved = available.after_reserve();
        let returned = reserved.after_return();
        let rereserved = returned.after_reserve();

        assert_eq!(reserved.after_reserve(), reserved);
        assert_eq!(rereserved.after_reserve(), rereserved);
        assert_eq!(rereserved.after_return(), returned);

        vec![available, reserved, returned, rereserved]
    }

    fn after_reserve(&self) -> Self {
        self.with_observation(ReservationState::Reserved, WorkState::Reserved)
    }

    fn after_return(&self) -> Self {
        self.with_observation(ReservationState::Returned, WorkState::Returned)
    }

    fn with_observation(&self, current: ReservationState, observed: WorkState) -> Self {
        let mut retained = self.retained.clone();
        if !retained.contains(&observed) {
            retained.push(observed);
        }
        Self { current, retained }
    }
}

impl Invalidation {
    fn paths(self) -> &'static [Path] {
        match self {
            Self::None => &[],
            Self::TaskOne => &[Path::TaskOne],
            Self::TaskTwo => &[Path::TaskTwo],
            Self::TaskOneAndDependent => &[Path::TaskOne, Path::TaskTwo],
        }
    }
}

#[cfg(test)]
mod normalized_path_regression_tests {
    use super::{
        AssignmentLedger, AssignmentLedgerKey, FixtureWorkspace, NormalizedAssignmentKind,
        canonical_path,
    };

    #[test]
    fn p04_c03_t01_distinct_non_task_paths_have_distinct_normalized_identity() {
        let project = canonical_path("P01").expect("fixture project path");
        let initiative = canonical_path("P01/I01").expect("fixture initiative path");
        let sequence = canonical_path("P01/I01/S01").expect("fixture sequence path");
        let cycle = canonical_path("P01/I01/S01/C01").expect("fixture cycle path");

        assert_ne!(project, initiative);
        assert_ne!(project, sequence);
        assert_ne!(project, cycle);
        assert_ne!(initiative, sequence);
        assert_ne!(initiative, cycle);
        assert_ne!(sequence, cycle);
    }

    #[test]
    fn p04_c03_t01_distinct_paths_do_not_alias_assignment_generations() {
        let workspace = FixtureWorkspace::new("fixture-workspace/path-keys");
        let mut ledger = AssignmentLedger::default();
        let key = |path| AssignmentLedgerKey {
            workspace: workspace.clone(),
            path,
            action: NormalizedAssignmentKind::Author,
        };
        let project = key(canonical_path("P01").expect("fixture project path"));
        let initiative = key(canonical_path("P01/I01").expect("fixture initiative path"));
        let sequence = key(canonical_path("P01/I01/S01").expect("fixture sequence path"));
        let cycle = key(canonical_path("P01/I01/S01/C01").expect("fixture cycle path"));

        assert_eq!(ledger.allocate_new(project.clone()), 1);
        assert_eq!(ledger.allocate_new(initiative.clone()), 1);
        assert_eq!(ledger.allocate_new(sequence.clone()), 1);
        assert_eq!(ledger.allocate_new(cycle.clone()), 1);
        assert_eq!(ledger.len(), 4);
        assert_eq!(ledger.generation(&project), Some(1));
        assert_eq!(ledger.generation(&initiative), Some(1));
        assert_eq!(ledger.generation(&sequence), Some(1));
        assert_eq!(ledger.generation(&cycle), Some(1));
    }
}
