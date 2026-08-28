use std::{cmp::Ordering, fmt};

use serde::{Deserialize, Deserializer, Serialize, de};
use uuid::Uuid;

use super::{
    domain::{
        FindingId, FindingSeverity, LifecycleStage, ModelError, PlanningSnapshotId, SectionId,
    },
    path::{PathError, RevisionPath},
    role::{
        FindingSeverityInput, PlanningReviewDispositionInput, PlanningReviewFindingInput,
        PlanningReviewReceiptView, PlanningReviewReportInput, SubmissionOutcome,
    },
};

pub(super) const MAX_CANONICAL_REPORT_BYTES: usize = 1024 * 1024;
const MAX_FINDINGS: usize = 64;
const MAX_SUMMARY_BYTES: usize = 512;
const MAX_DETAIL_BYTES: usize = 16_384;

#[derive(Debug)]
pub(super) enum PlanningReviewModelError {
    MissingReport,
    ReportForbidden,
    SummaryForbidden,
    DispositionMismatch {
        outcome: SubmissionOutcome,
        disposition: PlanningReviewDisposition,
    },
    FindingCount {
        disposition: PlanningReviewDisposition,
        count: usize,
    },
    InvalidRevisionPath(PathError),
    InvalidSectionId(ModelError),
    InvalidSummary(TextViolation),
    InvalidDetail(TextViolation),
    DuplicateTarget {
        revision_path: RevisionPath,
        section_id: SectionId,
    },
    ReportTooLarge {
        bytes: usize,
    },
    InvalidEvidenceId,
    InvalidSnapshotId(ModelError),
    InvalidFindingId(ModelError),
    ReceiptFindingCount {
        disposition: PlanningReviewDisposition,
        count: usize,
    },
}

impl fmt::Display for PlanningReviewModelError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingReport => {
                formatter.write_str("planning-review decisions require a review report")
            }
            Self::ReportForbidden => {
                formatter.write_str("a review report is forbidden for this submission")
            }
            Self::SummaryForbidden => formatter.write_str(
                "planning-review accepted and returned decisions require an absent summary",
            ),
            Self::DispositionMismatch {
                outcome,
                disposition,
            } => write!(
                formatter,
                "submission outcome {outcome:?} is incompatible with {disposition} review report"
            ),
            Self::FindingCount { disposition, count } => write!(
                formatter,
                "{disposition} review report has invalid finding count {count}"
            ),
            Self::InvalidRevisionPath(error) => write!(formatter, "invalid revision path: {error}"),
            Self::InvalidSectionId(error) => write!(formatter, "invalid section identity: {error}"),
            Self::InvalidSummary(violation) => {
                write!(
                    formatter,
                    "invalid planning-review finding summary: {violation}"
                )
            }
            Self::InvalidDetail(violation) => {
                write!(
                    formatter,
                    "invalid planning-review finding detail: {violation}"
                )
            }
            Self::DuplicateTarget {
                revision_path,
                section_id,
            } => write!(
                formatter,
                "planning-review report repeats target ({revision_path}, {section_id})"
            ),
            Self::ReportTooLarge { bytes } => write!(
                formatter,
                "canonical planning-review report is {bytes} bytes; maximum is {MAX_CANONICAL_REPORT_BYTES}"
            ),
            Self::InvalidEvidenceId => {
                formatter.write_str("planning-review evidence identity must be a canonical UUIDv7")
            }
            Self::InvalidSnapshotId(error) => {
                write!(formatter, "invalid planning snapshot identity: {error}")
            }
            Self::InvalidFindingId(error) => {
                write!(formatter, "invalid finding identity: {error}")
            }
            Self::ReceiptFindingCount { disposition, count } => write!(
                formatter,
                "{disposition} planning-review receipt has invalid finding count {count}"
            ),
        }
    }
}

impl std::error::Error for PlanningReviewModelError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidRevisionPath(error) => Some(error),
            Self::InvalidSectionId(error) => Some(error),
            Self::InvalidSnapshotId(error) | Self::InvalidFindingId(error) => Some(error),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TextViolation {
    Empty,
    TooLong { bytes: usize, maximum: usize },
    ControlCharacter,
}

impl fmt::Display for TextViolation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => formatter.write_str("text is empty after normalization"),
            Self::TooLong { bytes, maximum } => {
                write!(
                    formatter,
                    "text is {bytes} UTF-8 bytes; maximum is {maximum}"
                )
            }
            Self::ControlCharacter => formatter.write_str("text contains a forbidden control"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(transparent)]
pub(super) struct PlanningReviewEvidenceId(String);

impl PlanningReviewEvidenceId {
    #[must_use]
    pub(super) fn generate() -> Self {
        Self(Uuid::now_v7().to_string())
    }

    pub(super) fn parse(authored: impl Into<String>) -> Result<Self, PlanningReviewModelError> {
        let authored = authored.into();
        let parsed =
            Uuid::parse_str(&authored).map_err(|_| PlanningReviewModelError::InvalidEvidenceId)?;
        if parsed.get_version_num() != 7 || parsed.to_string() != authored {
            return Err(PlanningReviewModelError::InvalidEvidenceId);
        }
        Ok(Self(authored))
    }

