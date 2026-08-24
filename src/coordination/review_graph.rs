use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

use serde::{Deserialize, Serialize};

use super::{
    domain::WorkspaceId,
    path::{EntityKind, HierarchyPath},
    sha256,
};

const MAX_IDENTIFIER_BYTES: usize = 256;
const MAX_GRAPH_ROWS: usize = 4_096;
const MAX_REVIEW_FINDINGS: usize = 64;
const MAX_FINDING_SUMMARY_BYTES: usize = 512;
const MAX_FINDING_DETAIL_BYTES: usize = 16_384;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ReviewGraphModelError {
    InvalidPath(String),
    InvalidBoundary(String),
    InvalidGeneration,
    InvalidIdentifier(&'static str),
    InvalidDigest(&'static str),
    Duplicate(&'static str),
    MissingReceipt(String),
    ReceiptNotAccepted(String),
    ReceiptNotCurrent(String),
    ImmutableIdentityReused(String),
    BasisMismatch(String),
    TooManyRows(&'static str),
    InvalidTransition(String),
    Serialize(String),
}

impl fmt::Display for ReviewGraphModelError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPath(path) => write!(formatter, "invalid review graph path '{path}'"),
            Self::InvalidBoundary(path) => write!(formatter, "invalid review boundary '{path}'"),
            Self::InvalidGeneration => formatter.write_str("review graph generation is invalid"),
            Self::InvalidIdentifier(field) => write!(formatter, "invalid {field}"),
            Self::InvalidDigest(field) => write!(formatter, "invalid {field} digest"),
            Self::Duplicate(field) => write!(formatter, "duplicate {field}"),
            Self::MissingReceipt(receipt) => {
                write!(formatter, "missing review receipt '{receipt}'")
            }
            Self::ReceiptNotAccepted(receipt) => {
                write!(formatter, "review receipt '{receipt}' was not accepted")
            }
            Self::ReceiptNotCurrent(receipt) => {
                write!(formatter, "review receipt '{receipt}' is not current")
            }
            Self::ImmutableIdentityReused(identity) => {
                write!(
                    formatter,
                    "immutable review graph identity '{identity}' was reused"
                )
            }
            Self::BasisMismatch(reason) => write!(formatter, "review basis mismatch: {reason}"),
            Self::TooManyRows(field) => write!(formatter, "{field} exceeds its row bound"),
            Self::InvalidTransition(reason) => {
                write!(formatter, "invalid review graph transition: {reason}")
            }
            Self::Serialize(reason) => {
                write!(formatter, "review graph serialization failed: {reason}")
            }
        }
    }
}

impl std::error::Error for ReviewGraphModelError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ReviewDisposition {
    Accepted,
    ChangesRequested,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ReviewFindingSeverity {
    Low,
    Medium,
    High,
    Critical,
}

impl ReviewDisposition {
    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::ChangesRequested => "changes_requested",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum BoundaryLevel {
    Task,
    Cycle,
    Initiative,
    Project,
}

impl BoundaryLevel {
    fn for_path(path: &HierarchyPath) -> Result<Self, ReviewGraphModelError> {
        match path.kind() {
            EntityKind::Task => Ok(Self::Task),
            EntityKind::Cycle => Ok(Self::Cycle),
            EntityKind::Initiative => Ok(Self::Initiative),
            EntityKind::Project => Ok(Self::Project),
            EntityKind::Sequence => Err(ReviewGraphModelError::InvalidBoundary(path.to_string())),
        }
    }

    const fn prerequisite(self) -> Option<Self> {
        match self {
            Self::Task => None,
            Self::Cycle => Some(Self::Task),
            Self::Initiative => Some(Self::Cycle),
            Self::Project => Some(Self::Initiative),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ReviewPrerequisite {
    pub(super) path: String,
    pub(super) generation: u64,
    pub(super) receipt_id: String,
}

impl ReviewPrerequisite {
    pub(super) fn new(
        path: impl Into<String>,
        generation: u64,
        receipt_id: impl Into<String>,
    ) -> Result<Self, ReviewGraphModelError> {
        let path = canonical_path(path.into())?;
        positive(generation)?;
        let receipt_id = identifier("receipt_id", receipt_id.into())?;
        Ok(Self {
            path: path.to_string(),
            generation,
            receipt_id,
        })
    }

    fn validate(&self) -> Result<HierarchyPath, ReviewGraphModelError> {
        let path = canonical_path(self.path.clone())?;
        positive(self.generation)?;
        identifier("receipt_id", self.receipt_id.clone())?;
        Ok(path)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct BoundaryReviewBasis {
    pub(super) level: BoundaryLevel,
    pub(super) path: String,
    pub(super) generation: u64,
    pub(super) prerequisites: Vec<ReviewPrerequisite>,
    pub(super) git_evidence_digest: String,
    pub(super) basis_digest: String,
}

impl BoundaryReviewBasis {
    pub(super) fn freeze(
        path: impl Into<String>,
        generation: u64,
        prerequisites: Vec<ReviewPrerequisite>,
        git_evidence_digest: impl Into<String>,
    ) -> Result<Self, ReviewGraphModelError> {
        let path = canonical_path(path.into())?;
        let level = BoundaryLevel::for_path(&path)?;
        positive(generation)?;
        let prerequisites = normalize_prerequisites(&path, level, prerequisites)?;
        let git_evidence_digest = digest("git_evidence", git_evidence_digest.into())?;
        let basis_digest = basis_digest(
            level,
            &path.to_string(),
            generation,
            &prerequisites,
            &git_evidence_digest,
        )?;
        Ok(Self {
            level,
            path: path.to_string(),
            generation,
            prerequisites,
            git_evidence_digest,
            basis_digest,
        })
    }

    fn validate(&self) -> Result<HierarchyPath, ReviewGraphModelError> {
        let path = canonical_path(self.path.clone())?;
        if BoundaryLevel::for_path(&path)? != self.level {
            return Err(ReviewGraphModelError::InvalidBoundary(self.path.clone()));
        }
        positive(self.generation)?;
        let normalized = normalize_prerequisites(&path, self.level, self.prerequisites.clone())?;
        if normalized != self.prerequisites {
            return Err(ReviewGraphModelError::BasisMismatch(
                "prerequisites are not in canonical order".into(),
            ));
        }
        digest("git_evidence", self.git_evidence_digest.clone())?;
        let expected = basis_digest(
            self.level,
            &self.path,
            self.generation,
            &self.prerequisites,
            &self.git_evidence_digest,
        )?;
        if expected != self.basis_digest {
            return Err(ReviewGraphModelError::BasisMismatch(
                "semantic digest diverges".into(),
            ));
        }
        Ok(path)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ActionPrerequisitesFact {
    pub(super) path: String,
    pub(super) action_generation: u64,
    pub(super) action_id: String,
    pub(super) prerequisites: Vec<ReviewPrerequisite>,
}

impl ActionPrerequisitesFact {
    pub(super) fn new(
        path: impl Into<String>,
        action_generation: u64,
        action_id: impl Into<String>,
        prerequisites: Vec<ReviewPrerequisite>,
    ) -> Result<Self, ReviewGraphModelError> {
        let path = canonical_path(path.into())?;
        let level = BoundaryLevel::for_path(&path)?;
        positive(action_generation)?;
        let action_id = identifier("action_id", action_id.into())?;
        let prerequisites = normalize_prerequisites(&path, level, prerequisites)?;
        Ok(Self {
            path: path.to_string(),
            action_generation,
            action_id,
            prerequisites,
        })
    }

    pub(super) fn validate(&self) -> Result<(), ReviewGraphModelError> {
        let normalized = Self::new(
            self.path.clone(),
            self.action_generation,
            self.action_id.clone(),
            self.prerequisites.clone(),
        )?;
        if normalized != *self {
            return Err(ReviewGraphModelError::BasisMismatch(
                "action prerequisites are not canonical".into(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ReviewDecisionFact {
    pub(super) action_id: String,
    pub(super) basis: BoundaryReviewBasis,
    pub(super) disposition: ReviewDisposition,
    pub(super) receipt_id: String,
    pub(super) evidence_id: String,
    pub(super) finding_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) findings: Vec<BoundaryReviewFindingFact>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct BoundaryReviewFindingFact {
    pub(super) finding_id: String,
    pub(super) task_path: String,
    pub(super) task_generation: u64,
    pub(super) severity: ReviewFindingSeverity,
    pub(super) summary: String,
    pub(super) detail: String,
}

impl BoundaryReviewFindingFact {
    pub(super) fn new(
        finding_id: impl Into<String>,
        task_path: impl Into<String>,
        task_generation: u64,
        severity: ReviewFindingSeverity,
        summary: impl Into<String>,
        detail: impl Into<String>,
    ) -> Result<Self, ReviewGraphModelError> {
        let finding_id = identifier("finding_id", finding_id.into())?;
        let task_path = canonical_kind(task_path.into(), EntityKind::Task)?.to_string();
        positive(task_generation)?;
        let summary = bounded_text("finding_summary", summary.into(), MAX_FINDING_SUMMARY_BYTES)?;
        let detail = bounded_text("finding_detail", detail.into(), MAX_FINDING_DETAIL_BYTES)?;
        Ok(Self {
            finding_id,
            task_path,
            task_generation,
            severity,
            summary,
            detail,
        })
    }

    fn validate(&self) -> Result<(), ReviewGraphModelError> {
        if Self::new(
            self.finding_id.clone(),
            self.task_path.clone(),
            self.task_generation,
            self.severity,
            self.summary.clone(),
            self.detail.clone(),
        )? != *self
        {
            return Err(ReviewGraphModelError::BasisMismatch(
                "boundary finding is not canonical".into(),
            ));
        }
        Ok(())
    }
}

impl ReviewDecisionFact {
    pub(super) fn new(
        action_id: impl Into<String>,
        basis: BoundaryReviewBasis,
        disposition: ReviewDisposition,
        receipt_id: impl Into<String>,
        evidence_id: impl Into<String>,
        finding_ids: Vec<String>,
    ) -> Result<Self, ReviewGraphModelError> {
        basis.validate()?;
        let action_id = identifier("action_id", action_id.into())?;
        let receipt_id = identifier("receipt_id", receipt_id.into())?;
        let evidence_id = identifier("evidence_id", evidence_id.into())?;
        let finding_ids = normalize_identifiers("finding_ids", finding_ids, MAX_GRAPH_ROWS)?;
        if disposition == ReviewDisposition::Accepted && !finding_ids.is_empty() {
            return Err(ReviewGraphModelError::InvalidTransition(
                "accepted review contains findings".into(),
            ));
        }
        if disposition == ReviewDisposition::ChangesRequested && finding_ids.is_empty() {
            return Err(ReviewGraphModelError::InvalidTransition(
                "changes-requested reviews require authored boundary findings".into(),
            ));
        }
        if disposition == ReviewDisposition::ChangesRequested {
            return Err(ReviewGraphModelError::InvalidTransition(
                "changes-requested reviews require authored boundary findings".into(),
            ));
        }
        Ok(Self {
            action_id,
            basis,
            disposition,
            receipt_id,
            evidence_id,
            finding_ids,
            findings: Vec::new(),
        })
    }

    pub(super) fn changes_requested(
        action_id: impl Into<String>,
        basis: BoundaryReviewBasis,
        receipt_id: impl Into<String>,
        evidence_id: impl Into<String>,
        mut findings: Vec<BoundaryReviewFindingFact>,
    ) -> Result<Self, ReviewGraphModelError> {
        basis.validate()?;
        let action_id = identifier("action_id", action_id.into())?;
        let receipt_id = identifier("receipt_id", receipt_id.into())?;
        let evidence_id = identifier("evidence_id", evidence_id.into())?;
        if findings.is_empty() {
            return Err(ReviewGraphModelError::InvalidTransition(
                "changes-requested review has no findings".into(),
            ));
        }
        if findings.len() > MAX_REVIEW_FINDINGS {
            return Err(ReviewGraphModelError::TooManyRows("findings"));
        }
        for finding in &findings {
            finding.validate()?;
        }
        findings.sort_by(|left, right| {
            (
                &left.task_path,
                left.task_generation,
                left.severity,
                &left.summary,
                &left.detail,
                &left.finding_id,
            )
                .cmp(&(
                    &right.task_path,
                    right.task_generation,
                    right.severity,
                    &right.summary,
                    &right.detail,
                    &right.finding_id,
                ))
        });
        if findings.windows(2).any(|pair| {
            pair[0].task_path == pair[1].task_path
                && pair[0].task_generation == pair[1].task_generation
                && pair[0].severity == pair[1].severity
                && pair[0].summary == pair[1].summary
                && pair[0].detail == pair[1].detail
        }) {
            return Err(ReviewGraphModelError::Duplicate("findings"));
        }
        let finding_ids = normalize_identifiers(
            "finding_ids",
            findings
                .iter()
                .map(|finding| finding.finding_id.clone())
                .collect(),
            MAX_REVIEW_FINDINGS,
        )?;
        if finding_ids.len() != findings.len() {
            return Err(ReviewGraphModelError::Duplicate("finding_ids"));
        }
        Ok(Self {
            action_id,
            basis,
            disposition: ReviewDisposition::ChangesRequested,
            receipt_id,
            evidence_id,
            finding_ids,
            findings,
        })
    }

    fn validate(&self) -> Result<(), ReviewGraphModelError> {
        let normalized = match self.disposition {
            ReviewDisposition::Accepted => Self::new(
                self.action_id.clone(),
                self.basis.clone(),
                self.disposition,
                self.receipt_id.clone(),
                self.evidence_id.clone(),
                self.finding_ids.clone(),
            )?,
            ReviewDisposition::ChangesRequested => Self::changes_requested(
                self.action_id.clone(),
                self.basis.clone(),
                self.receipt_id.clone(),
                self.evidence_id.clone(),
                self.findings.clone(),
            )?,
        };
        if normalized != *self {
            return Err(ReviewGraphModelError::BasisMismatch(
                "review decision is not canonical".into(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ReviewInvalidationFact {
    pub(super) invalidation_id: String,
    pub(super) changed_path: String,
    pub(super) changed_generation: u64,
    pub(super) changed_action_id: String,
    pub(super) invalidated_receipt_ids: Vec<String>,
    pub(super) reason_digest: String,
}

impl ReviewInvalidationFact {
    pub(super) fn new(
        invalidation_id: impl Into<String>,
        changed_path: impl Into<String>,
        changed_generation: u64,
        changed_action_id: impl Into<String>,
        invalidated_receipt_ids: Vec<String>,
        reason_digest: impl Into<String>,
    ) -> Result<Self, ReviewGraphModelError> {
        let invalidation_id = identifier("invalidation_id", invalidation_id.into())?;
        let changed_path = canonical_path(changed_path.into())?.to_string();
        positive(changed_generation)?;
        let changed_action_id = identifier("changed_action_id", changed_action_id.into())?;
        let invalidated_receipt_ids = normalize_identifiers(
            "invalidated_receipt_ids",
            invalidated_receipt_ids,
            MAX_GRAPH_ROWS,
        )?;
        if invalidated_receipt_ids.is_empty() {
            return Err(ReviewGraphModelError::InvalidTransition(
                "invalidation lineage is empty".into(),
            ));
        }
        let reason_digest = digest("reason", reason_digest.into())?;
        Ok(Self {
            invalidation_id,
            changed_path,
            changed_generation,
            changed_action_id,
            invalidated_receipt_ids,
            reason_digest,
        })
    }

    fn validate(&self) -> Result<(), ReviewGraphModelError> {
        if Self::new(
            self.invalidation_id.clone(),
            self.changed_path.clone(),
            self.changed_generation,
            self.changed_action_id.clone(),
            self.invalidated_receipt_ids.clone(),
            self.reason_digest.clone(),
        )? != *self
        {
            return Err(ReviewGraphModelError::InvalidTransition(
                "invalidation lineage is not canonical".into(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct MaterializationPredecessor {
    pub(super) cycle_path: String,
    pub(super) cycle_generation: u64,
    pub(super) publication_receipt_id: String,
    pub(super) remote: String,
    pub(super) remote_main_commit: String,
}

impl MaterializationPredecessor {
    pub(super) fn new(
        cycle_path: impl Into<String>,
        cycle_generation: u64,
        publication_receipt_id: impl Into<String>,
        remote: impl Into<String>,
        remote_main_commit: impl Into<String>,
    ) -> Result<Self, ReviewGraphModelError> {
        let cycle_path = canonical_kind(cycle_path.into(), EntityKind::Cycle)?.to_string();
        positive(cycle_generation)?;
        let publication_receipt_id =
            identifier("publication_receipt_id", publication_receipt_id.into())?;
        let remote = normalize_remote(remote.into())?;
        let remote_main_commit = exact_sha1(remote_main_commit.into())?;
        Ok(Self {
            cycle_path,
            cycle_generation,
            publication_receipt_id,
            remote,
            remote_main_commit,
        })
    }

    fn validate(&self) -> Result<HierarchyPath, ReviewGraphModelError> {
        let normalized = Self::new(
            self.cycle_path.clone(),
            self.cycle_generation,
            self.publication_receipt_id.clone(),
            self.remote.clone(),
            self.remote_main_commit.clone(),
        )?;
        if normalized != *self {
            return Err(ReviewGraphModelError::BasisMismatch(
                "materialization predecessor is not canonical".into(),
            ));
        }
        canonical_kind(self.cycle_path.clone(), EntityKind::Cycle)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CycleMaterializationFact {
    pub(super) receipt_id: String,
    pub(super) path: String,
    pub(super) generation: u64,
    pub(super) sequence_path: String,
    pub(super) sequence_generation: u64,
    pub(super) sequence_digest: String,
    pub(super) predecessor_publications: Vec<MaterializationPredecessor>,
    pub(super) availability_digest: String,
    pub(super) workspace_cursor: u64,
}

impl CycleMaterializationFact {
    #[expect(
        clippy::too_many_arguments,
        reason = "the immutable materialization basis is intentionally complete"
    )]
    pub(super) fn new(
        receipt_id: impl Into<String>,
        path: impl Into<String>,
        generation: u64,
        sequence_path: impl Into<String>,
        sequence_generation: u64,
        sequence_digest: impl Into<String>,
        mut predecessor_publications: Vec<MaterializationPredecessor>,
        availability_digest: impl Into<String>,
        workspace_cursor: u64,
    ) -> Result<Self, ReviewGraphModelError> {
        let receipt_id = identifier("receipt_id", receipt_id.into())?;
        let path = canonical_kind(path.into(), EntityKind::Cycle)?;
        let sequence_path = canonical_kind(sequence_path.into(), EntityKind::Sequence)?;
        if path.parent().as_ref() != Some(&sequence_path) {
            return Err(ReviewGraphModelError::InvalidPath(path.to_string()));
        }
        positive(generation)?;
        positive(sequence_generation)?;
        cursor(workspace_cursor)?;
        let sequence_digest = digest("sequence", sequence_digest.into())?;
        if predecessor_publications.len() > MAX_GRAPH_ROWS {
            return Err(ReviewGraphModelError::TooManyRows(
                "predecessor_publications",
            ));
        }
        for predecessor in &predecessor_publications {
            let predecessor_path = predecessor.validate()?;
            if predecessor_path.parent().as_ref() != Some(&sequence_path)
                || predecessor_path == path
            {
                return Err(ReviewGraphModelError::InvalidPath(
                    predecessor.cycle_path.clone(),
                ));
            }
        }
        predecessor_publications.sort();
        if predecessor_publications
            .windows(2)
            .any(|pair| pair[0].cycle_path == pair[1].cycle_path)
        {
            return Err(ReviewGraphModelError::Duplicate("predecessor_publications"));
        }
        let availability_digest = digest("availability", availability_digest.into())?;
        Ok(Self {
            receipt_id,
            path: path.to_string(),
            generation,
            sequence_path: sequence_path.to_string(),
            sequence_generation,
            sequence_digest,
            predecessor_publications,
            availability_digest,
            workspace_cursor,
        })
    }

    fn validate(&self) -> Result<(), ReviewGraphModelError> {
        if Self::new(
            self.receipt_id.clone(),
            self.path.clone(),
            self.generation,
            self.sequence_path.clone(),
            self.sequence_generation,
            self.sequence_digest.clone(),
            self.predecessor_publications.clone(),
            self.availability_digest.clone(),
            self.workspace_cursor,
        )? != *self
        {
            return Err(ReviewGraphModelError::BasisMismatch(
                "materialization basis is not canonical".into(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "fact", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum ReviewGraphFact {
    ActionPrerequisites(ActionPrerequisitesFact),
    ReviewDecision(ReviewDecisionFact),
    ReviewInvalidated(ReviewInvalidationFact),
    CycleMaterialized(CycleMaterializationFact),
}

impl ReviewGraphFact {
    pub(super) const fn kind(&self) -> &'static str {
        match self {
            Self::ActionPrerequisites(_) => "action_prerequisites",
            Self::ReviewDecision(_) => "review_decision",
            Self::ReviewInvalidated(_) => "review_invalidated",
            Self::CycleMaterialized(_) => "cycle_materialized",
        }
    }

    pub(super) fn subject_path(&self) -> &str {
        match self {
            Self::ActionPrerequisites(fact) => &fact.path,
            Self::ReviewDecision(fact) => &fact.basis.path,
            Self::ReviewInvalidated(fact) => &fact.changed_path,
            Self::CycleMaterialized(fact) => &fact.path,
        }
    }

    pub(super) fn generation(&self) -> u64 {
        match self {
            Self::ActionPrerequisites(fact) => fact.action_generation,
            Self::ReviewDecision(fact) => fact.basis.generation,
            Self::ReviewInvalidated(fact) => fact.changed_generation,
            Self::CycleMaterialized(fact) => fact.generation,
        }
    }

    pub(super) fn validate(&self) -> Result<(), ReviewGraphModelError> {
        match self {
            Self::ActionPrerequisites(fact) => fact.validate(),
            Self::ReviewDecision(fact) => fact.validate(),
            Self::ReviewInvalidated(fact) => fact.validate(),
            Self::CycleMaterialized(fact) => fact.validate(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ReviewGraphMutation {
    pub(super) workspace_id: WorkspaceId,
    pub(super) request_key: String,
    pub(super) fact: ReviewGraphFact,
}

impl ReviewGraphMutation {
    pub(super) fn new(
        workspace_id: WorkspaceId,
        request_key: impl Into<String>,
        fact: ReviewGraphFact,
    ) -> Result<Self, ReviewGraphModelError> {
        let request_key = identifier("request_key", request_key.into())?;
        fact.validate()?;
        Ok(Self {
            workspace_id,
            request_key,
            fact,
        })
    }

    pub(super) fn canonical_json(&self) -> Result<String, ReviewGraphModelError> {
        serde_json::to_string(self)
            .map_err(|error| ReviewGraphModelError::Serialize(error.to_string()))
    }

    pub(super) fn digest(&self) -> Result<String, ReviewGraphModelError> {
        self.canonical_json()
            .map(|json| sha256::digest_hex(json.as_bytes()))
    }

    pub(super) fn result(&self) -> ReviewGraphReceipt {
        match &self.fact {
            ReviewGraphFact::ActionPrerequisites(fact) => {
                ReviewGraphReceipt::ActionPrerequisitesStored {
                    path: fact.path.clone(),
                    action_generation: fact.action_generation,
                    action_id: fact.action_id.clone(),
                    prerequisite_count: fact.prerequisites.len() as u64,
                }
            }
            ReviewGraphFact::ReviewDecision(fact) => ReviewGraphReceipt::ReviewDecisionStored {
                path: fact.basis.path.clone(),
                generation: fact.basis.generation,
                receipt_id: fact.receipt_id.clone(),
                disposition: fact.disposition,
                basis_digest: fact.basis.basis_digest.clone(),
            },
            ReviewGraphFact::ReviewInvalidated(fact) => ReviewGraphReceipt::ReviewsInvalidated {
                path: fact.changed_path.clone(),
                generation: fact.changed_generation,
                invalidation_id: fact.invalidation_id.clone(),
                invalidated_receipt_ids: fact.invalidated_receipt_ids.clone(),
            },
            ReviewGraphFact::CycleMaterialized(fact) => ReviewGraphReceipt::CycleMaterialized {
                path: fact.path.clone(),
                generation: fact.generation,
                receipt_id: fact.receipt_id.clone(),
                workspace_cursor: fact.workspace_cursor,
                availability_digest: fact.availability_digest.clone(),
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum ReviewGraphReceipt {
    ActionPrerequisitesStored {
        path: String,
        action_generation: u64,
        action_id: String,
        prerequisite_count: u64,
    },
    ReviewDecisionStored {
        path: String,
        generation: u64,
        receipt_id: String,
        disposition: ReviewDisposition,
        basis_digest: String,
    },
    ReviewsInvalidated {
        path: String,
        generation: u64,
        invalidation_id: String,
        invalidated_receipt_ids: Vec<String>,
    },
    CycleMaterialized {
        path: String,
        generation: u64,
        receipt_id: String,
        workspace_cursor: u64,
        availability_digest: String,
    },
}

#[derive(Debug, Clone)]
pub(super) struct StoredReviewGraphEvent {
    pub(super) sequence: u64,
    pub(super) event_id: String,
    pub(super) workspace_sequence: u64,
    pub(super) workspace_id: String,
    pub(super) request_key: String,
    pub(super) command_digest: String,
    pub(super) command_json: String,
    pub(super) kind: String,
    pub(super) subject_path: String,
    pub(super) generation: u64,
    pub(super) fact_json: String,
    pub(super) fact: ReviewGraphFact,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct ActionProjection {
    pub(super) workspace_id: String,
    pub(super) path: String,
    pub(super) action_generation: u64,
    pub(super) action_id: String,
    pub(super) prerequisites: Vec<ReviewPrerequisite>,
    pub(super) last_event_sequence: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct ReviewBasisProjection {
    pub(super) workspace_id: String,
    pub(super) action_id: String,
    pub(super) basis: BoundaryReviewBasis,
    pub(super) last_event_sequence: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct ReviewReceiptProjection {
    pub(super) workspace_id: String,
    pub(super) action_id: String,
    pub(super) fact: ReviewDecisionFact,
    pub(super) result_json: String,
    pub(super) current: bool,
    pub(super) invalidation_id: Option<String>,
    pub(super) last_event_sequence: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct InvalidationProjection {
    pub(super) workspace_id: String,
    pub(super) invalidation_id: String,
    pub(super) changed_path: String,
    pub(super) changed_generation: u64,
    pub(super) changed_action_id: String,
    pub(super) invalidated_receipt_id: String,
    pub(super) reason_digest: String,
    pub(super) last_event_sequence: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct MaterializationProjection {
    pub(super) workspace_id: String,
    pub(super) fact: CycleMaterializationFact,
    pub(super) result_json: String,
    pub(super) last_event_sequence: u64,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize)]
pub(super) struct ReducedReviewGraph {
    pub(super) actions: BTreeMap<String, ActionProjection>,
    pub(super) bases: BTreeMap<String, ReviewBasisProjection>,
    pub(super) receipts: BTreeMap<String, ReviewReceiptProjection>,
    pub(super) invalidations: BTreeMap<String, InvalidationProjection>,
    pub(super) materializations: BTreeMap<String, MaterializationProjection>,
}

pub(super) fn reduce(
    events: &[StoredReviewGraphEvent],
) -> Result<ReducedReviewGraph, ReviewGraphModelError> {
    let mut state = ReducedReviewGraph::default();
    let mut prior_sequence = 0_u64;
    let mut workspace_sequences = BTreeMap::<String, u64>::new();
    for event in events {
        validate_event_envelope(event, prior_sequence, &workspace_sequences)?;
        prior_sequence = event.sequence;
        workspace_sequences.insert(event.workspace_id.clone(), event.workspace_sequence);
        match &event.fact {
            ReviewGraphFact::ActionPrerequisites(fact) => {
                apply_action(&mut state, event, fact)?;
            }
            ReviewGraphFact::ReviewDecision(fact) => {
                apply_decision(&mut state, event, fact)?;
            }
            ReviewGraphFact::ReviewInvalidated(fact) => {
                apply_invalidation(&mut state, event, fact)?;
            }
            ReviewGraphFact::CycleMaterialized(fact) => {
                apply_materialization(&mut state, event, fact)?;
            }
        }
    }
    Ok(state)
}

fn validate_event_envelope(
    event: &StoredReviewGraphEvent,
    prior_sequence: u64,
    workspace_sequences: &BTreeMap<String, u64>,
) -> Result<(), ReviewGraphModelError> {
    if event.sequence == 0 || event.sequence <= prior_sequence {
        return Err(ReviewGraphModelError::InvalidTransition(
            "event sequence is not strictly increasing".into(),
        ));
    }
    let prior_workspace = workspace_sequences
        .get(&event.workspace_id)
        .copied()
        .unwrap_or(0);
    if event.workspace_sequence
        != prior_workspace
            .checked_add(1)
            .ok_or(ReviewGraphModelError::InvalidTransition(
                "workspace sequence overflow".into(),
            ))?
    {
        return Err(ReviewGraphModelError::InvalidTransition(
            "workspace event sequence is not contiguous".into(),
        ));
    }
    WorkspaceId::parse(event.workspace_id.clone())
        .map_err(|_| ReviewGraphModelError::InvalidIdentifier("workspace_id"))?;
    identifier("event_id", event.event_id.clone())?;
    identifier("request_key", event.request_key.clone())?;
    digest("command", event.command_digest.clone())?;
    let command = serde_json::from_str::<ReviewGraphMutation>(&event.command_json)
        .map_err(|error| ReviewGraphModelError::Serialize(error.to_string()))?;
    let canonical_command = command.canonical_json()?;
    let canonical_digest = command.digest()?;
    event.fact.validate()?;
    if event.command_json != canonical_command
        || event.command_digest != canonical_digest
        || command.workspace_id.to_string() != event.workspace_id
        || command.request_key != event.request_key
        || command.fact != event.fact
        || event.kind != event.fact.kind()
        || event.subject_path != event.fact.subject_path()
        || event.generation != event.fact.generation()
        || serde_json::to_string(&event.fact)
            .map_err(|error| ReviewGraphModelError::Serialize(error.to_string()))?
            != event.fact_json
    {
        return Err(ReviewGraphModelError::InvalidTransition(
            "event envelope diverges from its semantic fact".into(),
        ));
    }
    Ok(())
}

fn apply_action(
    state: &mut ReducedReviewGraph,
    event: &StoredReviewGraphEvent,
    fact: &ActionPrerequisitesFact,
) -> Result<(), ReviewGraphModelError> {
    validate_referenced_receipts(state, &event.workspace_id, &fact.prerequisites)?;
    validate_complete_boundary_prerequisites(state, &event.workspace_id, fact)?;
    let key = action_key(
        &event.workspace_id,
        &fact.path,
        fact.action_generation,
        &fact.action_id,
    );
    if state.actions.contains_key(&key) {
        return Err(ReviewGraphModelError::ImmutableIdentityReused(key));
    }
    state.actions.insert(
        key,
        ActionProjection {
            workspace_id: event.workspace_id.clone(),
            path: fact.path.clone(),
            action_generation: fact.action_generation,
            action_id: fact.action_id.clone(),
            prerequisites: fact.prerequisites.clone(),
            last_event_sequence: event.sequence,
        },
    );
    Ok(())
}

fn apply_decision(
    state: &mut ReducedReviewGraph,
    event: &StoredReviewGraphEvent,
    fact: &ReviewDecisionFact,
) -> Result<(), ReviewGraphModelError> {
    validate_referenced_receipts(state, &event.workspace_id, &fact.basis.prerequisites)?;
    let action = action_key(
        &event.workspace_id,
        &fact.basis.path,
        fact.basis.generation,
        &fact.action_id,
    );
    if let Some(stored) = state.actions.get(&action) {
        if stored.prerequisites != fact.basis.prerequisites {
            return Err(ReviewGraphModelError::BasisMismatch(
                "frozen review basis diverges from action prerequisites".into(),
            ));
        }
        validate_complete_boundary_prerequisites(
            state,
            &event.workspace_id,
            &ActionPrerequisitesFact {
                path: stored.path.clone(),
                action_generation: stored.action_generation,
                action_id: stored.action_id.clone(),
                prerequisites: stored.prerequisites.clone(),
            },
        )?;
    } else if !fact.basis.prerequisites.is_empty() {
        return Err(ReviewGraphModelError::BasisMismatch(
            "review decision has no immutable action prerequisites".into(),
        ));
    }
    validate_finding_targets_against_frozen_basis(
        state,
        &event.workspace_id,
        &fact.basis,
        fact.findings
            .iter()
            .map(|finding| (finding.task_path.clone(), finding.task_generation)),
    )?;
    let receipt_key = receipt_key(&event.workspace_id, &fact.receipt_id);
    if state.receipts.contains_key(&receipt_key) {
        return Err(ReviewGraphModelError::ImmutableIdentityReused(receipt_key));
    }
    let basis_key = action;
    if state.bases.contains_key(&basis_key) {
        return Err(ReviewGraphModelError::ImmutableIdentityReused(basis_key));
    }
    let result_json = serde_json::to_string(&ReviewGraphReceipt::ReviewDecisionStored {
        path: fact.basis.path.clone(),
        generation: fact.basis.generation,
        receipt_id: fact.receipt_id.clone(),
        disposition: fact.disposition,
        basis_digest: fact.basis.basis_digest.clone(),
    })
    .map_err(|error| ReviewGraphModelError::Serialize(error.to_string()))?;
    state.bases.insert(
        basis_key,
        ReviewBasisProjection {
            workspace_id: event.workspace_id.clone(),
            action_id: fact.action_id.clone(),
            basis: fact.basis.clone(),
            last_event_sequence: event.sequence,
        },
    );
    state.receipts.insert(
        receipt_key,
        ReviewReceiptProjection {
            workspace_id: event.workspace_id.clone(),
            action_id: fact.action_id.clone(),
            fact: fact.clone(),
            result_json,
            current: true,
            invalidation_id: None,
            last_event_sequence: event.sequence,
        },
    );
    Ok(())
}

pub(super) fn validate_finding_targets_against_frozen_basis(
    state: &ReducedReviewGraph,
    workspace_id: &str,
    basis: &BoundaryReviewBasis,
    targets: impl IntoIterator<Item = (String, u64)>,
) -> Result<Vec<Option<ReviewPrerequisite>>, ReviewGraphModelError> {
    let boundary = basis.validate()?;
    let closure = frozen_prerequisite_receipt_closure(state, workspace_id, basis)?;
    targets
        .into_iter()
        .map(|(task_path, task_generation)| {
            let task = canonical_kind(task_path, EntityKind::Task)?;
            let in_scope = if basis.level == BoundaryLevel::Task {
                task == boundary
            } else {
                task.is_descendant_of(&boundary)
            };
            if !in_scope {
                return Err(ReviewGraphModelError::InvalidBoundary(task.to_string()));
            }
            if basis.level == BoundaryLevel::Task {
                if task_generation != basis.generation {
                    return Err(ReviewGraphModelError::BasisMismatch(format!(
                        "finding target '{task}/g{task_generation}' is not the exact task under review"
                    )));
                }
                return Ok(None);
            }

            let mut current = state.receipts.values().filter(|receipt| {
                receipt.workspace_id == workspace_id
                    && receipt.current
                    && receipt.fact.disposition == ReviewDisposition::Accepted
                    && receipt.fact.basis.level == BoundaryLevel::Task
                    && receipt.fact.basis.path == task.to_string()
                    && receipt.fact.basis.generation == task_generation
            });
            let receipt = current.next().ok_or_else(|| {
                ReviewGraphModelError::BasisMismatch(format!(
                    "finding target '{task}/g{task_generation}' has no exact current task-review receipt"
                ))
            })?;
            if current.next().is_some() {
                return Err(ReviewGraphModelError::Duplicate(
                    "current task-review receipts",
                ));
            }
            let prerequisite = ReviewPrerequisite {
                path: receipt.fact.basis.path.clone(),
                generation: receipt.fact.basis.generation,
                receipt_id: receipt.fact.receipt_id.clone(),
            };
            if !closure.contains(&prerequisite.receipt_id) {
                return Err(ReviewGraphModelError::BasisMismatch(format!(
                    "finding target '{task}/g{task_generation}' exact current receipt '{}' is absent from the frozen prerequisite receipt closure",
                    prerequisite.receipt_id
                )));
            }
            Ok(Some(prerequisite))
        })
        .collect()
}

fn frozen_prerequisite_receipt_closure(
    state: &ReducedReviewGraph,
    workspace_id: &str,
    basis: &BoundaryReviewBasis,
) -> Result<BTreeSet<String>, ReviewGraphModelError> {
    let mut closure = BTreeSet::new();
    let mut pending = basis.prerequisites.clone();
    while let Some(prerequisite) = pending.pop() {
        if !closure.insert(prerequisite.receipt_id.clone()) {
            continue;
        }
        if canonical_path(prerequisite.path.clone())?.kind() == EntityKind::Project {
            continue;
        }
        validate_referenced_receipts(state, workspace_id, std::slice::from_ref(&prerequisite))?;
        let receipt = state
            .receipts
            .get(&receipt_key(workspace_id, &prerequisite.receipt_id))
            .ok_or_else(|| {
                ReviewGraphModelError::MissingReceipt(prerequisite.receipt_id.clone())
            })?;
        pending.extend(receipt.fact.basis.prerequisites.iter().cloned());
    }
    Ok(closure)
}

fn apply_invalidation(
    state: &mut ReducedReviewGraph,
    event: &StoredReviewGraphEvent,
    fact: &ReviewInvalidationFact,
) -> Result<(), ReviewGraphModelError> {
    let expected = invalidation_closure(
        state,
        &event.workspace_id,
        &fact.changed_path,
        fact.changed_generation,
    )?;
    if expected != fact.invalidated_receipt_ids {
        return Err(ReviewGraphModelError::InvalidTransition(
            "invalidation does not equal the changed descendant and ancestor closure".into(),
        ));
    }
    for receipt_id in &fact.invalidated_receipt_ids {
        let key = receipt_key(&event.workspace_id, receipt_id);
        let receipt = state
            .receipts
            .get_mut(&key)
            .ok_or_else(|| ReviewGraphModelError::MissingReceipt(receipt_id.clone()))?;
        if !receipt.current {
            return Err(ReviewGraphModelError::ReceiptNotCurrent(receipt_id.clone()));
        }
        receipt.current = false;
        receipt.invalidation_id = Some(fact.invalidation_id.clone());
        receipt.last_event_sequence = event.sequence;
        let lineage_key = format!(
            "{}\0{}\0{}",
            event.workspace_id, fact.invalidation_id, receipt_id
        );
        if state.invalidations.contains_key(&lineage_key) {
            return Err(ReviewGraphModelError::ImmutableIdentityReused(lineage_key));
        }
        state.invalidations.insert(
            lineage_key,
            InvalidationProjection {
                workspace_id: event.workspace_id.clone(),
                invalidation_id: fact.invalidation_id.clone(),
                changed_path: fact.changed_path.clone(),
                changed_generation: fact.changed_generation,
                changed_action_id: fact.changed_action_id.clone(),
                invalidated_receipt_id: receipt_id.clone(),
                reason_digest: fact.reason_digest.clone(),
                last_event_sequence: event.sequence,
            },
        );
    }
    Ok(())
}

fn validate_complete_boundary_prerequisites(
    state: &ReducedReviewGraph,
    workspace_id: &str,
    fact: &ActionPrerequisitesFact,
) -> Result<(), ReviewGraphModelError> {
    let boundary = canonical_path(fact.path.clone())?;
    let level = BoundaryLevel::for_path(&boundary)?;
    if level == BoundaryLevel::Task {
        return Ok(());
    }
    let mut expected = state
        .receipts
        .values()
        .filter(|receipt| {
            receipt.workspace_id == workspace_id
                && receipt.current
                && receipt.fact.disposition == ReviewDisposition::Accepted
        })
        .filter_map(|receipt| {
            let path = canonical_path(receipt.fact.basis.path.clone()).ok()?;
            (Some(receipt.fact.basis.level) == level.prerequisite()
                && review_parent(&path).as_ref() == Some(&boundary))
            .then(|| ReviewPrerequisite {
                path: receipt.fact.basis.path.clone(),
                generation: receipt.fact.basis.generation,
                receipt_id: receipt.fact.receipt_id.clone(),
            })
        })
        .collect::<Vec<_>>();
    expected.sort();
    let actual = fact
        .prerequisites
        .iter()
        .filter(|prerequisite| prerequisite.path != fact.path)
        .cloned()
        .collect::<Vec<_>>();
    if expected != actual {
        return Err(ReviewGraphModelError::BasisMismatch(
            "action does not freeze the complete prerequisite receipt set".into(),
        ));
    }
    Ok(())
}

pub(super) fn invalidation_closure(
    state: &ReducedReviewGraph,
    workspace_id: &str,
    changed_path: &str,
    changed_generation: u64,
) -> Result<Vec<String>, ReviewGraphModelError> {
    let changed_path = canonical_path(changed_path.to_owned())?;
    let mut affected = state
        .receipts
        .values()
        .filter(|receipt| {
            receipt.workspace_id == workspace_id
                && receipt.current
                && receipt.fact.disposition == ReviewDisposition::Accepted
                && receipt.fact.basis.path == changed_path.to_string()
                && receipt.fact.basis.generation == changed_generation
        })
        .map(|receipt| receipt.fact.receipt_id.clone())
        .collect::<Vec<_>>();
    if affected.is_empty() {
        return Err(ReviewGraphModelError::MissingReceipt(
            changed_path.to_string(),
        ));
    }
    loop {
        let prior_len = affected.len();
        let affected_set = affected
            .iter()
            .cloned()
            .collect::<std::collections::BTreeSet<_>>();
        for action in state.actions.values().filter(|action| {
            action.workspace_id == workspace_id
                && action
                    .prerequisites
                    .iter()
                    .any(|prerequisite| affected_set.contains(&prerequisite.receipt_id))
        }) {
            affected.extend(
                state
                    .receipts
                    .values()
                    .filter(|receipt| {
                        receipt.workspace_id == workspace_id
                            && receipt.current
                            && receipt.fact.disposition == ReviewDisposition::Accepted
                            && receipt.fact.basis.path == action.path
                            && receipt.fact.basis.generation == action.action_generation
                    })
                    .map(|receipt| receipt.fact.receipt_id.clone()),
            );
        }
        affected.sort();
        affected.dedup();
        if affected.len() == prior_len {
            break;
        }
    }
    Ok(affected)
}

fn apply_materialization(
    state: &mut ReducedReviewGraph,
    event: &StoredReviewGraphEvent,
    fact: &CycleMaterializationFact,
) -> Result<(), ReviewGraphModelError> {
    let key = format!("{}\0{}", event.workspace_id, fact.receipt_id);
    if state.materializations.contains_key(&key)
        || state.materializations.values().any(|materialization| {
            materialization.workspace_id == event.workspace_id
                && materialization.fact.path == fact.path
        })
    {
        return Err(ReviewGraphModelError::ImmutableIdentityReused(key));
    }
    let result_json = serde_json::to_string(&ReviewGraphReceipt::CycleMaterialized {
        path: fact.path.clone(),
        generation: fact.generation,
        receipt_id: fact.receipt_id.clone(),
        workspace_cursor: fact.workspace_cursor,
        availability_digest: fact.availability_digest.clone(),
    })
    .map_err(|error| ReviewGraphModelError::Serialize(error.to_string()))?;
    state.materializations.insert(
        key,
        MaterializationProjection {
            workspace_id: event.workspace_id.clone(),
            fact: fact.clone(),
            result_json,
            last_event_sequence: event.sequence,
        },
    );
    Ok(())
}

fn validate_referenced_receipts(
    state: &ReducedReviewGraph,
    workspace_id: &str,
    prerequisites: &[ReviewPrerequisite],
) -> Result<(), ReviewGraphModelError> {
    for prerequisite in prerequisites {
        if prerequisite
            .path
            .parse::<HierarchyPath>()
            .is_ok_and(|path| {
                path.kind() == EntityKind::Project
                    && prerequisites
                        .iter()
                        .any(|candidate| candidate.path == prerequisite.path)
            })
        {
            continue;
        }
        let receipt = state
            .receipts
            .get(&receipt_key(workspace_id, &prerequisite.receipt_id))
            .ok_or_else(|| {
                ReviewGraphModelError::MissingReceipt(prerequisite.receipt_id.clone())
            })?;
        if receipt.fact.disposition != ReviewDisposition::Accepted {
            return Err(ReviewGraphModelError::ReceiptNotAccepted(
                prerequisite.receipt_id.clone(),
            ));
        }
        if !receipt.current {
            return Err(ReviewGraphModelError::ReceiptNotCurrent(
                prerequisite.receipt_id.clone(),
            ));
        }
        if receipt.fact.basis.path != prerequisite.path
            || receipt.fact.basis.generation != prerequisite.generation
        {
            return Err(ReviewGraphModelError::BasisMismatch(format!(
                "receipt '{}' identity diverges",
                prerequisite.receipt_id
            )));
        }
    }
    Ok(())
}

fn normalize_prerequisites(
    boundary: &HierarchyPath,
    level: BoundaryLevel,
    mut prerequisites: Vec<ReviewPrerequisite>,
) -> Result<Vec<ReviewPrerequisite>, ReviewGraphModelError> {
    if prerequisites.len() > MAX_GRAPH_ROWS {
        return Err(ReviewGraphModelError::TooManyRows("prerequisites"));
    }
    match level.prerequisite() {
        None if !prerequisites.is_empty() => {
            return Err(ReviewGraphModelError::InvalidBoundary(boundary.to_string()));
        }
        Some(_) if prerequisites.is_empty() => {
            return Err(ReviewGraphModelError::InvalidTransition(
                "non-task review has no prerequisites".into(),
            ));
        }
        _ => {}
    }
    for prerequisite in &prerequisites {
        let path = prerequisite.validate()?;
        let is_project_finalization = level == BoundaryLevel::Project && path == *boundary;
        if !is_project_finalization
            && (Some(BoundaryLevel::for_path(&path)?) != level.prerequisite()
                || review_parent(&path).as_ref() != Some(boundary))
        {
            return Err(ReviewGraphModelError::InvalidBoundary(path.to_string()));
        }
    }
    prerequisites.sort();
    if prerequisites
        .windows(2)
        .any(|pair| pair[0].path == pair[1].path || pair[0].receipt_id == pair[1].receipt_id)
    {
        return Err(ReviewGraphModelError::Duplicate("prerequisites"));
    }
    Ok(prerequisites)
}

fn review_parent(path: &HierarchyPath) -> Option<HierarchyPath> {
    match path.kind() {
        EntityKind::Cycle => path.parent().and_then(|sequence| sequence.parent()),
        _ => path.parent(),
    }
}

fn basis_digest(
    level: BoundaryLevel,
    path: &str,
    generation: u64,
    prerequisites: &[ReviewPrerequisite],
    git_evidence_digest: &str,
) -> Result<String, ReviewGraphModelError> {
    #[derive(Serialize)]
    struct Basis<'a> {
        level: BoundaryLevel,
        path: &'a str,
        generation: u64,
        prerequisites: &'a [ReviewPrerequisite],
        git_evidence_digest: &'a str,
    }
    serde_json::to_vec(&Basis {
        level,
        path,
        generation,
        prerequisites,
        git_evidence_digest,
    })
    .map(|bytes| sha256::digest_hex(&bytes))
    .map_err(|error| ReviewGraphModelError::Serialize(error.to_string()))
}

fn canonical_path(path: String) -> Result<HierarchyPath, ReviewGraphModelError> {
    let parsed = HierarchyPath::parse(&path)
        .map_err(|_| ReviewGraphModelError::InvalidPath(path.clone()))?;
    if parsed.to_string() != path {
        return Err(ReviewGraphModelError::InvalidPath(path));
    }
    Ok(parsed)
}

fn canonical_kind(
    path: String,
    expected: EntityKind,
) -> Result<HierarchyPath, ReviewGraphModelError> {
    let parsed = canonical_path(path)?;
    if parsed.kind() != expected {
        return Err(ReviewGraphModelError::InvalidPath(parsed.to_string()));
    }
    Ok(parsed)
}

fn positive(value: u64) -> Result<(), ReviewGraphModelError> {
    if value == 0 || value > i64::MAX as u64 {
        Err(ReviewGraphModelError::InvalidGeneration)
    } else {
        Ok(())
    }
}

fn cursor(value: u64) -> Result<(), ReviewGraphModelError> {
    if value > i64::MAX as u64 {
        Err(ReviewGraphModelError::InvalidGeneration)
    } else {
        Ok(())
    }
}

fn identifier(field: &'static str, value: String) -> Result<String, ReviewGraphModelError> {
    if value.is_empty()
        || value.len() > MAX_IDENTIFIER_BYTES
        || value.bytes().any(|byte| byte.is_ascii_control())
    {
        Err(ReviewGraphModelError::InvalidIdentifier(field))
    } else {
        Ok(value)
    }
}

fn bounded_text(
    field: &'static str,
    value: String,
    maximum: usize,
) -> Result<String, ReviewGraphModelError> {
    if value.is_empty() || value.len() > maximum || value.chars().any(char::is_control) {
        Err(ReviewGraphModelError::InvalidIdentifier(field))
    } else {
        Ok(value)
    }
}

fn normalize_remote(value: String) -> Result<String, ReviewGraphModelError> {
    let normalized = value.trim().to_owned();
    if normalized.is_empty()
        || normalized.len() > MAX_IDENTIFIER_BYTES
        || normalized.chars().any(char::is_control)
    {
        Err(ReviewGraphModelError::InvalidIdentifier("remote"))
    } else {
        Ok(normalized)
    }
}

fn exact_sha1(value: String) -> Result<String, ReviewGraphModelError> {
    if value.len() == 40
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        Ok(value)
    } else {
        Err(ReviewGraphModelError::InvalidDigest("remote_main_commit"))
    }
}

fn digest(field: &'static str, value: String) -> Result<String, ReviewGraphModelError> {
    let Some(hex) = value.strip_prefix("sha256:") else {
        return Err(ReviewGraphModelError::InvalidDigest(field));
    };
    if hex.len() != 64
        || !hex
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(ReviewGraphModelError::InvalidDigest(field));
    }
    Ok(value)
}

fn normalize_identifiers(
    field: &'static str,
    mut values: Vec<String>,
    maximum: usize,
) -> Result<Vec<String>, ReviewGraphModelError> {
    if values.len() > maximum {
        return Err(ReviewGraphModelError::TooManyRows(field));
    }
    for value in &values {
        identifier(field, value.clone())?;
    }
    values.sort();
    if values.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(ReviewGraphModelError::Duplicate(field));
    }
    Ok(values)
}

fn action_key(workspace_id: &str, path: &str, generation: u64, action_id: &str) -> String {
    format!("{workspace_id}\0{path}\0{generation:020}\0{action_id}")
}

fn receipt_key(workspace_id: &str, receipt_id: &str) -> String {
    format!("{workspace_id}\0{receipt_id}")
}
