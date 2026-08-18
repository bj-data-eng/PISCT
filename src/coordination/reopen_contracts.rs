use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

use serde::{Deserialize, Serialize};

use super::{
    domain::{Title, WorkspaceIncarnationId, WorkspaceProvenanceKey},
    path::{EntityKind, HierarchyPath},
    role::{
        AssignmentStateInput,
        direct_reopen_contract::{
            CoordinatorReopenRequest, CoordinatorReopenResult, DirectReopenKind,
            DirectReopenOperation, InvalidatedReviewView, MAX_REOPEN_CLOSURE_ROWS,
            MAX_REOPEN_PAYLOAD_BYTES, MAX_REOPEN_REASON_BYTES, OpenedReconciliationView,
            ReconciliationState, ReopenFailureCode, ReseededActionState, ReseededActionView,
        },
    },
    sha256,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ReopenModelError {
    InvalidPath {
        field: &'static str,
        path: String,
    },
    WrongKind {
        field: &'static str,
        path: String,
    },
    ZeroValue {
        field: &'static str,
    },
    ValueTooLarge {
        field: &'static str,
    },
    GenerationOverflow,
    InvalidText {
        field: &'static str,
    },
    TextTooLong {
        field: &'static str,
        maximum: usize,
    },
    InvalidDigest {
        field: &'static str,
    },
    EmptyIdentity {
        field: &'static str,
    },
    TooManyRows {
        field: &'static str,
        maximum: usize,
    },
    Duplicate {
        field: &'static str,
        value: String,
    },
    IncompleteClosure {
        field: &'static str,
        path: String,
    },
    UnexpectedClosure {
        field: &'static str,
        path: String,
    },
    MismatchedClosure {
        field: &'static str,
    },
    CoordinationRejected,
    StaleGeneration,
    ReopenUnavailable,
    RequestTooLarge {
        observed: usize,
    },
    ResponseTooLarge {
        observed: usize,
    },
    BackendError,
    CorruptLedger,
    MissingSequenceDeclaration {
        path: String,
    },
    SequenceTargetNotEditable {
        path: String,
        currentness: SequenceDeclarationState,
    },
}

impl ReopenModelError {
    pub(super) const fn failure_code(&self) -> ReopenFailureCode {
        match self {
            Self::CoordinationRejected => ReopenFailureCode::CoordinationRejected,
            Self::StaleGeneration => ReopenFailureCode::StaleGeneration,
            Self::ReopenUnavailable => ReopenFailureCode::ReopenUnavailable,
            Self::RequestTooLarge { .. } => ReopenFailureCode::RequestTooLarge,
            Self::ResponseTooLarge { .. } => ReopenFailureCode::ResponseTooLarge,
            Self::BackendError => ReopenFailureCode::BackendError,
            Self::CorruptLedger => ReopenFailureCode::CorruptLedger,
            Self::InvalidPath { .. }
            | Self::WrongKind { .. }
            | Self::ZeroValue { .. }
            | Self::ValueTooLarge { .. }
            | Self::GenerationOverflow
            | Self::InvalidText { .. }
            | Self::TextTooLong { .. }
            | Self::InvalidDigest { .. }
            | Self::EmptyIdentity { .. }
            | Self::TooManyRows { .. }
            | Self::Duplicate { .. }
            | Self::IncompleteClosure { .. }
            | Self::UnexpectedClosure { .. }
            | Self::MismatchedClosure { .. }
            | Self::MissingSequenceDeclaration { .. }
            | Self::SequenceTargetNotEditable { .. } => ReopenFailureCode::InvalidInput,
        }
    }

    pub(super) const fn retryable(&self) -> bool {
        matches!(
            self.failure_code(),
            ReopenFailureCode::StaleGeneration
                | ReopenFailureCode::ReopenUnavailable
                | ReopenFailureCode::BackendError
        )
    }
}

impl fmt::Display for ReopenModelError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPath { field, path } => write!(formatter, "invalid {field} path '{path}'"),
            Self::WrongKind { field, path } => {
                write!(
                    formatter,
                    "{field} '{path}' has an inapplicable hierarchy kind"
                )
            }
            Self::ZeroValue { field } => write!(formatter, "{field} must be positive"),
            Self::ValueTooLarge { field } => write!(formatter, "{field} exceeds i64::MAX"),
            Self::GenerationOverflow => formatter.write_str("reopen generation is exhausted"),
            Self::InvalidText { field } => write!(formatter, "{field} is not normalized text"),
            Self::TextTooLong { field, maximum } => {
                write!(formatter, "{field} exceeds {maximum} UTF-8 bytes")
            }
            Self::InvalidDigest { field } => write!(formatter, "{field} is not a canonical digest"),
            Self::EmptyIdentity { field } => write!(formatter, "{field} must not be empty"),
            Self::TooManyRows { field, maximum } => {
                write!(formatter, "{field} exceeds its {maximum}-row bound")
            }
            Self::Duplicate { field, value } => {
                write!(formatter, "{field} contains duplicate '{value}'")
            }
            Self::IncompleteClosure { field, path } => {
                write!(formatter, "{field} omits required path '{path}'")
            }
            Self::UnexpectedClosure { field, path } => {
                write!(formatter, "{field} contains unaffected path '{path}'")
            }
            Self::MismatchedClosure { field } => {
                write!(
                    formatter,
                    "{field} invalidation and reseed rows do not match"
                )
            }
            Self::CoordinationRejected => {
                formatter.write_str("reopen request was replayed with conflicting content")
            }
            Self::StaleGeneration => formatter.write_str("reopen generation is stale"),
            Self::ReopenUnavailable => formatter.write_str("direct reopen is unavailable"),
            Self::RequestTooLarge { observed } => write!(
                formatter,
                "normalized reopen request is {observed} bytes; maximum is {MAX_REOPEN_PAYLOAD_BYTES}"
            ),
            Self::ResponseTooLarge { observed } => write!(
                formatter,
                "complete reopen result is {observed} bytes; maximum is {MAX_REOPEN_PAYLOAD_BYTES}"
            ),
            Self::BackendError => formatter.write_str("reopen backend failed before commit"),
            Self::CorruptLedger => formatter.write_str("reopen receipt or projection is corrupt"),
            Self::MissingSequenceDeclaration { path } => {
                write!(formatter, "sequence basis has no declaration '{path}'")
            }
            Self::SequenceTargetNotEditable { path, currentness } => write!(
                formatter,
                "sequence target '{path}' is {currentness} and cannot be changed through sequence reopen"
            ),
        }
    }
}