    #[must_use]
    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for PlanningReviewEvidenceId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for PlanningReviewEvidenceId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let authored = String::deserialize(deserializer)?;
        Self::parse(authored).map_err(de::Error::custom)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum PlanningReviewDisposition {
    Clean,
    ChangesRequested,
}

impl PlanningReviewDisposition {
    const fn from_input(input: PlanningReviewDispositionInput) -> Self {
        match input {
            PlanningReviewDispositionInput::Clean => Self::Clean,
            PlanningReviewDispositionInput::ChangesRequested => Self::ChangesRequested,
        }
    }

    #[must_use]
    pub(super) const fn as_input(self) -> PlanningReviewDispositionInput {
        match self {
            Self::Clean => PlanningReviewDispositionInput::Clean,
            Self::ChangesRequested => PlanningReviewDispositionInput::ChangesRequested,
        }
    }
}

impl fmt::Display for PlanningReviewDisposition {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Clean => "clean",
            Self::ChangesRequested => "changes_requested",
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub(super) struct FindingSummary(String);

impl FindingSummary {
    fn normalize(authored: String) -> Result<Self, PlanningReviewModelError> {
        let normalized = authored.trim();
        if normalized.is_empty() {
            return Err(PlanningReviewModelError::InvalidSummary(
                TextViolation::Empty,
            ));
        }
        let bytes = normalized.len();
        if bytes > MAX_SUMMARY_BYTES {
            return Err(PlanningReviewModelError::InvalidSummary(
                TextViolation::TooLong {
                    bytes,
                    maximum: MAX_SUMMARY_BYTES,
                },
            ));
        }
        if normalized.chars().any(char::is_control) {
            return Err(PlanningReviewModelError::InvalidSummary(
                TextViolation::ControlCharacter,
            ));
        }
        Ok(Self(normalized.to_owned()))
    }

    #[must_use]
    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub(super) struct FindingDetail(String);

impl FindingDetail {
    fn normalize(authored: String) -> Result<Self, PlanningReviewModelError> {
        let normalized = authored.replace("\r\n", "\n").replace('\r', "\n");
        if normalized.trim().is_empty() {
            return Err(PlanningReviewModelError::InvalidDetail(
                TextViolation::Empty,
            ));
        }
        let bytes = normalized.len();
        if bytes > MAX_DETAIL_BYTES {
            return Err(PlanningReviewModelError::InvalidDetail(
                TextViolation::TooLong {
                    bytes,
                    maximum: MAX_DETAIL_BYTES,
                },
            ));
        }
        if normalized
            .chars()
            .any(|character| character != '\n' && character.is_control())
        {
            return Err(PlanningReviewModelError::InvalidDetail(
                TextViolation::ControlCharacter,
            ));
        }
        Ok(Self(normalized))
    }

    #[must_use]
    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct NormalizedPlanningReviewFinding {
    revision_path: RevisionPath,
    section_id: SectionId,
    severity: FindingSeverity,
    summary: FindingSummary,
    detail: FindingDetail,
}

impl NormalizedPlanningReviewFinding {
    #[must_use]
    pub(super) const fn revision_path(&self) -> &RevisionPath {
        &self.revision_path
    }

    #[must_use]
    pub(super) const fn section_id(&self) -> &SectionId {
        &self.section_id
    }

    #[must_use]
    pub(super) const fn severity(&self) -> FindingSeverity {
        self.severity
    }

    #[must_use]
    pub(super) const fn summary(&self) -> &FindingSummary {
        &self.summary
    }

    #[must_use]
    pub(super) const fn detail(&self) -> &FindingDetail {
        &self.detail
    }

    #[must_use]
    pub(super) fn to_input(&self) -> PlanningReviewFindingInput {
        PlanningReviewFindingInput {
            revision_path: self.revision_path.to_string(),
            section_id: self.section_id.to_string(),
            severity: match self.severity {
                FindingSeverity::Low => FindingSeverityInput::Low,
                FindingSeverity::Medium => FindingSeverityInput::Medium,
                FindingSeverity::High => FindingSeverityInput::High,
                FindingSeverity::Critical => FindingSeverityInput::Critical,
            },
            summary: self.summary.as_str().to_owned(),
            detail: self.detail.as_str().to_owned(),
        }
    }

    const fn severity_rank(&self) -> u8 {
        match self.severity {
            FindingSeverity::Low => 0,
            FindingSeverity::Medium => 1,
            FindingSeverity::High => 2,
            FindingSeverity::Critical => 3,
        }
    }
}

impl TryFrom<PlanningReviewFindingInput> for NormalizedPlanningReviewFinding {
    type Error = PlanningReviewModelError;

