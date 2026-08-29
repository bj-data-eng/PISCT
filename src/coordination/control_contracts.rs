use std::{collections::BTreeSet, fmt};

use serde::Serialize;

use super::{
    domain::{GitObjectId, SectionId},
    path::{EntityKind, HierarchyPath, RevisionPath},
    role::FrozenSpecificationSectionTarget,
    role::control_contract::{
        AvailableCycleInput, BoundaryFindingInput, ChangesRequestedReviewReportInput,
        CheckoutSelectionInput, CleanReviewReportInput, CoordinatorCreateRequest,
        CycleCleanupRootInput, CycleCleanupSubmissionInput, MAX_AUTHORED_LIST_ITEMS,
        MAX_CONTROL_TEXT_BYTES, MAX_FINDING_DETAIL_BYTES, MAX_FINDING_SUMMARY_BYTES,
        MAX_PREDECESSOR_PUBLICATIONS, PlanningFindingInput, PredecessorPublicationInput,
        SprawlVerdictInput, SubmissionOutcomeInput,
    },
    sha256,
};

#[cfg(test)]
use super::role::control_contract::{
    AssignmentSummaryView, CoordinatorNextOutcome, CoordinatorNextRequest, CoordinatorNextResult,
    CoordinatorStatusRequest, PromptRequestGuard, RecoveryContinuationRequest, RecoveryPageInput,
    RecoveryStatusResult, VerificationState,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ControlModelError {
    InvalidPath { field: &'static str, path: String },
    InvalidReviewLevel { path: String },
    InvalidPrerequisite { path: String },
    MissingPrerequisite { path: String },
    UnexpectedPrerequisite { path: String },
    ReviewNotAccepted,
    ZeroValue { field: &'static str },
    ValueTooLarge { field: &'static str },
    EmptyText { field: &'static str },
    InvalidText { field: &'static str },
    TextTooLong { field: &'static str, maximum: usize },
    EmptyList { field: &'static str },
    TooManyItems { field: &'static str },
    Duplicate { field: &'static str, value: String },
    InvalidDigest { field: &'static str },
}

impl fmt::Display for ControlModelError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPath { field, path } => write!(formatter, "invalid {field} path '{path}'"),
            Self::InvalidReviewLevel { path } => {
                write!(
                    formatter,
                    "'{path}' has no task/cycle/initiative/project review"
                )
            }
            Self::InvalidPrerequisite { path } => {
                write!(
                    formatter,
                    "review prerequisite '{path}' has the wrong boundary"
                )
            }
            Self::MissingPrerequisite { path } => {
                write!(
                    formatter,
                    "review prerequisite '{path}' has no accepted receipt"
                )
            }
            Self::UnexpectedPrerequisite { path } => {
                write!(
                    formatter,
                    "accepted review receipt '{path}' is not applicable"
                )
            }
            Self::ReviewNotAccepted => formatter
                .write_str("only an accepted review decision creates a prerequisite receipt"),
            Self::ZeroValue { field } => write!(formatter, "{field} must be positive"),
            Self::ValueTooLarge { field } => write!(formatter, "{field} exceeds i64::MAX"),
            Self::EmptyText { field } => write!(formatter, "{field} must not be empty"),
            Self::InvalidText { field } => {
                write!(formatter, "{field} contains invalid control text")
            }
            Self::TextTooLong { field, maximum } => {
                write!(formatter, "{field} exceeds {maximum} UTF-8 bytes")
            }
            Self::EmptyList { field } => write!(formatter, "{field} must not be empty"),
            Self::TooManyItems { field } => write!(formatter, "{field} exceeds its row bound"),
            Self::Duplicate { field, value } => {
                write!(formatter, "{field} contains duplicate '{value}'")
            }
            Self::InvalidDigest { field } => write!(formatter, "{field} is not a canonical digest"),
        }
    }
}

impl std::error::Error for ControlModelError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ReviewLevel {
    Task,
    Cycle,
    Initiative,
    Project,
}

impl ReviewLevel {
    pub(super) fn for_path(path: &HierarchyPath) -> Result<Self, ControlModelError> {
        match path.kind() {
            EntityKind::Task => Ok(Self::Task),
            EntityKind::Cycle => Ok(Self::Cycle),
            EntityKind::Initiative => Ok(Self::Initiative),
            EntityKind::Project => Ok(Self::Project),
            EntityKind::Sequence => Err(ControlModelError::InvalidReviewLevel {
                path: path.to_string(),
            }),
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum ReviewDisposition {
    Accepted,
    ChangesRequested,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct ReviewDecision {
    disposition: ReviewDisposition,
    evidence_id: String,
}

impl ReviewDecision {
    pub(super) fn accepted(evidence_id: impl Into<String>) -> Self {
        Self {
            disposition: ReviewDisposition::Accepted,
            evidence_id: evidence_id.into(),
        }
    }

    pub(super) fn changes_requested(evidence_id: impl Into<String>) -> Self {
        Self {
            disposition: ReviewDisposition::ChangesRequested,
            evidence_id: evidence_id.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub(super) struct AcceptedReviewReceipt {
    level: ReviewLevel,
    path: HierarchyPath,
    generation: u64,
    receipt_id: String,
    evidence_id: String,
}

impl AcceptedReviewReceipt {
    pub(super) fn from_decision(
        path: HierarchyPath,
        generation: u64,
        receipt_id: impl Into<String>,
        decision: ReviewDecision,
    ) -> Result<Self, ControlModelError> {
        positive("generation", generation)?;
        if decision.disposition != ReviewDisposition::Accepted {
            return Err(ControlModelError::ReviewNotAccepted);
        }
        Ok(Self {
            level: ReviewLevel::for_path(&path)?,
            path,
            generation,
            receipt_id: nonempty("receipt_id", receipt_id.into())?,
            evidence_id: nonempty("evidence_id", decision.evidence_id)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct FrozenReviewBasis {
    level: ReviewLevel,
    path: HierarchyPath,
    applicable_prerequisites: Vec<HierarchyPath>,
    prerequisites: Vec<AcceptedReviewReceipt>,
    git_evidence_digest: String,
    semantic_digest: String,
}

impl FrozenReviewBasis {
    pub(super) fn freeze(
        level: ReviewLevel,
        path: HierarchyPath,
        mut applicable_prerequisites: Vec<HierarchyPath>,
        mut prerequisites: Vec<AcceptedReviewReceipt>,
        git_evidence_digest: impl Into<String>,
    ) -> Result<Self, ControlModelError> {
        if ReviewLevel::for_path(&path)? != level {
            return Err(ControlModelError::InvalidReviewLevel {
                path: path.to_string(),
            });
        }
        let required = level.prerequisite();
        if required.is_none() {
            if let Some(prerequisite) = applicable_prerequisites.first() {
                return Err(ControlModelError::InvalidPrerequisite {
                    path: prerequisite.to_string(),
                });
            }
            if let Some(receipt) = prerequisites.first() {
                return Err(ControlModelError::UnexpectedPrerequisite {
                    path: receipt.path.to_string(),
                });
            }
        } else if applicable_prerequisites.is_empty() {
            return Err(ControlModelError::EmptyList {
                field: "applicable review prerequisites",
            });
        }
        for prerequisite in &applicable_prerequisites {
            if Some(ReviewLevel::for_path(prerequisite)?) != required
                || review_parent(prerequisite) != Some(path.clone())
            {
                return Err(ControlModelError::InvalidPrerequisite {
                    path: prerequisite.to_string(),
                });
            }
        }
        applicable_prerequisites.sort();
        for pair in applicable_prerequisites.windows(2) {
            if pair[0] == pair[1] {
                return Err(ControlModelError::Duplicate {
                    field: "applicable review prerequisites",
                    value: pair[0].to_string(),
                });
            }
        }
        for receipt in &prerequisites {
            if Some(receipt.level) != required || review_parent(&receipt.path) != Some(path.clone())
            {
                return Err(ControlModelError::InvalidPrerequisite {
                    path: receipt.path.to_string(),
                });
            }
        }
        prerequisites.sort();
        for pair in prerequisites.windows(2) {
            if pair[0].path == pair[1].path {
                return Err(ControlModelError::Duplicate {
                    field: "prerequisite receipts",
                    value: pair[0].path.to_string(),
                });
            }
        }
        for prerequisite in &applicable_prerequisites {
            if !prerequisites
                .iter()
                .any(|receipt| receipt.path == *prerequisite)
            {
                return Err(ControlModelError::MissingPrerequisite {
                    path: prerequisite.to_string(),
                });
            }
        }
        for receipt in &prerequisites {
            if !applicable_prerequisites.contains(&receipt.path) {
                return Err(ControlModelError::UnexpectedPrerequisite {
                    path: receipt.path.to_string(),
                });
            }
        }
        let git_evidence_digest =
            semantic_digest("git_evidence_digest", git_evidence_digest.into())?;
        #[derive(Serialize)]
        struct DigestBasis<'a> {
            level: ReviewLevel,
            path: &'a HierarchyPath,
            applicable_prerequisites: &'a [HierarchyPath],
            prerequisites: &'a [AcceptedReviewReceipt],
            git_evidence_digest: &'a str,
        }
        let encoded = serde_json::to_vec(&DigestBasis {
            level,
            path: &path,
            applicable_prerequisites: &applicable_prerequisites,
            prerequisites: &prerequisites,
            git_evidence_digest: &git_evidence_digest,
        })
        .expect("closed review basis serialization cannot fail");
        Ok(Self {
            level,
            path,
            applicable_prerequisites,
            prerequisites,
            git_evidence_digest,
            semantic_digest: sha256::digest_hex(&encoded),
        })
    }

    pub(super) fn digest(&self) -> &str {
        &self.semantic_digest
    }

    pub(super) fn prerequisite_paths(&self) -> Vec<String> {
        self.prerequisites
            .iter()
            .map(|receipt| receipt.path.to_string())
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct MaterializationAffordance {
    path: HierarchyPath,
    title: String,
    outcome: String,
    repository: String,
    specification_sections: Vec<FrozenSpecificationSectionTarget>,
    entry_conditions: Vec<String>,
    exit_evidence: Vec<String>,
    handoff: String,
    sequence_path: HierarchyPath,
    sequence_generation: u64,
    sequence_digest: String,
    predecessor_publications: Vec<PredecessorPublicationInput>,
    expected_workspace_cursor: u64,
    authorization: super::role::CoordinatorCreateReference,
    availability_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct NormalizedCheckoutRequest {
    scope: HierarchyPath,
    selection: NormalizedCheckoutGuard,
}

impl NormalizedCheckoutRequest {
    pub(super) fn normalize(
        scope: String,
        selection: CheckoutSelectionInput,
    ) -> Result<Self, ControlModelError> {
        let scope = HierarchyPath::parse(&scope).map_err(|_| ControlModelError::InvalidPath {
            field: "scope",
            path: scope,
        })?;
        Ok(Self {
            scope,
            selection: NormalizedCheckoutGuard::normalize(selection)?,
        })
    }

    pub(super) const fn scope(&self) -> &HierarchyPath {
        &self.scope
    }

    pub(super) const fn selection(&self) -> &NormalizedCheckoutGuard {
        &self.selection
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct NormalizedCheckoutGuard {
    path: HierarchyPath,
    generation: u64,
    role: super::role::RoleInput,
    action: super::role::ActionInput,
    eligibility_digest: String,
    affordance_cursor: u64,
}

impl NormalizedCheckoutGuard {
    pub(super) fn normalize(input: CheckoutSelectionInput) -> Result<Self, ControlModelError> {
        let path =
            HierarchyPath::parse(&input.path).map_err(|_| ControlModelError::InvalidPath {
                field: "path",
                path: input.path,
            })?;
        positive("generation", input.generation)?;
        cursor("affordance_cursor", input.affordance_cursor)?;
        Ok(Self {
            path,
            generation: input.generation,
            role: input.role,
            action: input.action,
            eligibility_digest: semantic_digest("eligibility_digest", input.eligibility_digest)?,
            affordance_cursor: input.affordance_cursor,
        })
    }

    pub(super) const fn path(&self) -> &HierarchyPath {
        &self.path
    }

    pub(super) const fn generation(&self) -> u64 {
        self.generation
    }

    pub(super) const fn role(&self) -> super::role::RoleInput {
        self.role
    }

    pub(super) const fn action(&self) -> super::role::ActionInput {
        self.action
    }

    pub(super) fn eligibility_digest(&self) -> &str {
        self.eligibility_digest.as_str()
    }

    pub(super) const fn affordance_cursor(&self) -> u64 {
        self.affordance_cursor
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "disposition", rename_all = "snake_case")]
pub(super) enum NormalizedSubmissionOutcome {
    Blocked {
        summary: String,
    },
    ReturnedAssignment {
        summary: String,
    },
    Completed,
    CycleCleanup {
        submission: CycleCleanupSubmissionInput,
    },
    Sprawl {
        verdict: SprawlVerdictInput,
        normalized_result: Vec<u8>,
    },
    Accepted {
        report_kind: ReviewReportKind,
    },
    ChangesRequested {
        report: NormalizedReviewReport,
    },
}

impl NormalizedSubmissionOutcome {
    pub(super) fn normalize(input: SubmissionOutcomeInput) -> Result<Self, ControlModelError> {
        match input {
            SubmissionOutcomeInput::Blocked(input) => Ok(Self::Blocked {
                summary: bounded_text("summary", input.summary, MAX_CONTROL_TEXT_BYTES)?,
            }),
            SubmissionOutcomeInput::ReturnedAssignment(input) => Ok(Self::ReturnedAssignment {
                summary: bounded_text("summary", input.summary, MAX_CONTROL_TEXT_BYTES)?,
            }),
            SubmissionOutcomeInput::Completed(_) => Ok(Self::Completed),
            SubmissionOutcomeInput::CycleCleanup(mut input) => {
                input.process_audit.evidence = bounded_text(
                    "process_audit.evidence",
                    input.process_audit.evidence,
                    65_536,
                )?;
                for root in &mut input.authority_roots {
                    match root {
                        CycleCleanupRootInput::Cleaned {
                            outcome_evidence, ..
                        } => {
                            *outcome_evidence = bounded_text(
                                "authority_roots.outcome_evidence",
                                std::mem::take(outcome_evidence),
                                65_536,
                            )?;
                        }
                        CycleCleanupRootInput::NotApplicable {
                            repository_kind_evidence,
                            ..
                        } => {
                            *repository_kind_evidence = bounded_text(
                                "authority_roots.repository_kind_evidence",
                                std::mem::take(repository_kind_evidence),
                                65_536,
                            )?;
                        }
                    }
                }
                if input.authority_roots.is_empty()
                    || input.authority_roots.len() > MAX_AUTHORED_LIST_ITEMS
                {
                    return Err(ControlModelError::EmptyList {
                        field: "authority_roots",
                    });
                }
                input.failure_summary = input
                    .failure_summary
                    .map(|summary| bounded_text("failure_summary", summary, MAX_CONTROL_TEXT_BYTES))
                    .transpose()?;
                Ok(Self::CycleCleanup { submission: input })
            }
            SubmissionOutcomeInput::Sprawl(input) => Ok(Self::Sprawl {
                verdict: input.verdict,
                normalized_result: bounded_text(
                    "normalized_result",
                    input.normalized_result,
                    65_536,
                )?
                .into_bytes(),
            }),
            SubmissionOutcomeInput::Accepted(input) => Ok(Self::Accepted {
                report_kind: match input.report {
                    CleanReviewReportInput::Planning(_) => ReviewReportKind::Planning,
                    CleanReviewReportInput::Boundary(_) => ReviewReportKind::Boundary,
                },
            }),
            SubmissionOutcomeInput::ChangesRequested(input) => Ok(Self::ChangesRequested {
                report: NormalizedReviewReport::normalize(input.report)?,
            }),
            SubmissionOutcomeInput::PlanningSession(_) => Err(ControlModelError::InvalidText {
                field: "planning_session_outcome",
            }),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ReviewReportKind {
    Planning,
    Boundary,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct NormalizedReviewReport {
    kind: ReviewReportKind,
    findings: Vec<NormalizedReviewFinding>,
}

impl NormalizedReviewReport {
    fn normalize(input: ChangesRequestedReviewReportInput) -> Result<Self, ControlModelError> {
        let (kind, mut findings) = match input {
            ChangesRequestedReviewReportInput::Planning(report) => (
                ReviewReportKind::Planning,
                report
                    .findings
                    .into_iter()
                    .map(normalize_planning_finding)
                    .collect::<Result<Vec<_>, _>>()?,
            ),
            ChangesRequestedReviewReportInput::Boundary(report) => (
                ReviewReportKind::Boundary,
                report
                    .findings
                    .into_iter()
                    .map(normalize_boundary_finding)
                    .collect::<Result<Vec<_>, _>>()?,
            ),
        };
        findings.sort_by(|left, right| {
            (
                &left.target,
                severity_rank(left.severity),
                &left.summary,
                &left.detail,
            )
                .cmp(&(
                    &right.target,
                    severity_rank(right.severity),
                    &right.summary,
                    &right.detail,
                ))
        });
        for pair in findings.windows(2) {
            if pair[0] == pair[1] {
                return Err(ControlModelError::Duplicate {
                    field: "findings",
                    value: pair[0].target.clone(),
                });
            }
        }
        Ok(Self { kind, findings })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct NormalizedReviewFinding {
    target: String,
    severity: super::role::FindingSeverityInput,
    summary: String,
    detail: String,
}

const fn severity_rank(severity: super::role::FindingSeverityInput) -> u8 {
    match severity {
        super::role::FindingSeverityInput::Low => 0,
        super::role::FindingSeverityInput::Medium => 1,
        super::role::FindingSeverityInput::High => 2,
        super::role::FindingSeverityInput::Critical => 3,
    }
}

fn normalize_planning_finding(
    finding: PlanningFindingInput,
) -> Result<NormalizedReviewFinding, ControlModelError> {
    let revision = super::path::RevisionPath::parse(&finding.revision_path).map_err(|_| {
        ControlModelError::InvalidPath {
            field: "revision_path",
            path: finding.revision_path,
        }
    })?;
    let section_id = nonempty("section_id", finding.section_id)?;
    Ok(NormalizedReviewFinding {
        target: format!("{revision}#{section_id}"),
        severity: finding.severity,
        summary: bounded_text(
            "finding summary",
            finding.summary,
            MAX_FINDING_SUMMARY_BYTES,
        )?,
        detail: bounded_text("finding detail", finding.detail, MAX_FINDING_DETAIL_BYTES)?,
    })
}

fn normalize_boundary_finding(
    finding: BoundaryFindingInput,
) -> Result<NormalizedReviewFinding, ControlModelError> {
    let task = parse_kind("task_path", &finding.task_path, EntityKind::Task)?;
    positive("task_generation", finding.task_generation)?;
    Ok(NormalizedReviewFinding {
        target: format!("{task}/g{}", finding.task_generation),
        severity: finding.severity,
        summary: bounded_text(
            "finding summary",
            finding.summary,
            MAX_FINDING_SUMMARY_BYTES,
        )?,
        detail: bounded_text("finding detail", finding.detail, MAX_FINDING_DETAIL_BYTES)?,
    })
}

impl MaterializationAffordance {
    pub(super) fn normalize(input: AvailableCycleInput) -> Result<Self, ControlModelError> {
        let path = parse_kind("path", &input.path, EntityKind::Cycle)?;
        let sequence_path =
            parse_kind("sequence_path", &input.sequence_path, EntityKind::Sequence)?;
        if path.parent().as_ref() != Some(&sequence_path) {
            return Err(ControlModelError::InvalidPath {
                field: "path",
                path: input.path,
            });
        }
        positive("sequence_generation", input.sequence_generation)?;
        cursor("expected_workspace_cursor", input.expected_workspace_cursor)?;
        positive("authorization.generation", input.authorization.generation)?;
        let mut predecessor_publications = input.predecessor_publications;
        if predecessor_publications.len() > MAX_PREDECESSOR_PUBLICATIONS {
            return Err(ControlModelError::TooManyItems {
                field: "predecessor_publications",
            });
        }
        for predecessor in &predecessor_publications {
            let predecessor_path = parse_kind(
                "predecessor_publications.cycle_path",
                &predecessor.cycle_path,
                EntityKind::Cycle,
            )?;
            if predecessor_path.parent().as_ref() != Some(&sequence_path) {
                return Err(ControlModelError::InvalidPath {
                    field: "predecessor_publications.cycle_path",
                    path: predecessor.cycle_path.clone(),
                });
            }
            positive("predecessor cycle_generation", predecessor.cycle_generation)?;
            nonempty(
                "publication_receipt_id",
                predecessor.publication_receipt_id.clone(),
            )?;
            nonempty("remote", predecessor.remote.clone())?;
            GitObjectId::parse(predecessor.remote_main_commit.clone()).map_err(|_| {
                ControlModelError::InvalidDigest {
                    field: "remote_main_commit",
                }
            })?;
        }
        predecessor_publications.sort_by(|left, right| {
            let left = HierarchyPath::parse(&left.cycle_path).expect("validated predecessor path");
            let right =
                HierarchyPath::parse(&right.cycle_path).expect("validated predecessor path");
            left.cmp(&right)
        });
        for pair in predecessor_publications.windows(2) {
            if pair[0].cycle_path == pair[1].cycle_path {
                return Err(ControlModelError::Duplicate {
                    field: "predecessor_publications",
                    value: pair[0].cycle_path.clone(),
                });
            }
        }
        let title = text("title", input.title)?;
        let outcome = text("outcome", input.outcome)?;
        let repository = text("repository", input.repository)?;
        let specification_sections = frozen_specification_targets(input.specification_sections)?;
        let entry_conditions = text_list("entry_conditions", input.entry_conditions)?;
        let exit_evidence = text_list("exit_evidence", input.exit_evidence)?;
        let handoff = text("handoff", input.handoff)?;
        let sequence_digest = semantic_digest("sequence_digest", input.sequence_digest)?;
        semantic_digest(
            "authorization.context_digest",
            input.authorization.context_digest.clone(),
        )?;
        #[derive(Serialize)]
        struct AvailabilityBasis<'a> {
            path: &'a HierarchyPath,
            title: &'a str,
            outcome: &'a str,
            repository: &'a str,
            specification_sections: &'a [FrozenSpecificationSectionTarget],
            entry_conditions: &'a [String],
            exit_evidence: &'a [String],
            handoff: &'a str,
            sequence_path: &'a HierarchyPath,
            sequence_generation: u64,
            sequence_digest: &'a str,
            predecessor_publications: &'a [PredecessorPublicationInput],
        }
        let encoded = serde_json::to_vec(&AvailabilityBasis {
            path: &path,
            title: &title,
            outcome: &outcome,
            repository: &repository,
            specification_sections: &specification_sections,
            entry_conditions: &entry_conditions,
            exit_evidence: &exit_evidence,
            handoff: &handoff,
            sequence_path: &sequence_path,
            sequence_generation: input.sequence_generation,
            sequence_digest: &sequence_digest,
            predecessor_publications: &predecessor_publications,
        })
        .expect("closed availability basis serialization cannot fail");
        Ok(Self {
            path,
            title,
            outcome,
            repository,
            specification_sections,
            entry_conditions,
            exit_evidence,
            handoff,
            sequence_path,
            sequence_generation: input.sequence_generation,
            sequence_digest,
            predecessor_publications,
            expected_workspace_cursor: input.expected_workspace_cursor,
            authorization: input.authorization,
            availability_digest: sha256::digest_hex(&encoded),
        })
    }

    pub(super) fn predecessor_paths(&self) -> Vec<&str> {
        self.predecessor_publications
            .iter()
            .map(|predecessor| predecessor.cycle_path.as_str())
            .collect()
    }

    pub(super) fn availability_digest(&self) -> &str {
        &self.availability_digest
    }

    pub(super) fn materialize_request(&self) -> CoordinatorCreateRequest {
        CoordinatorCreateRequest::materialize_from(self)
    }
}

impl CoordinatorCreateRequest {
    fn materialize_from(affordance: &MaterializationAffordance) -> Self {
        Self::MaterializeCycle {
            path: affordance.path.to_string(),
            expected_workspace_cursor: affordance.expected_workspace_cursor,
            authorization: affordance.authorization.clone(),
            sequence_path: affordance.sequence_path.to_string(),
            sequence_generation: affordance.sequence_generation,
            sequence_digest: affordance.sequence_digest.clone(),
            predecessor_publications: affordance.predecessor_publications.clone(),
            availability_digest: affordance.availability_digest.clone(),
        }
    }
}

fn parse_kind(
    field: &'static str,
    authored: &str,
    kind: EntityKind,
) -> Result<HierarchyPath, ControlModelError> {
    let path = HierarchyPath::parse(authored).map_err(|_| ControlModelError::InvalidPath {
        field,
        path: authored.to_owned(),
    })?;
    if path.kind() != kind {
        return Err(ControlModelError::InvalidPath {
            field,
            path: authored.to_owned(),
        });
    }
    Ok(path)
}

fn review_parent(path: &HierarchyPath) -> Option<HierarchyPath> {
    match path.kind() {
        EntityKind::Cycle => path.parent().and_then(|sequence| sequence.parent()),
        _ => path.parent(),
    }
}

fn positive(field: &'static str, value: u64) -> Result<(), ControlModelError> {
    if value == 0 {
        Err(ControlModelError::ZeroValue { field })
    } else {
        cursor(field, value)
    }
}

fn cursor(field: &'static str, value: u64) -> Result<(), ControlModelError> {
    if value > i64::MAX as u64 {
        Err(ControlModelError::ValueTooLarge { field })
    } else {
        Ok(())
    }
}

fn nonempty(field: &'static str, value: String) -> Result<String, ControlModelError> {
    if value.is_empty() {
        Err(ControlModelError::EmptyText { field })
    } else {
        Ok(value)
    }
}

fn semantic_digest(field: &'static str, value: String) -> Result<String, ControlModelError> {
    let Some(hex) = value.strip_prefix("sha256:") else {
        return Err(ControlModelError::InvalidDigest { field });
    };
    if hex.len() != 64
        || !hex
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(ControlModelError::InvalidDigest { field });
    }
    Ok(value)
}

fn text(field: &'static str, authored: String) -> Result<String, ControlModelError> {
    bounded_text(field, authored, MAX_CONTROL_TEXT_BYTES)
}

fn bounded_text(
    field: &'static str,
    authored: String,
    maximum: usize,
) -> Result<String, ControlModelError> {
    let normalized = authored.replace("\r\n", "\n").replace('\r', "\n");
    let normalized = normalized.trim().to_owned();
    if normalized.is_empty() {
        return Err(ControlModelError::EmptyText { field });
    }
    if normalized
        .chars()
        .any(|character| character.is_control() && !matches!(character, '\n' | '\t'))
    {
        return Err(ControlModelError::InvalidText { field });
    }
    if normalized.len() > maximum {
        return Err(ControlModelError::TextTooLong { field, maximum });
    }
    Ok(normalized)
}

fn text_list(field: &'static str, authored: Vec<String>) -> Result<Vec<String>, ControlModelError> {
    if authored.is_empty() {
        return Err(ControlModelError::EmptyList { field });
    }
    if authored.len() > MAX_AUTHORED_LIST_ITEMS {
        return Err(ControlModelError::TooManyItems { field });
    }
    let mut seen = BTreeSet::new();
    let mut normalized = Vec::with_capacity(authored.len());
    for value in authored {
        let value = text(field, value)?;
        if !seen.insert(value.clone()) {
            return Err(ControlModelError::Duplicate { field, value });
        }
        normalized.push(value);
    }
    Ok(normalized)
}

fn frozen_specification_targets(
    authored: Vec<FrozenSpecificationSectionTarget>,
) -> Result<Vec<FrozenSpecificationSectionTarget>, ControlModelError> {
    const FIELD: &str = "specification_sections";
    if authored.is_empty() {
        return Err(ControlModelError::EmptyList { field: FIELD });
    }
    if authored.len() > MAX_AUTHORED_LIST_ITEMS {
        return Err(ControlModelError::TooManyItems { field: FIELD });
    }
    let mut seen = BTreeSet::new();
    for target in &authored {
        let revision = RevisionPath::parse(&target.revision_path).map_err(|_| {
            ControlModelError::InvalidPath {
                field: FIELD,
                path: target.revision_path.clone(),
            }
        })?;
        if !matches!(
            revision.document().kind(),
            EntityKind::Project | EntityKind::Initiative
        ) || SectionId::parse(target.section_id.clone()).is_err()
        {
            return Err(ControlModelError::InvalidPath {
                field: FIELD,
                path: format!("{}#{}", target.revision_path, target.section_id),
            });
        }
        if !seen.insert((target.revision_path.clone(), target.section_id.clone())) {
            return Err(ControlModelError::Duplicate {
                field: FIELD,
                value: format!("{}#{}", target.revision_path, target.section_id),
            });
        }
    }
    Ok(authored)
}

#[test]
fn central_loop_contracts_close_unions_bounds_and_unknown_fields() {
    assert!(
        serde_json::from_value::<CoordinatorStatusRequest>(serde_json::json!({
            "concern": "workspace",
            "path": "P01"
        }))
        .is_err()
    );
    assert!(
        serde_json::from_value::<CoordinatorStatusRequest>(serde_json::json!({
            "concern": "review_records",
            "path": "P01",
            "page": {"review_cursor": null, "finding_after": null, "limit": 128}
        }))
        .is_err()
    );
    for concern in ["review_records", "recovery"] {
        serde_json::from_value::<CoordinatorStatusRequest>(serde_json::json!({
            "concern": concern,
            "path": "P01"
        }))
        .expect("omitting the whole page selects the first-page default");
        assert!(
            serde_json::from_value::<CoordinatorStatusRequest>(serde_json::json!({
                "concern": concern,
                "path": "P01",
                "page": null
            }))
            .is_err(),
            "{concern} must reject an explicit null page"
        );
        assert!(
            serde_json::from_value::<CoordinatorStatusRequest>(serde_json::json!({
                "concern": concern,
                "path": "P01",
                "page": {"limit": 128}
            }))
            .is_err(),
            "{concern} must reject a partial page"
        );
        assert!(
            serde_json::from_value::<CoordinatorStatusRequest>(serde_json::json!({
                "concern": concern,
                "path": "P01",
                "page": {
                    "review_cursor": null,
                    "finding_after": null,
                    "evidence_after": null,
                    "recovery_cursor": null,
                    "after": null,
                    "limit": 128,
                    "unknown": true
                }
            }))
            .is_err(),
            "{concern} must reject unknown page fields"
        );
    }
    assert!(
        serde_json::from_value::<CoordinatorStatusRequest>(serde_json::json!({
            "concern": "recovery",
            "path": "P01",
            "page": {"recovery_cursor": null, "after": null, "limit": 0}
        }))
        .is_err()
    );

    for state in [
        "passed",
        "failed",
        "not_applicable",
        "incomplete",
        "unsafe_cleanup",
    ] {
        serde_json::from_value::<VerificationState>(serde_json::json!(state))
            .expect("the exact verification state is accepted");
    }
    assert!(serde_json::from_value::<VerificationState>(serde_json::json!("timed_out")).is_err());

    assert!(
        serde_json::from_value::<CoordinatorNextRequest>(serde_json::json!({
            "mode": "inspect",
            "scope": "P01",
            "selection": {}
        }))
        .is_err()
    );
    let checkout_guard = serde_json::from_value::<
        super::role::control_contract::CheckoutSelectionInput,
    >(serde_json::json!({
        "path": "P01/I01/S01/C01/T01",
        "generation": 1,
        "role": "worker",
        "action": "implement",
        "eligibility_digest": digest('f'),
        "affordance_cursor": 4
    }))
    .expect("authored checkout guard");
    assert!(NormalizedCheckoutGuard::normalize(checkout_guard).is_ok());
    assert!(
        serde_json::from_value::<CoordinatorCreateRequest>(serde_json::json!({
            "operation": "materialize_cycle",
            "path": "P01/I01/S01/C01",
            "expected_workspace_cursor": 3,
            "authorization": {"path":"P01/I01/S01","generation":1,"context_digest":"sha256:aa"},
            "sequence_path": "P01/I01/S01",
            "sequence_generation": 0,
            "sequence_digest": "sha256:bb",
            "predecessor_publications": [],
            "availability_digest": "sha256:cc"
        }))
        .is_err()
    );

    assert!(
        serde_json::from_value::<SubmissionOutcomeInput>(serde_json::json!({
            "disposition": "completed",
            "summary": null
        }))
        .is_err()
    );
    assert!(
        serde_json::from_value::<SubmissionOutcomeInput>(serde_json::json!({
            "disposition": "changes_requested",
            "summary": "mixed",
            "report": {"kind":"boundary","disposition":"changes_requested","findings":[]}
        }))
        .is_err()
    );
    let oversized_summary = serde_json::from_value::<SubmissionOutcomeInput>(serde_json::json!({
        "disposition": "blocked",
        "summary": "x".repeat(MAX_CONTROL_TEXT_BYTES + 1)
    }))
    .expect("authored submission shape");
    assert!(NormalizedSubmissionOutcome::normalize(oversized_summary).is_err());

    let duplicate_findings = serde_json::from_value::<SubmissionOutcomeInput>(serde_json::json!({
        "disposition": "changes_requested",
        "report": {
            "kind": "boundary",
            "disposition": "changes_requested",
            "findings": [
                {
                    "task_path": "P01/I01/S01/C01/T01",
                    "task_generation": 1,
                    "severity": "high",
                    "summary": "Fix it",
                    "detail": "Exact duplicate"
                },
                {
                    "task_path": "P01/I01/S01/C01/T01",
                    "task_generation": 1,
                    "severity": "high",
                    "summary": "Fix it",
                    "detail": "Exact duplicate"
                }
            ]
        }
    }))
    .expect("authored duplicate finding shape");
    assert!(NormalizedSubmissionOutcome::normalize(duplicate_findings).is_err());

    let status_schema = serde_json::Value::Object(
        (*rmcp::handler::server::tool::schema_for_input::<CoordinatorStatusRequest>()
            .expect("status schema"))
        .clone(),
    );
    let next_schema =
        serde_json::to_value(schemars::schema_for!(CoordinatorNextResult)).expect("next schema");
    let create_schema = serde_json::to_value(schemars::schema_for!(CoordinatorCreateRequest))
        .expect("create schema");
    let recovery_schema =
        serde_json::to_value(schemars::schema_for!(RecoveryStatusResult)).expect("recovery schema");
    for schema in [&status_schema, &next_schema, &create_schema] {
        assert_schema_objects_are_closed(schema);
    }
    let page_schemas = property_schemas(&status_schema, "page");
    assert_eq!(page_schemas.len(), 2);
    assert!(
        page_schemas
            .iter()
            .all(|schema| !directly_allows_null(schema)),
        "status page schemas permit omission but not explicit null"
    );
    assert_eq!(optional_property_objects(&status_schema, "page"), (2, true));
    assert!(schema_contains(
        schema_values(&status_schema),
        "maximum",
        128
    ));
    assert!(schema_contains(
        schema_values(&next_schema),
        "maxItems",
        256
    ));
    assert!(schema_contains(
        schema_values(&create_schema),
        "maximum",
        i64::MAX
    ));
    assert!(schema_contains(
        &recovery_schema,
        "enum",
        serde_json::json!(["recovery"])
    ));
    assert!(!schema_contains(
        &recovery_schema,
        "enum",
        serde_json::json!(["workspace"])
    ));
    assert_eq!(
        optional_property_objects(&recovery_schema, "page"),
        (1, false)
    );

    let inspected = CoordinatorNextResult::from_outcome(
        CoordinatorNextOutcome::Inspected { assignment: None },
        7,
        None,
        Vec::new(),
        Vec::new(),
    );
    assert_eq!(
        serde_json::to_value(inspected).expect("serialize inspected result"),
        serde_json::json!({
            "mode": "inspect",
            "checkout": {"disposition": "inspected", "reason": "inspection_only"},
            "assignment": null,
            "prompt_request": null,
            "affordance_cursor": 7,
            "scope_action": null,
            "eligible_tasks": [],
            "available_cycles": []
        })
    );

    let checked_out = CoordinatorNextResult::from_outcome(
        CoordinatorNextOutcome::Existing {
            assignment: assignment_summary(),
            prompt_request: PromptRequestGuard {
                path: "P01/I01/S01/C01/T01".to_owned(),
                generation: 2,
                context_digest: digest('a'),
            },
        },
        8,
        None,
        Vec::new(),
        Vec::new(),
    );
    let checked_out = serde_json::to_value(checked_out).expect("serialize checkout result");
    assert_eq!(checked_out["mode"], "checkout");
    assert_eq!(checked_out["checkout"]["disposition"], "existing");
    assert_eq!(checked_out["checkout"]["reason"], "active_assignment");
    assert_eq!(checked_out["prompt_request"]["path"], "P01/I01/S01/C01/T01");

    let recovery_next =
        RecoveryContinuationRequest::new("P01".to_owned(), RecoveryPageInput::default());
    assert_eq!(
        serde_json::to_value(recovery_next).expect("serialize recovery continuation"),
        serde_json::json!({
            "concern": "recovery",
            "path": "P01",
            "page": {"recovery_cursor": null, "after": null, "limit": 128}
        })
    );
}

#[test]
fn review_graph_excludes_sequences_and_requires_accepted_receipts() {
    let sequence = HierarchyPath::parse("P01/I01/S01").expect("sequence path");
    assert!(ReviewLevel::for_path(&sequence).is_err());

    let task_one = accepted_receipt("P01/I01/S01/C01/T10", 2, "receipt-10");
    let task_two = accepted_receipt("P01/I01/S01/C01/T02", 3, "receipt-02");
    let cycle = HierarchyPath::parse("P01/I01/S01/C01").expect("cycle path");
    assert!(
        FrozenReviewBasis::freeze(
            ReviewLevel::Cycle,
            cycle.clone(),
            vec![],
            vec![],
            digest('9')
        )
        .is_err(),
        "a cycle review cannot freeze without accepted task receipts"
    );
    let task_one_path = HierarchyPath::parse("P01/I01/S01/C01/T10").expect("task path");
    let task_two_path = HierarchyPath::parse("P01/I01/S01/C01/T02").expect("task path");
    let first = FrozenReviewBasis::freeze(
        ReviewLevel::Cycle,
        cycle.clone(),
        vec![task_one_path.clone(), task_two_path.clone()],
        vec![task_one.clone(), task_two.clone()],
        digest('9'),
    )
    .expect("accepted task receipts satisfy cycle review");
    let second = FrozenReviewBasis::freeze(
        ReviewLevel::Cycle,
        cycle,
        vec![task_two_path.clone(), task_one_path.clone()],
        vec![task_two, task_one],
        digest('9'),
    )
    .expect("input order is canonicalized");
    assert_eq!(first.digest(), second.digest());
    assert_eq!(
        first.prerequisite_paths(),
        ["P01/I01/S01/C01/T02", "P01/I01/S01/C01/T10"]
    );

    let task_one = accepted_receipt("P01/I01/S01/C01/T10", 2, "receipt-10");
    let task_two = accepted_receipt("P01/I01/S01/C01/T02", 3, "receipt-02");
    let cycle = HierarchyPath::parse("P01/I01/S01/C01").expect("cycle path");
    assert!(
        FrozenReviewBasis::freeze(
            ReviewLevel::Cycle,
            cycle.clone(),
            vec![task_one_path.clone(), task_two_path.clone()],
            vec![task_one.clone()],
            digest('9'),
        )
        .is_err()
    );
    assert!(
        FrozenReviewBasis::freeze(
            ReviewLevel::Cycle,
            cycle.clone(),
            vec![task_one_path.clone()],
            vec![task_one.clone(), task_two.clone()],
            digest('9'),
        )
        .is_err()
    );
    assert!(
        FrozenReviewBasis::freeze(
            ReviewLevel::Cycle,
            cycle.clone(),
            vec![task_one_path.clone(), task_one_path.clone()],
            vec![task_one.clone()],
            digest('9'),
        )
        .is_err()
    );
    assert!(
        FrozenReviewBasis::freeze(
            ReviewLevel::Cycle,
            cycle.clone(),
            vec![task_one_path.clone()],
            vec![task_one.clone(), task_one.clone()],
            digest('9'),
        )
        .is_err()
    );
    assert!(
        FrozenReviewBasis::freeze(
            ReviewLevel::Cycle,
            cycle,
            vec![HierarchyPath::parse("P01/I01/S01/C01").expect("wrong-level cycle path")],
            vec![task_one],
            digest('9'),
        )
        .is_err()
    );

    let initiative = HierarchyPath::parse("P01/I01").expect("initiative path");
    let cycle_path = HierarchyPath::parse("P01/I01/S01/C01").expect("cycle path");
    let cycle_receipt = accepted_receipt("P01/I01/S01/C01", 1, "receipt-cycle");
    let project = HierarchyPath::parse("P01").expect("project path");
    let initiative_path = HierarchyPath::parse("P01/I01").expect("initiative path");
    let initiative_receipt = accepted_receipt("P01/I01", 1, "receipt-initiative");
    for (level, parent) in [
        (ReviewLevel::Initiative, initiative.clone()),
        (ReviewLevel::Project, project.clone()),
    ] {
        assert!(
            FrozenReviewBasis::freeze(level, parent, vec![], vec![], digest('9')).is_err(),
            "every non-task review requires at least one applicable child"
        );
    }
    FrozenReviewBasis::freeze(
        ReviewLevel::Initiative,
        initiative,
        vec![cycle_path],
        vec![cycle_receipt],
        digest('9'),
    )
    .expect("initiative freezes its complete accepted cycle set");
    FrozenReviewBasis::freeze(
        ReviewLevel::Project,
        project,
        vec![initiative_path],
        vec![initiative_receipt],
        digest('9'),
    )
    .expect("project freezes its complete accepted initiative set");
    FrozenReviewBasis::freeze(
        ReviewLevel::Task,
        task_two_path,
        vec![],
        vec![],
        digest('9'),
    )
    .expect("task review retains its exact implementation and Git evidence basis");

    let rejected = ReviewDecision::changes_requested("evidence-rejected");
    assert!(
        AcceptedReviewReceipt::from_decision(
            HierarchyPath::parse("P01/I01/S01/C01/T03").expect("task path"),
            1,
            "receipt-rejected",
            rejected,
        )
        .is_err()
    );
}

#[test]
fn materialization_affordance_binds_complete_availability_basis() {
    let input = AvailableCycleInput {
        path: "P01/I01/S01/C10".to_owned(),
        title: "Cycle ten".to_owned(),
        outcome: "Outcome".to_owned(),
        repository: "pisct".to_owned(),
        specification_sections: vec![FrozenSpecificationSectionTarget::frozen(
            "P01/V01".to_owned(),
            "01991f29-7c00-7000-8000-000000000001".to_owned(),
        )],
        entry_conditions: vec!["Reviewed sequence".to_owned()],
        exit_evidence: vec!["Published main".to_owned()],
        handoff: "Candidate".to_owned(),
        sequence_path: "P01/I01/S01".to_owned(),
        sequence_generation: 4,
        sequence_digest: digest('a'),
        predecessor_publications: vec![
            predecessor("P01/I01/S01/C09", 2, "receipt-09", &"d".repeat(40)),
            predecessor("P01/I01/S01/C02", 7, "receipt-02", &"b".repeat(40)),
        ],
        expected_workspace_cursor: 12,
        authorization: reference(),
    };
    let affordance =
        MaterializationAffordance::normalize(input.clone()).expect("complete availability basis");
    assert_eq!(
        affordance.predecessor_paths(),
        ["P01/I01/S01/C02", "P01/I01/S01/C09"]
    );
    assert_eq!(
        affordance.materialize_request(),
        CoordinatorCreateRequest::materialize_from(&affordance)
    );

    let mut changed = input.clone();
    changed.predecessor_publications[0].remote_main_commit = "e".repeat(40);
    let changed = MaterializationAffordance::normalize(changed).expect("changed valid basis");
    assert_ne!(
        affordance.availability_digest(),
        changed.availability_digest()
    );

    let mut duplicate = input;
    duplicate.predecessor_publications.push(predecessor(
        "P01/I01/S01/C02",
        7,
        "receipt-02",
        &"b".repeat(40),
    ));
    assert!(MaterializationAffordance::normalize(duplicate).is_err());
}

fn accepted_receipt(path: &str, generation: u64, receipt_id: &str) -> AcceptedReviewReceipt {
    AcceptedReviewReceipt::from_decision(
        HierarchyPath::parse(path).expect("canonical path"),
        generation,
        receipt_id,
        ReviewDecision::accepted("evidence-accepted"),
    )
    .expect("accepted review receipt")
}

fn predecessor(
    cycle_path: &str,
    cycle_generation: u64,
    publication_receipt_id: &str,
    remote_main_commit: &str,
) -> PredecessorPublicationInput {
    PredecessorPublicationInput {
        cycle_path: cycle_path.to_owned(),
        cycle_generation,
        publication_receipt_id: publication_receipt_id.to_owned(),
        remote: "origin".to_owned(),
        remote_main_commit: remote_main_commit.to_owned(),
    }
}

fn reference() -> super::role::CoordinatorCreateReference {
    super::role::CoordinatorCreateReference {
        session_id: uuid::Uuid::now_v7().to_string(),
        project_path: "P01".to_owned(),
        generation: 4,
        context_digest: digest('c'),
    }
}

#[cfg(test)]
fn assignment_summary() -> AssignmentSummaryView {
    AssignmentSummaryView {
        path: "P01/I01/S01/C01/T01".to_owned(),
        title: "Task".to_owned(),
        objective_excerpt: "Implement the task".to_owned(),
        generation: 2,
        role: super::role::RoleInput::Worker,
        action: super::role::ActionInput::Implement,
        stage: super::role::LifecycleStageInput::Implementation,
        state: super::role::AssignmentStateInput::CheckedOut,
        context_digest: digest('a'),
        planning_snapshot_digest: digest('b'),
        repository_basis: super::role::RepositoryBasisView {
            repository_root: "/repo".to_owned(),
            worktree_root: "/repo".to_owned(),
            branch: "main".to_owned(),
            base_commit: "a".repeat(40),
            base_tree: "b".repeat(40),
            status_digest: digest('c'),
            authorized_write_paths: vec!["src/coordination".to_owned()],
        },
    }
}

fn digest(character: char) -> String {
    format!("sha256:{}", character.to_string().repeat(64))
}

fn assert_schema_objects_are_closed(schema: &serde_json::Value) {
    match schema {
        serde_json::Value::Object(object) => {
            if object.contains_key("properties") {
                assert_eq!(
                    object.get("additionalProperties"),
                    Some(&serde_json::Value::Bool(false)),
                    "open object schema: {schema}"
                );
            }
            for value in object.values() {
                assert_schema_objects_are_closed(value);
            }
        }
        serde_json::Value::Array(values) => {
            for value in values {
                assert_schema_objects_are_closed(value);
            }
        }
        _ => {}
    }
}

fn schema_values(schema: &serde_json::Value) -> &serde_json::Value {
    schema
}

fn property_schemas<'a>(
    schema: &'a serde_json::Value,
    property: &str,
) -> Vec<&'a serde_json::Value> {
    fn visit<'a>(
        schema: &'a serde_json::Value,
        property: &str,
        matches: &mut Vec<&'a serde_json::Value>,
    ) {
        match schema {
            serde_json::Value::Object(object) => {
                if let Some(value) = object
                    .get("properties")
                    .and_then(serde_json::Value::as_object)
                    .and_then(|properties| properties.get(property))
                {
                    matches.push(value);
                }
                for value in object.values() {
                    visit(value, property, matches);
                }
            }
            serde_json::Value::Array(values) => {
                for value in values {
                    visit(value, property, matches);
                }
            }
            _ => {}
        }
    }

    let mut matches = Vec::new();
    visit(schema, property, &mut matches);
    matches
}

fn directly_allows_null(schema: &serde_json::Value) -> bool {
    let is_null_type = |candidate: &serde_json::Value| match candidate.get("type") {
        Some(serde_json::Value::String(kind)) => kind == "null",
        Some(serde_json::Value::Array(kinds)) => kinds.iter().any(|kind| kind == "null"),
        _ => false,
    };
    is_null_type(schema)
        || ["anyOf", "oneOf"]
            .into_iter()
            .filter_map(|key| schema.get(key).and_then(serde_json::Value::as_array))
            .flatten()
            .any(is_null_type)
}

fn optional_property_objects(schema: &serde_json::Value, property: &str) -> (usize, bool) {
    fn visit(schema: &serde_json::Value, property: &str, count: &mut usize, optional: &mut bool) {
        match schema {
            serde_json::Value::Object(object) => {
                if object
                    .get("properties")
                    .and_then(serde_json::Value::as_object)
                    .is_some_and(|properties| properties.contains_key(property))
                {
                    *count += 1;
                    if object
                        .get("required")
                        .and_then(serde_json::Value::as_array)
                        .is_some_and(|required| required.iter().any(|value| value == property))
                    {
                        *optional = false;
                    }
                }
                for value in object.values() {
                    visit(value, property, count, optional);
                }
            }
            serde_json::Value::Array(values) => {
                for value in values {
                    visit(value, property, count, optional);
                }
            }
            _ => {}
        }
    }

    let mut count = 0;
    let mut optional = true;
    visit(schema, property, &mut count, &mut optional);
    (count, optional)
}

fn schema_contains(
    schema: &serde_json::Value,
    key: &str,
    expected: impl Into<serde_json::Value>,
) -> bool {
    let expected = expected.into();
    match schema {
        serde_json::Value::Object(object) => {
            object.get(key) == Some(&expected)
                || object
                    .values()
                    .any(|nested| schema_contains(nested, key, expected.clone()))
        }
        serde_json::Value::Array(values) => values
            .iter()
            .any(|nested| schema_contains(nested, key, expected.clone())),
        _ => false,
    }
}