impl std::error::Error for ReopenModelError {}

impl DirectReopenKind {
    fn for_path(path: &HierarchyPath) -> Self {
        match path.kind() {
            EntityKind::Project => Self::Project,
            EntityKind::Initiative => Self::Initiative,
            EntityKind::Sequence => Self::Sequence,
            EntityKind::Cycle => Self::Cycle,
            EntityKind::Task => Self::Task,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ReopenDocumentPhase {
    Closed,
    Authoring,
    OpenReconciliation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ReclosurePhase {
    PlanningReview,
    TaskImplementation,
    TaskReview,
    CycleReview,
    InitiativeReview,
    ProjectReview,
    ProjectGeneration,
    Publication,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ClosureCurrentness {
    Current,
    Invalidated,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ReopenCurrentness {
    selected_document: ClosureCurrentness,
    affected_reviews: ClosureCurrentness,
    retained_siblings: ClosureCurrentness,
    project_generation: ClosureCurrentness,
    publication: ClosureCurrentness,
}

impl ReopenCurrentness {
    const fn selective() -> Self {
        Self {
            selected_document: ClosureCurrentness::Current,
            affected_reviews: ClosureCurrentness::Invalidated,
            retained_siblings: ClosureCurrentness::Current,
            project_generation: ClosureCurrentness::Invalidated,
            publication: ClosureCurrentness::Invalidated,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct NormalizedReopenCommand {
    path: HierarchyPath,
    kind: DirectReopenKind,
    expected_generation: u64,
    reason: String,
    from_phase: ReopenDocumentPhase,
    to_phase: ReopenDocumentPhase,
    command_digest: String,
}

impl NormalizedReopenCommand {
    pub(super) fn normalize(authored: CoordinatorReopenRequest) -> Result<Self, ReopenModelError> {
        let path = parse_path("path", &authored.path)?;
        positive("expected_generation", authored.expected_generation)?;
        let reason = Title::normalize(authored.reason)
            .map_err(|_| ReopenModelError::InvalidText { field: "reason" })?;
        if reason.as_str().len() > MAX_REOPEN_REASON_BYTES {
            return Err(ReopenModelError::TextTooLong {
                field: "reason",
                maximum: MAX_REOPEN_REASON_BYTES,
            });
        }
        let kind = DirectReopenKind::for_path(&path);
        #[derive(Serialize)]
        struct CommandBasis<'a> {
            path: &'a HierarchyPath,
            expected_generation: u64,
            reason: &'a str,
        }
        let encoded = serde_json::to_vec(&CommandBasis {
            path: &path,
            expected_generation: authored.expected_generation,
            reason: reason.as_str(),
        })
        .expect("normalized reopen command serialization cannot fail");
        if encoded.len() > MAX_REOPEN_PAYLOAD_BYTES {
            return Err(ReopenModelError::RequestTooLarge {
                observed: encoded.len(),
            });
        }
        Ok(Self {
            path,
            kind,
            expected_generation: authored.expected_generation,
            reason: reason.as_str().to_owned(),
            from_phase: ReopenDocumentPhase::Closed,
            to_phase: ReopenDocumentPhase::Authoring,
            command_digest: sha256::digest_hex(&encoded),
        })
    }

    pub(super) const fn kind(&self) -> DirectReopenKind {
        self.kind
    }

    pub(super) const fn expected_generation(&self) -> u64 {
        self.expected_generation
    }

    pub(super) fn command_digest(&self) -> &str {
        &self.command_digest
    }

    pub(super) fn path(&self) -> &HierarchyPath {
        &self.path
    }

    pub(super) fn reason(&self) -> &str {
        &self.reason
    }

    pub(super) fn reclosure_phases(&self) -> &'static [ReclosurePhase] {
        const FULL: &[ReclosurePhase] = &[
            ReclosurePhase::PlanningReview,
            ReclosurePhase::TaskImplementation,
            ReclosurePhase::TaskReview,
            ReclosurePhase::CycleReview,
            ReclosurePhase::InitiativeReview,
            ReclosurePhase::ProjectReview,
            ReclosurePhase::ProjectGeneration,
            ReclosurePhase::Publication,
        ];
        const SEQUENCE: &[ReclosurePhase] = &[
            ReclosurePhase::PlanningReview,
            ReclosurePhase::InitiativeReview,
            ReclosurePhase::ProjectReview,
            ReclosurePhase::ProjectGeneration,
            ReclosurePhase::Publication,
        ];
        match self.kind {
            DirectReopenKind::Sequence => SEQUENCE,
            DirectReopenKind::Project
            | DirectReopenKind::Initiative
            | DirectReopenKind::Cycle
            | DirectReopenKind::Task => FULL,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct OpenedReconciliation {
    path: HierarchyPath,
    document_generation: u64,
}

impl OpenedReconciliation {
    pub(super) fn new(path: &str, document_generation: u64) -> Result<Self, ReopenModelError> {
        positive("document_generation", document_generation)?;
        let path = parse_path("opened_reconciliation.path", path)?;
        if !matches!(
            path.kind(),
            EntityKind::Project | EntityKind::Initiative | EntityKind::Cycle
        ) {
            return Err(ReopenModelError::WrongKind {
                field: "opened_reconciliation.path",
                path: path.to_string(),
            });
        }
        Ok(Self {
            path,
            document_generation,
        })
    }

    fn into_view(self) -> OpenedReconciliationView {
        OpenedReconciliationView {
            path: self.path.to_string(),
            document_generation: self.document_generation,
            state: ReconciliationState::OpenReconciliation,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct InvalidatedReview {
    path: HierarchyPath,
    action_generation: u64,
    action_id: String,
    receipt_id: Option<String>,
    prior_state: AssignmentStateInput,
}

impl InvalidatedReview {
    pub(super) fn new(
        path: &str,
        action_generation: u64,
        action_id: &str,
        receipt_id: Option<&str>,
    ) -> Result<Self, ReopenModelError> {
        Self::with_state(
            path,
            action_generation,
            action_id,
            receipt_id,
            AssignmentStateInput::Accepted,
        )
    }

    pub(super) fn with_state(
        path: &str,
        action_generation: u64,
        action_id: &str,
        receipt_id: Option<&str>,
        prior_state: AssignmentStateInput,
    ) -> Result<Self, ReopenModelError> {
        positive("action_generation", action_generation)?;
        Ok(Self {
            path: parse_path("invalidated_reviews.path", path)?,
            action_generation,
            action_id: identity("action_id", action_id)?,
            receipt_id: receipt_id
                .map(|value| identity("receipt_id", value))
                .transpose()?,
            prior_state,
        })
    }

    fn key(&self) -> (&HierarchyPath, u64, &str) {
        (&self.path, self.action_generation, &self.action_id)
    }

    pub(super) const fn path(&self) -> &HierarchyPath {
        &self.path
    }

    pub(super) fn receipt_id(&self) -> Option<&str> {
        self.receipt_id.as_deref()
    }

    fn into_view(self) -> InvalidatedReviewView {
        InvalidatedReviewView {
            path: self.path.to_string(),
            action_generation: self.action_generation,
            action_id: self.action_id,
            receipt_id: self.receipt_id,
            prior_state: self.prior_state,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ReseededAction {
    path: HierarchyPath,
    action_generation: u64,
    action_id: String,
    waits_for: Vec<String>,
}

impl ReseededAction {
    pub(super) fn new(
        path: &str,
        action_generation: u64,
        action_id: &str,
        mut waits_for: Vec<String>,
    ) -> Result<Self, ReopenModelError> {
        positive("action_generation", action_generation)?;
        if waits_for.len() > MAX_REOPEN_CLOSURE_ROWS {
            return Err(ReopenModelError::TooManyRows {
                field: "reseeded_actions.waits_for",
                maximum: MAX_REOPEN_CLOSURE_ROWS,
            });
        }
        let mut seen = BTreeSet::new();
        for prerequisite in &waits_for {
            identity("waits_for", prerequisite)?;
            if !seen.insert(prerequisite) {
                return Err(ReopenModelError::Duplicate {
                    field: "reseeded_actions.waits_for",
                    value: prerequisite.clone(),
                });
            }
        }
        waits_for.sort();
        Ok(Self {
            path: parse_path("reseeded_actions.path", path)?,
            action_generation,
            action_id: identity("action_id", action_id)?,
            waits_for,
        })
    }

    fn key(&self) -> (&HierarchyPath, u64, &str) {
        (&self.path, self.action_generation, &self.action_id)
    }

    fn into_view(self) -> ReseededActionView {
        ReseededActionView {
            path: self.path.to_string(),
            action_generation: self.action_generation,
            action_id: self.action_id,
            state: ReseededActionState::Pending,
            waits_for: self.waits_for,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SelectiveReopenClosure {
    result: CoordinatorReopenResult,
    result_digest: String,
    currentness: ReopenCurrentness,
}

impl SelectiveReopenClosure {
    pub(super) fn close(
        command: &NormalizedReopenCommand,
        to_generation: u64,
        workspace_cursor: u64,
        mut opened_reconciliation: Vec<OpenedReconciliation>,
        mut invalidated_reviews: Vec<InvalidatedReview>,
        mut reseeded_actions: Vec<ReseededAction>,
        retained_sibling_receipt_count: u64,
    ) -> Result<Self, ReopenModelError> {
        cursor("workspace_cursor", workspace_cursor)?;
        cursor(
            "retained_sibling_receipt_count",
            retained_sibling_receipt_count,
        )?;
        let expected_to = command
            .expected_generation
            .checked_add(1)
            .ok_or(ReopenModelError::GenerationOverflow)?;
        positive("to_generation", to_generation)?;
        if to_generation != expected_to {
            return Err(ReopenModelError::StaleGeneration);
        }
        bounded_rows("opened_reconciliation", opened_reconciliation.len())?;
        bounded_rows("invalidated_reviews", invalidated_reviews.len())?;
        bounded_rows("reseeded_actions", reseeded_actions.len())?;

        opened_reconciliation.sort_by(|left, right| left.path.cmp(&right.path));
        reject_duplicate_paths("opened_reconciliation", &opened_reconciliation, |row| {
            &row.path
        })?;
        let expected_opened = reconciliation_ancestors(&command.path);
        let observed_opened = opened_reconciliation
            .iter()
            .map(|row| row.path.clone())
            .collect::<Vec<_>>();
        validate_exact_paths("opened_reconciliation", &expected_opened, &observed_opened)?;

        invalidated_reviews.sort_by(|left, right| left.key().cmp(&right.key()));
        reject_duplicate_keys(
            "invalidated_reviews",
            invalidated_reviews.iter().map(InvalidatedReview::key),
        )?;
        reseeded_actions.sort_by(|left, right| left.key().cmp(&right.key()));
        reject_duplicate_keys(
            "reseeded_actions",
            reseeded_actions.iter().map(ReseededAction::key),
        )?;

        let affected_paths = affected_review_paths(&command.path);
        let invalidated_counts = closure_path_counts(
            "invalidated_reviews",
            &affected_paths,
            invalidated_reviews.iter().map(|row| &row.path),
        )?;
        let reseeded_counts = closure_path_counts(
            "reseeded_actions",
            &affected_paths,
            reseeded_actions.iter().map(|row| &row.path),
        )?;
        if invalidated_counts != reseeded_counts {
            return Err(ReopenModelError::MismatchedClosure {
                field: "review/action closure",
            });
        }

        let result = CoordinatorReopenResult {
            operation: DirectReopenOperation::Reopened,
            path: command.path.to_string(),
            kind: command.kind,
            from_generation: command.expected_generation,
            to_generation,
            project_path: project_path(&command.path).to_string(),
            workspace_cursor,
            opened_reconciliation: opened_reconciliation
                .into_iter()
                .map(OpenedReconciliation::into_view)
                .collect(),
            invalidated_reviews: invalidated_reviews
                .into_iter()
                .map(InvalidatedReview::into_view)
                .collect(),
            reseeded_actions: reseeded_actions
                .into_iter()
                .map(ReseededAction::into_view)
                .collect(),
            retained_sibling_receipt_count,
        };
        let encoded = serde_json::to_vec(&result)
            .expect("complete normalized reopen result serialization cannot fail");
        if encoded.len() > MAX_REOPEN_PAYLOAD_BYTES {
            return Err(ReopenModelError::ResponseTooLarge {
                observed: encoded.len(),
            });
        }
        Ok(Self {
            result,
            result_digest: sha256::digest_hex(&encoded),
            currentness: ReopenCurrentness::selective(),
        })
    }

    pub(super) const fn source_generation(&self) -> u64 {
        self.result.from_generation
    }

    pub(super) const fn to_generation(&self) -> u64 {
        self.result.to_generation
    }

    pub(super) const fn retained_sibling_receipt_count(&self) -> u64 {
        self.result.retained_sibling_receipt_count
    }

    pub(super) fn opened_paths(&self) -> Vec<&str> {
        self.result
            .opened_reconciliation
            .iter()
            .map(|row| row.path.as_str())
            .collect()
    }

    pub(super) fn invalidated_paths(&self) -> Vec<&str> {
        self.result
            .invalidated_reviews
            .iter()
            .map(|row| row.path.as_str())
            .collect()
    }

    pub(super) fn result_digest(&self) -> &str {
        &self.result_digest
    }

    pub(super) const fn result(&self) -> &CoordinatorReopenResult {
        &self.result
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StoredReopenReceipt {
    receipt_id: String,
    actor_workspace: WorkspaceProvenanceKey,
    target_workspace: WorkspaceProvenanceKey,
    workspace_incarnation: WorkspaceIncarnationId,
    command_digest: String,
    result_digest: String,
    command: NormalizedReopenCommand,
    result: CoordinatorReopenResult,
}

impl StoredReopenReceipt {
    pub(super) fn bind(
        receipt_id: &str,
        actor_workspace: WorkspaceProvenanceKey,
        target_workspace: WorkspaceProvenanceKey,
        workspace_incarnation: WorkspaceIncarnationId,
        command: NormalizedReopenCommand,
        closure: SelectiveReopenClosure,
    ) -> Result<Self, ReopenModelError> {
        Ok(Self {
            receipt_id: identity("receipt_id", receipt_id)?,
            actor_workspace,
            target_workspace,
            workspace_incarnation,
            command_digest: command.command_digest.clone(),
            result_digest: closure.result_digest.clone(),
            command,
            result: closure.result,
        })
    }

    pub(super) fn validate(&self) -> Result<(), ReopenModelError> {
        let command = NormalizedReopenCommand::normalize(CoordinatorReopenRequest {
            path: self.command.path.to_string(),
            expected_generation: self.command.expected_generation,
            reason: self.command.reason.clone(),
        })?;
        if command != self.command || self.command_digest != command.command_digest {
            return Err(ReopenModelError::CorruptLedger);
        }
        let opened = self
            .result
            .opened_reconciliation
            .iter()
            .map(|row| OpenedReconciliation::new(&row.path, row.document_generation))
            .collect::<Result<Vec<_>, _>>()?;
        let invalidated = self
            .result
            .invalidated_reviews
            .iter()
            .map(|row| {
                InvalidatedReview::with_state(
                    &row.path,
                    row.action_generation,
                    &row.action_id,
                    row.receipt_id.as_deref(),
                    row.prior_state,
                )
            })
            .collect::<Result<Vec<_>, _>>()?;
        let reseeded = self
            .result
            .reseeded_actions
            .iter()
            .map(|row| {
                ReseededAction::new(
                    &row.path,
                    row.action_generation,
                    &row.action_id,
                    row.waits_for.clone(),
                )
            })
            .collect::<Result<Vec<_>, _>>()?;
        let closure = SelectiveReopenClosure::close(
            &command,
            self.result.to_generation,
            self.result.workspace_cursor,
            opened,
            invalidated,
            reseeded,
            self.result.retained_sibling_receipt_count,
        )?;
        if closure.result != self.result
            || closure.result_digest != self.result_digest
            || self.result.operation != DirectReopenOperation::Reopened
            || self.result.kind != command.kind
            || self.result.from_generation != command.expected_generation
        {
            return Err(ReopenModelError::CorruptLedger);
        }
        Ok(())
    }

    pub(super) fn receipt_id(&self) -> &str {
        &self.receipt_id
    }

    pub(super) const fn actor_workspace(&self) -> &WorkspaceProvenanceKey {
        &self.actor_workspace
    }

    pub(super) const fn target_workspace(&self) -> &WorkspaceProvenanceKey {
        &self.target_workspace
    }

    pub(super) const fn workspace_incarnation(&self) -> &WorkspaceIncarnationId {
        &self.workspace_incarnation
    }

    pub(super) const fn command(&self) -> &NormalizedReopenCommand {
        &self.command
    }

    pub(super) const fn result(&self) -> &CoordinatorReopenResult {
        &self.result
    }

    pub(super) fn result_digest(&self) -> &str {
        &self.result_digest
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum SequenceDeclarationState {
    FutureUnmaterialized,
    Materialized,
    Removed,
}

impl fmt::Display for SequenceDeclarationState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::FutureUnmaterialized => "future_unmaterialized",
            Self::Materialized => "materialized",
            Self::Removed => "removed",
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SequenceDeclarationCurrentness {
    path: HierarchyPath,
    state: SequenceDeclarationState,
}

impl SequenceDeclarationCurrentness {
    pub(super) fn future(path: &str) -> Result<Self, ReopenModelError> {
        Self::new(path, SequenceDeclarationState::FutureUnmaterialized)
    }

    pub(super) fn materialized(path: &str) -> Result<Self, ReopenModelError> {
        Self::new(path, SequenceDeclarationState::Materialized)
    }

    pub(super) fn removed(path: &str) -> Result<Self, ReopenModelError> {
        Self::new(path, SequenceDeclarationState::Removed)
    }

    fn new(path: &str, state: SequenceDeclarationState) -> Result<Self, ReopenModelError> {
        let path = parse_path("declaration.path", path)?;
        if path.kind() != EntityKind::Cycle {
            return Err(ReopenModelError::WrongKind {
                field: "declaration.path",
                path: path.to_string(),
            });
        }
        Ok(Self { path, state })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct SequenceEditableBasis {
    sequence_path: HierarchyPath,
    generation: u64,
    reviewed_graph_digest: String,
    declarations: BTreeMap<HierarchyPath, SequenceDeclarationState>,
}

impl SequenceEditableBasis {
    pub(super) fn copy_reviewed(
        sequence_path: &str,
        generation: u64,
        reviewed_graph_digest: String,
        declarations: Vec<SequenceDeclarationCurrentness>,
    ) -> Result<Self, ReopenModelError> {
        let sequence_path = parse_path("sequence_path", sequence_path)?;
        if sequence_path.kind() != EntityKind::Sequence {
            return Err(ReopenModelError::WrongKind {
                field: "sequence_path",
                path: sequence_path.to_string(),
            });
        }
        positive("sequence generation", generation)?;
        let reviewed_graph_digest = digest("reviewed_graph_digest", reviewed_graph_digest)?;
        if declarations.is_empty() {
            return Err(ReopenModelError::IncompleteClosure {
                field: "sequence declarations",
                path: sequence_path.to_string(),
            });
        }
        if declarations.len() > 256 {
            return Err(ReopenModelError::TooManyRows {
                field: "sequence declarations",
                maximum: 256,
            });
        }
        let mut by_path = BTreeMap::new();
        for declaration in declarations {
            if declaration.path.parent().as_ref() != Some(&sequence_path) {
                return Err(ReopenModelError::UnexpectedClosure {
                    field: "sequence declarations",
                    path: declaration.path.to_string(),
                });
            }
            if by_path
                .insert(declaration.path.clone(), declaration.state)
                .is_some()
            {
                return Err(ReopenModelError::Duplicate {
                    field: "sequence declarations",
                    value: declaration.path.to_string(),
                });
            }
        }
        Ok(Self {
            sequence_path,
            generation,
            reviewed_graph_digest,
            declarations: by_path,
        })
    }

    pub(super) fn require_editable_target(&self, path: &str) -> Result<(), ReopenModelError> {
        let path = parse_path("sequence edit target", path)?;
        if path.kind() != EntityKind::Cycle || path.parent().as_ref() != Some(&self.sequence_path) {
            return Err(ReopenModelError::WrongKind {
                field: "sequence edit target",
                path: path.to_string(),
            });
        }
        let currentness = self.declarations.get(&path).copied().ok_or_else(|| {
            ReopenModelError::MissingSequenceDeclaration {
                path: path.to_string(),
            }
        })?;
        if currentness != SequenceDeclarationState::FutureUnmaterialized {
            return Err(ReopenModelError::SequenceTargetNotEditable {
                path: path.to_string(),
                currentness,
            });
        }
        Ok(())
    }

    pub(super) fn require_editable_edge(
        &self,
        cycle_path: &str,
        depends_on: &str,
    ) -> Result<(), ReopenModelError> {
        self.require_editable_target(cycle_path)?;
        let depends_on = parse_path("sequence edge predecessor", depends_on)?;
        if depends_on.kind() != EntityKind::Cycle
            || depends_on.parent().as_ref() != Some(&self.sequence_path)
        {
            return Err(ReopenModelError::WrongKind {
                field: "sequence edge predecessor",
                path: depends_on.to_string(),
            });
        }
        match self.declarations.get(&depends_on) {
            Some(
                SequenceDeclarationState::FutureUnmaterialized
                | SequenceDeclarationState::Materialized,
            ) => Ok(()),
            Some(SequenceDeclarationState::Removed) | None => {
                Err(ReopenModelError::MissingSequenceDeclaration {
                    path: depends_on.to_string(),
                })
            }
        }
    }
}

fn reconciliation_ancestors(path: &HierarchyPath) -> Vec<HierarchyPath> {
    let mut current = path.parent();
    let mut ancestors = Vec::new();
    while let Some(path) = current {
        if matches!(
            path.kind(),
            EntityKind::Project | EntityKind::Initiative | EntityKind::Cycle
        ) {
            ancestors.push(path.clone());
        }
        current = path.parent();
    }
    ancestors.sort();
    ancestors
}

fn affected_review_paths(path: &HierarchyPath) -> BTreeSet<HierarchyPath> {
    let mut affected = reconciliation_ancestors(path)
        .into_iter()
        .collect::<BTreeSet<_>>();
    if path.kind() != EntityKind::Sequence {
        affected.insert(path.clone());
    }
    affected
}

fn project_path(path: &HierarchyPath) -> HierarchyPath {
    let mut project = path.clone();
    while let Some(parent) = project.parent() {
        project = parent;
    }
    project
}

fn closure_path_counts<'a>(
    field: &'static str,
    affected: &BTreeSet<HierarchyPath>,
    paths: impl Iterator<Item = &'a HierarchyPath>,
) -> Result<BTreeMap<HierarchyPath, usize>, ReopenModelError> {
    let mut counts = BTreeMap::new();
    for path in paths {
        if !affected.contains(path) {
            return Err(ReopenModelError::UnexpectedClosure {
                field,
                path: path.to_string(),
            });
        }
        *counts.entry(path.clone()).or_insert(0) += 1;
    }
    for path in affected {
        if !counts.contains_key(path) {
            return Err(ReopenModelError::IncompleteClosure {
                field,
                path: path.to_string(),
            });
        }
    }
    Ok(counts)
}

fn validate_exact_paths(
    field: &'static str,
    expected: &[HierarchyPath],
    observed: &[HierarchyPath],
) -> Result<(), ReopenModelError> {
    for path in expected {
        if !observed.contains(path) {
            return Err(ReopenModelError::IncompleteClosure {
                field,
                path: path.to_string(),
            });
        }
    }
    for path in observed {
        if !expected.contains(path) {
            return Err(ReopenModelError::UnexpectedClosure {
                field,
                path: path.to_string(),
            });
        }
    }
    Ok(())
}

fn reject_duplicate_paths<T>(
    field: &'static str,
    rows: &[T],
    path: impl Fn(&T) -> &HierarchyPath,
) -> Result<(), ReopenModelError> {
    for pair in rows.windows(2) {
        if path(&pair[0]) == path(&pair[1]) {
            return Err(ReopenModelError::Duplicate {
                field,
                value: path(&pair[0]).to_string(),
            });
        }
    }
    Ok(())
}

fn reject_duplicate_keys<'a>(
    field: &'static str,
    keys: impl Iterator<Item = (&'a HierarchyPath, u64, &'a str)>,
) -> Result<(), ReopenModelError> {
    let mut prior: Option<(HierarchyPath, u64, String)> = None;
    for (path, generation, action_id) in keys {
        let current = (path.clone(), generation, action_id.to_owned());
        if prior.as_ref() == Some(&current) {
            return Err(ReopenModelError::Duplicate {
                field,
                value: format!("{path}/a{generation}:{action_id}"),
            });
        }
        prior = Some(current);
    }
    Ok(())
}

fn parse_path(field: &'static str, authored: &str) -> Result<HierarchyPath, ReopenModelError> {
    HierarchyPath::parse(authored).map_err(|_| ReopenModelError::InvalidPath {
        field,
        path: authored.to_owned(),
    })
}

fn positive(field: &'static str, value: u64) -> Result<(), ReopenModelError> {
    if value == 0 {
        Err(ReopenModelError::ZeroValue { field })
    } else {
        cursor(field, value)
    }
}

fn cursor(field: &'static str, value: u64) -> Result<(), ReopenModelError> {
    if value > i64::MAX as u64 {
        Err(ReopenModelError::ValueTooLarge { field })
    } else {
        Ok(())
    }
}

fn bounded_rows(field: &'static str, observed: usize) -> Result<(), ReopenModelError> {
    if observed > MAX_REOPEN_CLOSURE_ROWS {
        Err(ReopenModelError::TooManyRows {
            field,
            maximum: MAX_REOPEN_CLOSURE_ROWS,
        })
    } else {
        Ok(())
    }
}

fn identity(field: &'static str, authored: &str) -> Result<String, ReopenModelError> {
    if authored.is_empty() {
        Err(ReopenModelError::EmptyIdentity { field })
    } else {
        Ok(authored.to_owned())
    }
}

fn digest(field: &'static str, authored: String) -> Result<String, ReopenModelError> {
    let valid = authored.strip_prefix("sha256:").is_some_and(|hex| {
        hex.len() == 64
            && hex
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    });
    if valid {
        Ok(authored)
    } else {
        Err(ReopenModelError::InvalidDigest { field })
    }
}

#[cfg(test)]
mod tests {
    use crate::coordination::role::direct_reopen_contract::{
        CoordinatorReopenRequest, DirectReopenKind, MAX_REOPEN_REASON_BYTES,
    };

    #[test]
    fn direct_reopen_contract_closes_pisct_union_and_bounds() {
        for (path, kind) in [
            ("P01", DirectReopenKind::Project),
            ("P01/I01", DirectReopenKind::Initiative),
            ("P01/I01/S01", DirectReopenKind::Sequence),
            ("P01/I01/S01/C01", DirectReopenKind::Cycle),
            ("P01/I01/S01/C01/T01", DirectReopenKind::Task),
        ] {
            let request = CoordinatorReopenRequest {
                path: path.to_owned(),
                expected_generation: 1,
                reason: "Reuse this exact document".to_owned(),
            };
            let command = super::NormalizedReopenCommand::normalize(request)
                .expect("every PISCT kind is directly reopenable");
            assert_eq!(command.kind(), kind);
            assert_eq!(
                command.reclosure_phases().last(),
                Some(&super::ReclosurePhase::Publication)
            );
        }

        let sequence = super::NormalizedReopenCommand::normalize(CoordinatorReopenRequest {
            path: "P01/I01/S01".to_owned(),
            expected_generation: 3,
            reason: "Reuse future declarations".to_owned(),
        })
        .expect("sequence reopen");
        assert_eq!(
            sequence.reclosure_phases(),
            [
                super::ReclosurePhase::PlanningReview,
                super::ReclosurePhase::InitiativeReview,
                super::ReclosurePhase::ProjectReview,
                super::ReclosurePhase::ProjectGeneration,
                super::ReclosurePhase::Publication,
            ]
        );

        let zero = serde_json::from_value::<CoordinatorReopenRequest>(serde_json::json!({
            "path": "P01/I01/S01/C01/T01",
            "expected_generation": 0,
            "reason": "reuse"
        }));
        assert!(zero.is_err());
        let oversized = CoordinatorReopenRequest {
            path: "P01/I01/S01/C01/T01".to_owned(),
            expected_generation: 1,
            reason: "x".repeat(MAX_REOPEN_REASON_BYTES + 1),
        };
        assert!(super::NormalizedReopenCommand::normalize(oversized).is_err());
        assert!(
            serde_json::from_value::<CoordinatorReopenRequest>(serde_json::json!({
                "path": "P01",
                "expected_generation": 1,
                "reason": "reuse",
                "unexpected": true
            }))
            .is_err()
        );
        assert!(
            serde_json::from_value::<CoordinatorReopenRequest>(serde_json::json!({
                "path": "P01",
                "expected_generation": u64::MAX,
                "reason": "reuse"
            }))
            .is_err()
        );

        let normalized = super::NormalizedReopenCommand::normalize(CoordinatorReopenRequest {
            path: "P01".to_owned(),
            expected_generation: 1,
            reason: "reuse".to_owned(),
        })
        .expect("normalized reason");
        let padded = super::NormalizedReopenCommand::normalize(CoordinatorReopenRequest {
            path: "P01".to_owned(),
            expected_generation: 1,
            reason: "  reuse  ".to_owned(),
        })
        .expect("equivalent authored reason");
        assert_eq!(normalized.command_digest(), padded.command_digest());

        for (error, code, retryable) in [
            (
                super::ReopenModelError::CoordinationRejected,
                super::ReopenFailureCode::CoordinationRejected,
                false,
            ),
            (
                super::ReopenModelError::StaleGeneration,
                super::ReopenFailureCode::StaleGeneration,
                true,
            ),
            (
                super::ReopenModelError::ReopenUnavailable,
                super::ReopenFailureCode::ReopenUnavailable,
                true,
            ),
            (
                super::ReopenModelError::RequestTooLarge {
                    observed: 1_048_577,
                },
                super::ReopenFailureCode::RequestTooLarge,
                false,
            ),
            (
                super::ReopenModelError::ResponseTooLarge {
                    observed: 1_048_577,
                },
                super::ReopenFailureCode::ResponseTooLarge,
                false,
            ),
            (
                super::ReopenModelError::BackendError,
                super::ReopenFailureCode::BackendError,
                true,
            ),
            (
                super::ReopenModelError::CorruptLedger,
                super::ReopenFailureCode::CorruptLedger,
                false,
            ),
        ] {
            assert_eq!(error.failure_code(), code);
            assert_eq!(error.retryable(), retryable);
        }
    }

    #[test]
    fn reopen_receipt_orders_complete_selective_closure() {
        let command = super::NormalizedReopenCommand::normalize(CoordinatorReopenRequest {
            path: "P01/I02/S01/C10/T02".to_owned(),
            expected_generation: 7,
            reason: "Revise the task".to_owned(),
        })
        .expect("normalized task reopen");
        let mut canonical_reseeded = reseeded_rows();
        canonical_reseeded[0] = super::ReseededAction::new(
            "P01",
            3,
            "review-p01-next",
            vec!["review-c10-next".to_owned(), "review-i02-next".to_owned()],
        )
        .expect("canonical prerequisite order");
        let closure = super::SelectiveReopenClosure::close(
            &command,
            8,
            19,
            opened_rows(),
            invalidated_rows(),
            canonical_reseeded,
            6,
        )
        .expect("complete task closure");

        assert_eq!(
            closure.opened_paths(),
            ["P01", "P01/I02", "P01/I02/S01/C10"]
        );
        assert_eq!(
            closure.invalidated_paths(),
            ["P01", "P01/I02", "P01/I02/S01/C10", "P01/I02/S01/C10/T02"]
        );
        assert_eq!(closure.source_generation(), 7);
        assert_eq!(closure.to_generation(), 8);
        assert_eq!(closure.retained_sibling_receipt_count(), 6);

        let mut reverse_opened = opened_rows();
        reverse_opened.reverse();
        let mut reverse_invalidated = invalidated_rows();
        reverse_invalidated.reverse();
        let mut reverse_reseeded = reseeded_rows();
        reverse_reseeded.reverse();
        reverse_reseeded[3] = super::ReseededAction::new(
            "P01",
            3,
            "review-p01-next",
            vec!["review-i02-next".to_owned(), "review-c10-next".to_owned()],
        )
        .expect("equivalent reversed prerequisite order");
        let canonical = super::SelectiveReopenClosure::close(
            &command,
            8,
            19,
            reverse_opened,
            reverse_invalidated,
            reverse_reseeded,
            6,
        )
        .expect("input order is canonicalized");
        assert_eq!(
            serde_json::to_vec(&closure.result).expect("canonical result JSON"),
            serde_json::to_vec(&canonical.result).expect("reordered result JSON")
        );
        assert_eq!(closure.result_digest(), canonical.result_digest());

        assert!(matches!(
            super::ReseededAction::new(
                "P01",
                3,
                "review-p01-next",
                vec!["review-i02-next".to_owned(), "review-i02-next".to_owned()],
            ),
            Err(super::ReopenModelError::Duplicate {
                field: "reseeded_actions.waits_for",
                value,
            }) if value == "review-i02-next"
        ));

        let receipt = super::StoredReopenReceipt::bind(
            "receipt-reopen-01",
            super::WorkspaceProvenanceKey::parse(format!("repo-sha256:{}", "a".repeat(64)))
                .expect("actor workspace"),
            super::WorkspaceProvenanceKey::parse(format!("repo-sha256:{}", "b".repeat(64)))
                .expect("target workspace"),
            super::WorkspaceIncarnationId::parse("018f0000-0000-7000-8000-000000000001")
                .expect("workspace incarnation"),
            command.clone(),
            canonical,
        )
        .expect("authority-bound stored receipt");
        let receipt = serde_json::to_value(receipt).expect("stored receipt JSON");
        assert_eq!(receipt["command_digest"], command.command_digest());
        assert_eq!(receipt["result_digest"], closure.result_digest());
        assert_eq!(receipt["command"]["from_phase"], "closed");
        assert_eq!(receipt["command"]["to_phase"], "authoring");
        assert_eq!(receipt["result"]["operation"], "reopened");
        assert_eq!(receipt["result"]["kind"], "task");

        let too_many = vec![
            super::InvalidatedReview::new("P01", 1, "review", None)
                .expect("bounded row");
            super::MAX_REOPEN_CLOSURE_ROWS + 1
        ];
        assert!(
            super::SelectiveReopenClosure::close(
                &command,
                8,
                19,
                opened_rows(),
                too_many,
                reseeded_rows(),
                6,
            )
            .is_err()
        );

        let mut oversized_reseed = reseeded_rows();
        oversized_reseed[0] = super::ReseededAction::new(
            "P01",
            3,
            "review-p01-next",
            vec!["x".repeat(super::MAX_REOPEN_PAYLOAD_BYTES)],
        )
        .expect("row count fits before result preflight");
        let error = super::SelectiveReopenClosure::close(
            &command,
            8,
            19,
            opened_rows(),
            invalidated_rows(),
            oversized_reseed,
            6,
        )
        .expect_err("complete result byte budget is enforced");
        assert_eq!(
            error.failure_code(),
            super::ReopenFailureCode::ResponseTooLarge
        );
    }

    #[test]
    fn sequence_reopen_model_forbids_materialized_targets() {
        let basis = super::SequenceEditableBasis::copy_reviewed(
            "P01/I01/S01",
            4,
            digest('a'),
            vec![
                super::SequenceDeclarationCurrentness::future("P01/I01/S01/C02")
                    .expect("future cycle"),
                super::SequenceDeclarationCurrentness::materialized("P01/I01/S01/C10")
                    .expect("materialized cycle"),
                super::SequenceDeclarationCurrentness::removed("P01/I01/S01/C20")
                    .expect("removed cycle"),
            ],
        )
        .expect("copied reviewed basis");

        assert!(basis.require_editable_target("P01/I01/S01/C02").is_ok());
        assert!(basis.require_editable_target("P01/I01/S01/C10").is_err());
        assert!(basis.require_editable_target("P01/I01/S01/C20").is_err());
        assert!(
            basis
                .require_editable_edge("P01/I01/S01/C02", "P01/I01/S01/C10")
                .is_ok(),
            "a future target may retain an incoming edge from materialized history"
        );
        assert!(
            basis
                .require_editable_edge("P01/I01/S01/C10", "P01/I01/S01/C02")
                .is_err(),
            "the edge target itself must remain future and unmaterialized"
        );
    }

    fn opened_rows() -> Vec<super::OpenedReconciliation> {
        vec![
            super::OpenedReconciliation::new("P01/I02", 3).expect("initiative"),
            super::OpenedReconciliation::new("P01/I02/S01/C10", 5).expect("cycle"),
            super::OpenedReconciliation::new("P01", 2).expect("project"),
        ]
    }

    fn invalidated_rows() -> Vec<super::InvalidatedReview> {
        [
            ("P01", 2, "review-p01", "receipt-p01"),
            ("P01/I02", 3, "review-i02", "receipt-i02"),
            ("P01/I02/S01/C10", 4, "review-c10", "receipt-c10"),
            ("P01/I02/S01/C10/T02", 9, "review-t02", "receipt-t02"),
        ]
        .into_iter()
        .map(|(path, generation, action, receipt)| {
            super::InvalidatedReview::new(path, generation, action, Some(receipt))
                .expect("invalidation row")
        })
        .collect()
    }

    fn reseeded_rows() -> Vec<super::ReseededAction> {
        [
            ("P01", 3, "review-p01-next", "review-i02-next"),
            ("P01/I02", 4, "review-i02-next", "review-c10-next"),
            (
                "P01/I02/S01/C10/T02",
                10,
                "review-t02-next",
                "implementation-t02-next",
            ),
            ("P01/I02/S01/C10", 5, "review-c10-next", "review-t02-next"),
        ]
        .into_iter()
        .map(|(path, generation, action, prerequisite)| {
            super::ReseededAction::new(path, generation, action, vec![prerequisite.to_owned()])
                .expect("reseed row")
        })
        .collect()
    }

    fn digest(character: char) -> String {
        format!("sha256:{}", character.to_string().repeat(64))
    }
}