    fn try_from(input: PlanningReviewFindingInput) -> Result<Self, Self::Error> {
        Ok(Self {
            revision_path: RevisionPath::parse(&input.revision_path)
                .map_err(PlanningReviewModelError::InvalidRevisionPath)?,
            section_id: SectionId::parse(input.section_id)
                .map_err(PlanningReviewModelError::InvalidSectionId)?,
            severity: match input.severity {
                FindingSeverityInput::Low => FindingSeverity::Low,
                FindingSeverityInput::Medium => FindingSeverity::Medium,
                FindingSeverityInput::High => FindingSeverity::High,
                FindingSeverityInput::Critical => FindingSeverity::Critical,
            },
            summary: FindingSummary::normalize(input.summary)?,
            detail: FindingDetail::normalize(input.detail)?,
        })
    }
}

impl Ord for NormalizedPlanningReviewFinding {
    fn cmp(&self, other: &Self) -> Ordering {
        self.revision_path
            .cmp(&other.revision_path)
            .then_with(|| self.section_id.cmp(&other.section_id))
            .then_with(|| self.severity_rank().cmp(&other.severity_rank()))
            .then_with(|| {
                self.summary
                    .as_str()
                    .as_bytes()
                    .cmp(other.summary.as_str().as_bytes())
            })
            .then_with(|| {
                self.detail
                    .as_str()
                    .as_bytes()
                    .cmp(other.detail.as_str().as_bytes())
            })
    }
}

impl PartialOrd for NormalizedPlanningReviewFinding {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct NormalizedPlanningReviewReport {
    disposition: PlanningReviewDisposition,
    findings: Vec<NormalizedPlanningReviewFinding>,
}

impl NormalizedPlanningReviewReport {
    pub(super) fn for_submission(
        stage: LifecycleStage,
        outcome: SubmissionOutcome,
        summary: Option<&str>,
        report: Option<PlanningReviewReportInput>,
    ) -> Result<Option<Self>, PlanningReviewModelError> {
        let Some(report) = report else {
            return if stage == LifecycleStage::PlanningReview
                && matches!(
                    outcome,
                    SubmissionOutcome::Accepted | SubmissionOutcome::Returned
                ) {
                Err(PlanningReviewModelError::MissingReport)
            } else {
                Ok(None)
            };
        };
        let normalized = Self::try_from(report)?;
        if stage != LifecycleStage::PlanningReview
            || matches!(
                outcome,
                SubmissionOutcome::Completed | SubmissionOutcome::Blocked
            )
        {
            return Err(PlanningReviewModelError::ReportForbidden);
        }
        if summary.is_some() {
            return Err(PlanningReviewModelError::SummaryForbidden);
        }
        let compatible = matches!(
            (outcome, normalized.disposition),
            (
                SubmissionOutcome::Accepted,
                PlanningReviewDisposition::Clean
            ) | (
                SubmissionOutcome::Returned,
                PlanningReviewDisposition::ChangesRequested
            )
        );
        if !compatible {
            return Err(PlanningReviewModelError::DispositionMismatch {
                outcome,
                disposition: normalized.disposition,
            });
        }
        Ok(Some(normalized))
    }

    #[must_use]
    pub(super) const fn disposition(&self) -> PlanningReviewDisposition {
        self.disposition
    }

    #[must_use]
    pub(super) fn findings(&self) -> &[NormalizedPlanningReviewFinding] {
        &self.findings
    }

    #[must_use]
    pub(super) fn canonical_report_bytes(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect(
            "normalized planning-review report contains only infallibly serializable values",
        )
    }

    pub(super) fn canonical_request_bytes(
        &self,
        outcome: SubmissionOutcome,
    ) -> Result<Vec<u8>, serde_json::Error> {
        #[derive(Serialize)]
        struct CanonicalRequest<'a> {
            outcome: SubmissionOutcome,
            summary: Option<&'a str>,
            review_report: &'a NormalizedPlanningReviewReport,
        }

        serde_json::to_vec(&CanonicalRequest {
            outcome,
            summary: None,
            review_report: self,
        })
    }

    #[must_use]
    pub(super) fn to_input(&self) -> PlanningReviewReportInput {
        PlanningReviewReportInput {
            disposition: self.disposition.as_input(),
            findings: self
                .findings
                .iter()
                .map(NormalizedPlanningReviewFinding::to_input)
                .collect(),
        }
    }
}

impl TryFrom<PlanningReviewReportInput> for NormalizedPlanningReviewReport {
    type Error = PlanningReviewModelError;

