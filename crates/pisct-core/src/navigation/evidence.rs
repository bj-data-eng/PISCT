//! Completion presentation and exact retained evidence, never persistence inputs.

use super::*;

/// Routine completion shape; authoritative submission encodings are unchanged.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
#[serde(bound(deserialize = "crate::received::Phase<RECEIVED>: crate::received::Receivable"))]
#[cfg_attr(feature = "json-schema", schemars(rename = "RoleSubmissionView"))]
pub enum RoleSubmissionView<const RECEIVED: bool = false> {
    Implementation(ImplementationCompletionView<RECEIVED>),
    Review(ReviewDecision),
    ArchitecturalReview(ArchitecturalReviewDecision),
    Adjudication(AdjudicationDecision),
    Returned(ReturnedRole),
}

impl From<&RoleSubmission> for RoleSubmissionView {
    fn from(value: &RoleSubmission) -> Self {
        match value {
            RoleSubmission::Implementation(value) => {
                Self::Implementation(ImplementationCompletionView {
                    attempt: value.attempt(),
                    status: value.status(),
                    verification: value.verification().cloned(),
                    span_count: value.repository_spans().len(),
                })
            }
            RoleSubmission::Review(value) => Self::Review(value.clone()),
            RoleSubmission::ArchitecturalReview(value) => Self::ArchitecturalReview(value.clone()),
            RoleSubmission::Adjudication(value) => Self::Adjudication(*value),
            RoleSubmission::Returned(value) => Self::Returned(value.clone()),
        }
    }
}

/// Implementation completion identity and verification without physical Git payloads.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[serde(bound(deserialize = "crate::received::Phase<RECEIVED>: crate::received::Receivable"))]
#[cfg_attr(
    feature = "json-schema",
    schemars(rename = "ImplementationCompletionView")
)]
pub struct ImplementationCompletionView<const RECEIVED: bool = false> {
    attempt: RoleAttemptPath,
    status: ImplementationStatus,
    verification: Option<VerificationEvidence>,
    span_count: usize,
}

impl<const RECEIVED: bool> ImplementationCompletionView<RECEIVED> {
    #[must_use]
    pub const fn attempt(&self) -> RoleAttemptPath {
        self.attempt
    }
    #[must_use]
    pub const fn status(&self) -> ImplementationStatus {
        self.status
    }
    #[must_use]
    pub const fn verification(&self) -> Option<&VerificationEvidence> {
        self.verification.as_ref()
    }
    #[must_use]
    pub const fn span_count(&self) -> usize {
        self.span_count
    }
}

/// The original readable assignment and complete submitted evidence at an exact role identity.
/// The epoch guards this read; no current repository observation replaces frozen evidence.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[serde(bound(deserialize = "crate::received::Phase<RECEIVED>: crate::received::Receivable"))]
#[cfg_attr(feature = "json-schema", schemars(rename = "RoleEvidenceView"))]
pub struct RoleEvidenceView<const RECEIVED: bool = false> {
    project: ProjectKey,
    epoch: ProjectEpoch,
    assignment: RoleAssignmentView<RECEIVED>,
    submission: Option<RoleSubmission>,
    basis_after: Option<BasisObservation>,
}

impl RoleEvidenceView {
    pub(crate) fn new(
        project: ProjectKey,
        epoch: ProjectEpoch,
        record: &RoleAttemptRecord,
    ) -> Self {
        Self {
            project,
            epoch,
            assignment: record.assignment().into(),
            submission: record.submission().cloned(),
            basis_after: record.basis_after().cloned(),
        }
    }
}

impl<const RECEIVED: bool> RoleEvidenceView<RECEIVED> {
    #[must_use]
    pub const fn project(&self) -> &ProjectKey {
        &self.project
    }
    #[must_use]
    pub const fn epoch(&self) -> ProjectEpoch {
        self.epoch
    }
    #[must_use]
    pub const fn assignment(&self) -> &RoleAssignmentView<RECEIVED> {
        &self.assignment
    }
    #[must_use]
    pub const fn submission(&self) -> Option<&RoleSubmission> {
        self.submission.as_ref()
    }
    #[must_use]
    pub const fn basis_after(&self) -> Option<&BasisObservation> {
        self.basis_after.as_ref()
    }
}