    fn try_from(input: PlanningReviewReportInput) -> Result<Self, Self::Error> {
        let disposition = PlanningReviewDisposition::from_input(input.disposition);
        let count = input.findings.len();
        let valid_count = match disposition {
            PlanningReviewDisposition::Clean => count == 0,
            PlanningReviewDisposition::ChangesRequested => (1..=MAX_FINDINGS).contains(&count),
        };
        if !valid_count {
            return Err(PlanningReviewModelError::FindingCount { disposition, count });
        }
        let mut findings = input
            .findings
            .into_iter()
            .map(NormalizedPlanningReviewFinding::try_from)
            .collect::<Result<Vec<_>, _>>()?;
        findings.sort();
        for duplicate in findings.windows(2) {
            let first = &duplicate[0];
            let second = &duplicate[1];
            if first.revision_path == second.revision_path && first.section_id == second.section_id
            {
                return Err(PlanningReviewModelError::DuplicateTarget {
                    revision_path: second.revision_path.clone(),
                    section_id: second.section_id.clone(),
                });
            }
        }
        let normalized = Self {
            disposition,
            findings,
        };
        let bytes = normalized.canonical_report_bytes().len();
        if bytes > MAX_CANONICAL_REPORT_BYTES {
            return Err(PlanningReviewModelError::ReportTooLarge { bytes });
        }
        Ok(normalized)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct NormalizedPlanningReviewReceipt {
    evidence_id: PlanningReviewEvidenceId,
    snapshot_id: PlanningSnapshotId,
    disposition: PlanningReviewDisposition,
    finding_ids: Vec<FindingId>,
}

impl NormalizedPlanningReviewReceipt {
    pub(super) fn new(
        evidence_id: PlanningReviewEvidenceId,
        snapshot_id: PlanningSnapshotId,
        disposition: PlanningReviewDisposition,
        finding_ids: Vec<FindingId>,
    ) -> Result<Self, PlanningReviewModelError> {
        let count = finding_ids.len();
        let valid_count = match disposition {
            PlanningReviewDisposition::Clean => count == 0,
            PlanningReviewDisposition::ChangesRequested => (1..=MAX_FINDINGS).contains(&count),
        };
        if !valid_count {
            return Err(PlanningReviewModelError::ReceiptFindingCount { disposition, count });
        }
        Ok(Self {
            evidence_id,
            snapshot_id,
            disposition,
            finding_ids,
        })
    }

    #[must_use]
    pub(super) const fn evidence_id(&self) -> &PlanningReviewEvidenceId {
        &self.evidence_id
    }

    #[must_use]
    pub(super) const fn snapshot_id(&self) -> &PlanningSnapshotId {
        &self.snapshot_id
    }

    #[must_use]
    pub(super) const fn disposition(&self) -> PlanningReviewDisposition {
        self.disposition
    }

    #[must_use]
    pub(super) fn finding_ids(&self) -> &[FindingId] {
        &self.finding_ids
    }

    #[must_use]
    pub(super) fn to_view(&self) -> PlanningReviewReceiptView {
        PlanningReviewReceiptView {
            evidence_id: self.evidence_id.to_string(),
            snapshot_id: self.snapshot_id.to_string(),
            disposition: self.disposition.as_input(),
            finding_ids: self.finding_ids.iter().map(ToString::to_string).collect(),
        }
    }
}

impl TryFrom<PlanningReviewReceiptView> for NormalizedPlanningReviewReceipt {
    type Error = PlanningReviewModelError;

    fn try_from(view: PlanningReviewReceiptView) -> Result<Self, Self::Error> {
        let disposition = PlanningReviewDisposition::from_input(view.disposition);
        Self::new(
            PlanningReviewEvidenceId::parse(view.evidence_id)?,
            PlanningSnapshotId::parse(view.snapshot_id)
                .map_err(PlanningReviewModelError::InvalidSnapshotId)?,
            disposition,
            view.finding_ids
                .into_iter()
                .map(|finding_id| {
                    FindingId::parse(finding_id).map_err(PlanningReviewModelError::InvalidFindingId)
                })
                .collect::<Result<Vec<_>, _>>()?,
        )
    }
}

#[cfg(test)]
mod tests {
    use std::cmp::Ordering;

    use super::*;
    use crate::coordination::{
        domain::{LifecycleStage, SectionId},
        role::{
            CoordinatorSubmitRequest, FindingSeverityInput, FrozenSpecificationSectionTarget,
            PlanningReviewDispositionInput, PlanningReviewFindingInput, PlanningReviewReceiptView,
            PlanningReviewReportInput, SubmissionOutcome,
        },
    };

    const SECTION_1: &str = "018f0000-0000-7000-8000-000000000001";
    const SECTION_2: &str = "018f0000-0000-7000-8000-000000000002";

    fn bound_specification_target_fixture() -> FrozenSpecificationSectionTarget {
        FrozenSpecificationSectionTarget {
            revision_path: "P09/V01".to_owned(),
            section_id: SECTION_1.to_owned(),
            path: Some("P09".to_owned()),
            document_id: Some("01991f29-7c00-7000-8000-000000000002".to_owned()),
            generation: Some(1),
            basis_digest: Some(crate::coordination::sha256::digest_hex(
                b"typed specification document fixture",
            )),
            section_digest: Some(crate::coordination::sha256::digest_hex(
                b"typed specification section fixture",
            )),
        }
    }

    fn finding(
        revision_path: impl Into<String>,
        section_id: impl Into<String>,
        severity: FindingSeverityInput,
        summary: impl Into<String>,
        detail: impl Into<String>,
    ) -> PlanningReviewFindingInput {
        PlanningReviewFindingInput {
            revision_path: revision_path.into(),
            section_id: section_id.into(),
            severity,
            summary: summary.into(),
            detail: detail.into(),
        }
    }

    fn report(
        disposition: PlanningReviewDispositionInput,
        findings: Vec<PlanningReviewFindingInput>,
    ) -> PlanningReviewReportInput {
        PlanningReviewReportInput {
            disposition,
            findings,
        }
    }

    fn normalize(
        stage: LifecycleStage,
        outcome: SubmissionOutcome,
        summary: Option<&str>,
        report: Option<PlanningReviewReportInput>,
    ) -> Result<Option<NormalizedPlanningReviewReport>, PlanningReviewModelError> {
        NormalizedPlanningReviewReport::for_submission(stage, outcome, summary, report)
    }

    #[test]
    fn planning_review_report_enforces_outcome_and_closed_shape() {
        let clean = report(PlanningReviewDispositionInput::Clean, Vec::new());
        let changes = report(
            PlanningReviewDispositionInput::ChangesRequested,
            vec![finding(
                "P01/I01/V01",
                SECTION_1,
                FindingSeverityInput::High,
                "Finding",
                "Detail",
            )],
        );

        let accepted = normalize(
            LifecycleStage::PlanningReview,
            SubmissionOutcome::Accepted,
            None,
            Some(clean.clone()),
        )
        .expect("accepted clean report")
        .expect("normalized clean report");
        assert_eq!(accepted.disposition(), PlanningReviewDisposition::Clean);
        assert!(accepted.findings().is_empty());
        assert_eq!(
            accepted
                .canonical_request_bytes(SubmissionOutcome::Accepted)
                .expect("canonical request"),
            br#"{"outcome":"accepted","summary":null,"review_report":{"disposition":"clean","findings":[]}}"#
        );

        let returned = normalize(
            LifecycleStage::PlanningReview,
            SubmissionOutcome::Returned,
            None,
            Some(changes.clone()),
        )
        .expect("returned changes-requested report")
        .expect("normalized changes-requested report");
        assert_eq!(
            returned.disposition(),
            PlanningReviewDisposition::ChangesRequested
        );
        assert_eq!(returned.findings().len(), 1);

        for (outcome, authored_report) in [
            (SubmissionOutcome::Accepted, None),
            (SubmissionOutcome::Returned, None),
            (SubmissionOutcome::Accepted, Some(changes.clone())),
            (SubmissionOutcome::Returned, Some(clean.clone())),
            (SubmissionOutcome::Completed, Some(clean.clone())),
            (SubmissionOutcome::Blocked, Some(changes.clone())),
        ] {
            assert!(
                normalize(
                    LifecycleStage::PlanningReview,
                    outcome,
                    None,
                    authored_report
                )
                .is_err(),
                "forbidden planning-review combination for {outcome:?}"
            );
        }
        for outcome in [SubmissionOutcome::Completed, SubmissionOutcome::Blocked] {
            assert_eq!(
                normalize(LifecycleStage::PlanningReview, outcome, None, None)
                    .expect("report-free nondecision"),
                None
            );
        }
        for stage in [
            LifecycleStage::Directive,
            LifecycleStage::AuthoredPlanning,
            LifecycleStage::Implementation,
            LifecycleStage::TaskReview,
            LifecycleStage::HolisticCycleReview,
            LifecycleStage::InitiativeReview,
            LifecycleStage::ProjectReview,
            LifecycleStage::GeneratedPlanningSnapshot,
            LifecycleStage::AuthorizedPublication,
            LifecycleStage::Complete,
        ] {
            for outcome in [
                SubmissionOutcome::Blocked,
                SubmissionOutcome::Returned,
                SubmissionOutcome::Completed,
                SubmissionOutcome::Accepted,
            ] {
                assert_eq!(
                    normalize(stage, outcome, Some("legacy"), None)
                        .expect("report-free non-planning submission"),
                    None
                );
                assert!(
                    normalize(stage, outcome, None, Some(clean.clone())).is_err(),
                    "report must be forbidden for {stage:?} {outcome:?}"
                );
            }
        }
        assert!(
            normalize(
                LifecycleStage::PlanningReview,
                SubmissionOutcome::Accepted,
                Some(""),
                Some(clean.clone())
            )
            .is_err()
        );
        assert!(
            normalize(
                LifecycleStage::PlanningReview,
                SubmissionOutcome::Returned,
                Some("caller-authored"),
                Some(changes)
            )
            .is_err()
        );

        for value in [
            serde_json::json!({
                "path": "P01/I01",
                "generation": 1,
                "context_digest": "sha256:00",
                "outcome": "completed",
                "unexpected": true
            }),
            serde_json::json!({
                "path": "P01/I01",
                "generation": 1,
                "context_digest": "sha256:00",
                "outcome": "accepted",
                "review_report": {
                    "disposition": "clean",
                    "findings": [],
                    "unexpected": true
                }
            }),
            serde_json::json!({
                "path": "P01/I01",
                "generation": 1,
                "context_digest": "sha256:00",
                "outcome": "returned",
                "review_report": {
                    "disposition": "changes_requested",
                    "findings": [{
                        "revision_path": "P01/I01/V01",
                        "section_id": SECTION_1,
                        "severity": "low",
                        "summary": "summary",
                        "detail": "detail",
                        "unexpected": true
                    }]
                }
            }),
            serde_json::json!({
                "path": "P01/I01",
                "generation": 1,
                "context_digest": "sha256:00",
                "outcome": "accepted",
                "review_report": {
                    "disposition": "approved",
                    "findings": []
                }
            }),
            serde_json::json!({
                "path": "P01/I01",
                "generation": 1,
                "context_digest": "sha256:00",
                "outcome": "returned",
                "review_report": {
                    "disposition": "changes_requested",
                    "findings": [{
                        "revision_path": "P01/I01/V01",
                        "section_id": SECTION_1,
                        "severity": "urgent",
                        "summary": "summary",
                        "detail": "detail"
                    }]
                }
            }),
        ] {
            assert!(serde_json::from_value::<CoordinatorSubmitRequest>(value).is_err());
        }
        for value in [
            serde_json::json!({
                "path": "P01/I01",
                "generation": 1,
                "context_digest": "sha256:00",
                "outcome": "completed"
            }),
            serde_json::json!({
                "path": "P01/I01",
                "generation": 1,
                "context_digest": "sha256:00",
                "outcome": "completed",
                "review_report": null
            }),
        ] {
            assert!(
                serde_json::from_value::<CoordinatorSubmitRequest>(value)
                    .expect("omitted and null report")
                    .review_report
                    .is_none()
            );
        }

        let receipt = serde_json::json!({
            "evidence_id": SECTION_1,
            "snapshot_id": SECTION_2,
            "disposition": "clean",
            "finding_ids": []
        });
        let normalized_receipt = NormalizedPlanningReviewReceipt::try_from(
            serde_json::from_value::<PlanningReviewReceiptView>(receipt.clone())
                .expect("closed receipt shape"),
        )
        .expect("semantic clean receipt");
        assert_eq!(
            normalized_receipt.disposition(),
            PlanningReviewDisposition::Clean
        );
        assert!(normalized_receipt.finding_ids().is_empty());
        assert_eq!(
            serde_json::to_value(normalized_receipt.to_view()).expect("receipt view"),
            receipt
        );
        let mut receipt_with_unknown = receipt.clone();
        receipt_with_unknown["unexpected"] = serde_json::json!(true);
        assert!(serde_json::from_value::<PlanningReviewReceiptView>(receipt_with_unknown).is_err());
        for invalid in [
            serde_json::json!({
                "evidence_id": SECTION_1,
                "snapshot_id": SECTION_2,
                "disposition": "clean",
                "finding_ids": [SECTION_1]
            }),
            serde_json::json!({
                "evidence_id": SECTION_1,
                "snapshot_id": SECTION_2,
                "disposition": "changes_requested",
                "finding_ids": []
            }),
            serde_json::json!({
                "evidence_id": "018f0000-0000-4000-8000-000000000001",
                "snapshot_id": SECTION_2,
                "disposition": "changes_requested",
                "finding_ids": [SECTION_1]
            }),
        ] {
            let wire = serde_json::from_value::<PlanningReviewReceiptView>(invalid)
                .expect("closed receipt wire shape");
            assert!(NormalizedPlanningReviewReceipt::try_from(wire).is_err());
        }
        let changes_receipt = NormalizedPlanningReviewReceipt::try_from(
            serde_json::from_value::<PlanningReviewReceiptView>(serde_json::json!({
                "evidence_id": SECTION_1,
                "snapshot_id": SECTION_2,
                "disposition": "changes_requested",
                "finding_ids": [SECTION_1]
            }))
            .expect("changes-requested receipt wire"),
        )
        .expect("semantic changes-requested receipt");
        assert_eq!(changes_receipt.evidence_id().as_str(), SECTION_1);
        assert_eq!(changes_receipt.snapshot_id().as_str(), SECTION_2);
    }

    #[test]
    fn planning_review_report_normalizes_text_and_exact_byte_bounds() {
        for summary in ["a".to_owned(), format!("  {}  ", "é".repeat(256))] {
            let normalized = NormalizedPlanningReviewFinding::try_from(finding(
                "P01/I01/V01",
                SECTION_1,
                FindingSeverityInput::Low,
                summary,
                "detail",
            ))
            .expect("valid summary boundary");
            assert!((1..=512).contains(&normalized.summary().as_str().len()));
        }
        for summary in [
            String::new(),
            " ".into(),
            format!("{}a", "é".repeat(256)),
            "a\nb".into(),
        ] {
            assert!(
                NormalizedPlanningReviewFinding::try_from(finding(
                    "P01/I01/V01",
                    SECTION_1,
                    FindingSeverityInput::Low,
                    summary,
                    "detail",
                ))
                .is_err()
            );
        }

        let normalized = NormalizedPlanningReviewFinding::try_from(finding(
            "P01/I01/V01",
            SECTION_1,
            FindingSeverityInput::Low,
            " summary ",
            " \r\nbody\r ",
        ))
        .expect("normalized detail layout");
        assert_eq!(normalized.summary().as_str(), "summary");
        assert_eq!(normalized.detail().as_str(), " \nbody\n ");

        for detail in ["a\nbody".to_owned(), "é".repeat(8_192)] {
            let normalized = NormalizedPlanningReviewFinding::try_from(finding(
                "P01/I01/V01",
                SECTION_1,
                FindingSeverityInput::Low,
                "summary",
                detail,
            ))
            .expect("valid detail boundary");
            assert!(normalized.detail().as_str().len() <= 16_384);
        }
        for detail in [
            " \r\n ".to_owned(),
            format!("{}a", "é".repeat(8_192)),
            "a\tbody".into(),
            "a\0body".into(),
        ] {
            assert!(
                NormalizedPlanningReviewFinding::try_from(finding(
                    "P01/I01/V01",
                    SECTION_1,
                    FindingSeverityInput::Low,
                    "summary",
                    detail,
                ))
                .is_err()
            );
        }
    }

    #[test]
    fn planning_review_report_orders_typed_targets_and_rejects_duplicates() {
        let normalized = normalize(
            LifecycleStage::PlanningReview,
            SubmissionOutcome::Returned,
            None,
            Some(report(
                PlanningReviewDispositionInput::ChangesRequested,
                vec![
                    finding(
                        "P01/I100/V01",
                        SECTION_1,
                        FindingSeverityInput::Critical,
                        "later",
                        "later",
                    ),
                    finding(
                        "P01/I99/V01",
                        SECTION_2,
                        FindingSeverityInput::Low,
                        "earlier",
                        "earlier",
                    ),
                    finding(
                        "P01/I99/V01",
                        SECTION_1,
                        FindingSeverityInput::Medium,
                        "first section",
                        "first section",
                    ),
                ],
            )),
        )
        .expect("typed ordering")
        .expect("normalized report");
        assert_eq!(
            normalized.findings()[0].revision_path().to_string(),
            "P01/I99/V01"
        );
        assert_eq!(normalized.findings()[0].section_id().as_str(), SECTION_1);
        assert_eq!(normalized.findings()[1].section_id().as_str(), SECTION_2);

        let low = NormalizedPlanningReviewFinding::try_from(finding(
            "P01/I01/V01",
            SECTION_1,
            FindingSeverityInput::Low,
            "z",
            "z",
        ))
        .expect("low finding");
        let high = NormalizedPlanningReviewFinding::try_from(finding(
            "P01/I01/V01",
            SECTION_1,
            FindingSeverityInput::High,
            "a",
            "a",
        ))
        .expect("high finding");
        assert_eq!(low.cmp(&high), Ordering::Less, "severity rank owns the tie");
        let summary_a = NormalizedPlanningReviewFinding::try_from(finding(
            "P01/I01/V01",
            SECTION_1,
            FindingSeverityInput::High,
            "a",
            "z",
        ))
        .expect("summary a");
        let summary_b = NormalizedPlanningReviewFinding::try_from(finding(
            "P01/I01/V01",
            SECTION_1,
            FindingSeverityInput::High,
            "b",
            "a",
        ))
        .expect("summary b");
        assert_eq!(summary_a.cmp(&summary_b), Ordering::Less);
        let detail_a = NormalizedPlanningReviewFinding::try_from(finding(
            "P01/I01/V01",
            SECTION_1,
            FindingSeverityInput::High,
            "same",
            "a",
        ))
        .expect("detail a");
        let detail_b = NormalizedPlanningReviewFinding::try_from(finding(
            "P01/I01/V01",
            SECTION_1,
            FindingSeverityInput::High,
            "same",
            "b",
        ))
        .expect("detail b");
        assert_eq!(detail_a.cmp(&detail_b), Ordering::Less);

        let duplicate = report(
            PlanningReviewDispositionInput::ChangesRequested,
            vec![
                finding(
                    "P01/I01/V01",
                    SECTION_1,
                    FindingSeverityInput::Low,
                    "first",
                    "first",
                ),
                finding(
                    "P01/I01/V01",
                    SECTION_1,
                    FindingSeverityInput::Critical,
                    "different",
                    "different",
                ),
            ],
        );
        assert!(matches!(
            normalize(
                LifecycleStage::PlanningReview,
                SubmissionOutcome::Returned,
                None,
                Some(duplicate)
            ),
            Err(PlanningReviewModelError::DuplicateTarget { .. })
        ));
        for invalid in [
            finding(
                "P01/I1/V01",
                SECTION_1,
                FindingSeverityInput::Low,
                "summary",
                "detail",
            ),
            finding(
                "P01/I01/V01",
                "not-a-section-id",
                FindingSeverityInput::Low,
                "summary",
                "detail",
            ),
        ] {
            assert!(NormalizedPlanningReviewFinding::try_from(invalid).is_err());
        }
    }

    fn changes_report_with_canonical_size(target: usize) -> PlanningReviewReportInput {
        let section_id = SectionId::parse(SECTION_1).expect("section identity");
        let mut authored = report(
            PlanningReviewDispositionInput::ChangesRequested,
            (1..=64)
                .map(|revision| {
                    finding(
                        format!("P01/I01/V{revision:02}"),
                        section_id.to_string(),
                        FindingSeverityInput::Low,
                        "s",
                        "d",
                    )
                })
                .collect(),
        );
        let base = serde_json::to_vec(&authored)
            .expect("wire report JSON")
            .len();
        let mut remaining = target.checked_sub(base).expect("target above base size");
        for finding in &mut authored.findings {
            let available = 16_384 - finding.detail.len();
            let added = remaining.min(available);
            finding.detail.push_str(&"x".repeat(added));
            remaining -= added;
        }
        assert_eq!(remaining, 0, "target fits within per-detail bounds");
        assert_eq!(
            serde_json::to_vec(&authored)
                .expect("sized wire report")
                .len(),
            target
        );
        authored
    }

    #[test]
    fn planning_review_report_enforces_count_and_aggregate_bounds() {
        for count in [1, 64] {
            let changes = report(
                PlanningReviewDispositionInput::ChangesRequested,
                (1..=count)
                    .map(|revision| {
                        finding(
                            format!("P01/I01/V{revision:02}"),
                            SECTION_1,
                            FindingSeverityInput::Medium,
                            "summary",
                            "detail",
                        )
                    })
                    .collect(),
            );
            assert!(
                normalize(
                    LifecycleStage::PlanningReview,
                    SubmissionOutcome::Returned,
                    None,
                    Some(changes)
                )
                .is_ok()
            );
        }
        for count in [0, 65] {
            let changes = report(
                PlanningReviewDispositionInput::ChangesRequested,
                (1..=count)
                    .map(|revision| {
                        finding(
                            format!("P01/I01/V{revision:02}"),
                            SECTION_1,
                            FindingSeverityInput::Medium,
                            "summary",
                            "detail",
                        )
                    })
                    .collect(),
            );
            assert!(
                normalize(
                    LifecycleStage::PlanningReview,
                    SubmissionOutcome::Returned,
                    None,
                    Some(changes)
                )
                .is_err()
            );
        }
        assert!(
            normalize(
                LifecycleStage::PlanningReview,
                SubmissionOutcome::Accepted,
                None,
                Some(report(PlanningReviewDispositionInput::Clean, Vec::new()))
            )
            .is_ok()
        );
        assert!(
            normalize(
                LifecycleStage::PlanningReview,
                SubmissionOutcome::Accepted,
                None,
                Some(report(
                    PlanningReviewDispositionInput::Clean,
                    vec![finding(
                        "P01/I01/V01",
                        SECTION_1,
                        FindingSeverityInput::Low,
                        "summary",
                        "detail",
                    )]
                ))
            )
            .is_err()
        );

        let exact = changes_report_with_canonical_size(MAX_CANONICAL_REPORT_BYTES);
        let normalized = normalize(
            LifecycleStage::PlanningReview,
            SubmissionOutcome::Returned,
            None,
            Some(exact),
        )
        .expect("exact aggregate boundary")
        .expect("normalized exact aggregate boundary");
        assert_eq!(
            normalized.canonical_report_bytes().len(),
            MAX_CANONICAL_REPORT_BYTES
        );
        let over = changes_report_with_canonical_size(MAX_CANONICAL_REPORT_BYTES + 1);
        assert!(matches!(
            normalize(
                LifecycleStage::PlanningReview,
                SubmissionOutcome::Returned,
                None,
                Some(over)
            ),
            Err(PlanningReviewModelError::ReportTooLarge { bytes })
                if bytes == MAX_CANONICAL_REPORT_BYTES + 1
        ));

        let evidence = PlanningReviewEvidenceId::generate();
        assert!(PlanningReviewEvidenceId::parse(evidence.to_string()).is_ok());
        assert!(PlanningReviewEvidenceId::parse(SECTION_1.to_uppercase()).is_err());
    }

    #[test]
    fn sequence_revision_freezes_graph_digest_and_rendering() {
        use crate::coordination::{
            path::{HierarchyPath, RevisionPath},
            renderer::render_sequence_candidate_markdown,
            sequence::{FrozenSequenceCandidate, StoredSequenceDeclaration, StoredSequenceEdge},
        };

        let sequence = HierarchyPath::parse("P09/I01/S01").unwrap();
        let revision = RevisionPath::parse("P09/I01/S01/V02").unwrap();
        let declarations = vec![
            StoredSequenceDeclaration {
                path: "P09/I01/S01/C02".into(),
                title: "Second".into(),
                outcome: "Second outcome".into(),
                repository: "pisct".into(),
                specification_sections: vec![bound_specification_target_fixture()],
                entry_conditions: vec!["First published".into()],
                exit_evidence: vec!["Second verified".into()],
                handoff: "Complete".into(),
            },
            StoredSequenceDeclaration {
                path: "P09/I01/S01/C01".into(),
                title: "First".into(),
                outcome: "First outcome".into(),
                repository: "pisct".into(),
                specification_sections: vec![bound_specification_target_fixture()],
                entry_conditions: vec!["Reviewed plan".into()],
                exit_evidence: vec!["First verified".into()],
                handoff: "Second".into(),
            },
        ];
        let edges = vec![StoredSequenceEdge {
            cycle_path: "P09/I01/S01/C02".into(),
            depends_on: "P09/I01/S01/C01".into(),
        }];
        let digest = crate::coordination::sequence::validate_stored_graph(
            &sequence,
            declarations.clone(),
            edges.clone(),
        )
        .unwrap();
        let markdown = render_sequence_candidate_markdown(
            &sequence,
            4,
            &revision,
            digest.as_str(),
            &declarations,
            &edges,
        );
        let frozen = FrozenSequenceCandidate::new(
            sequence,
            4,
            revision,
            declarations,
            edges,
            markdown.clone(),
        )
        .unwrap();

        assert_eq!(frozen.markdown, markdown);
        assert!(
            frozen.markdown.find("`P09/I01/S01/C01`").unwrap()
                < frozen.markdown.find("`P09/I01/S01/C02`").unwrap()
        );
        assert_eq!(frozen.markdown.matches("depends on").count(), 1);
        assert!(frozen.markdown.contains(&frozen.sequence_digest));
        assert!(frozen.validate(&frozen.markdown).is_ok());
    }
}
