//! Readable assignment evidence without changing authoritative Serde or spans.

use super::*;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
#[serde(bound(deserialize = "crate::received::Phase<RECEIVED>: crate::received::Receivable"))]
#[cfg_attr(feature = "json-schema", schemars(rename = "AssignmentEvidenceView"))]
#[serde(deny_unknown_fields)]
pub enum AssignmentEvidenceView<const RECEIVED: bool = false> {
    Candidate(Box<CandidateEvidenceView<RECEIVED>>),
    Lifecycle(Box<EvidencePackage>),
    SourceReview(Box<SourceReviewEvidenceView<RECEIVED>>),
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
#[serde(bound(deserialize = "crate::received::Phase<RECEIVED>: crate::received::Receivable"))]
#[cfg_attr(feature = "json-schema", schemars(rename = "CandidateEvidenceView"))]
#[serde(deny_unknown_fields)]
pub struct CandidateEvidenceView<const RECEIVED: bool = false> {
    package: crate::PlanningReviewPackageView<RECEIVED>,
    rework_findings: Box<[FindingReference]>,
}
impl<const RECEIVED: bool> CandidateEvidenceView<RECEIVED> {
    #[must_use]
    pub const fn package(&self) -> &crate::PlanningReviewPackageView<RECEIVED> {
        &self.package
    }
    #[must_use]
    pub fn rework_findings(&self) -> &[FindingReference] {
        &self.rework_findings
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
#[serde(bound(deserialize = "crate::received::Phase<RECEIVED>: crate::received::Receivable"))]
#[cfg_attr(feature = "json-schema", schemars(rename = "SourceReviewEvidenceView"))]
#[serde(deny_unknown_fields)]
pub struct SourceReviewEvidenceView<const RECEIVED: bool = false> {
    source: PrerequisiteEvidence,
    frozen: Box<AssignmentEvidenceView<RECEIVED>>,
    source_submission: Box<RoleSubmission>,
    source_outcome: SourceReviewOutcome,
    finding_reference: FindingReference,
    finding: Finding,
    architectural_change_kind: Option<ArchitecturalChangeKind>,
}
impl<const RECEIVED: bool> SourceReviewEvidenceView<RECEIVED> {
    /// Exact frozen prerequisite identifying the disputed source review.
    #[must_use]
    pub const fn source(&self) -> &PrerequisiteEvidence {
        &self.source
    }
    #[must_use]
    pub const fn frozen(&self) -> &AssignmentEvidenceView<RECEIVED> {
        &self.frozen
    }
    #[must_use]
    pub const fn source_submission(&self) -> &RoleSubmission {
        &self.source_submission
    }
    /// Original verdict, not the eventual adjudication disposition.
    #[must_use]
    pub const fn source_outcome(&self) -> SourceReviewOutcome {
        self.source_outcome
    }
    #[must_use]
    pub const fn finding_reference(&self) -> FindingReference {
        self.finding_reference
    }
    #[must_use]
    pub const fn finding(&self) -> &Finding {
        &self.finding
    }
    #[must_use]
    pub const fn architectural_change_kind(&self) -> Option<ArchitecturalChangeKind> {
        self.architectural_change_kind
    }
}

impl From<&AssignmentEvidence> for AssignmentEvidenceView {
    fn from(value: &AssignmentEvidence) -> Self {
        match value {
            AssignmentEvidence::Candidate(value) => {
                Self::Candidate(Box::new(CandidateEvidenceView {
                    package: value.package().into(),
                    rework_findings: value.rework_findings().into(),
                }))
            }
            AssignmentEvidence::Lifecycle(value) => Self::Lifecycle(Box::new(value.clone())),
            AssignmentEvidence::SourceReview(value) => {
                Self::SourceReview(Box::new(SourceReviewEvidenceView {
                    source: value.source(),
                    frozen: Box::new(value.frozen().into()),
                    source_submission: Box::new(value.source_submission().clone()),
                    source_outcome: value.source_outcome(),
                    finding_reference: value.finding_reference(),
                    finding: value.finding().clone(),
                    architectural_change_kind: value.architectural_change_kind(),
                }))
            }
        }
    }
}

/// Frozen role contract and readable evidence, excluding private repository handles.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
#[serde(bound(deserialize = "crate::received::Phase<RECEIVED>: crate::received::Receivable"))]
#[cfg_attr(feature = "json-schema", schemars(rename = "RoleAssignmentView"))]
#[serde(deny_unknown_fields)]
pub struct RoleAssignmentView<const RECEIVED: bool = false> {
    attempt: RoleAttemptPath,
    action: ActionKind,
    target: ActionTarget,
    profile: RoleProfile,
    evidence: AssignmentEvidenceView<RECEIVED>,
    return_contract: ReturnContract,
    completion_contract: CompletionContractReference,
    target_kind: TargetKind,
}
impl From<&RoleAssignment> for RoleAssignmentView {
    fn from(value: &RoleAssignment) -> Self {
        Self {
            attempt: value.attempt(),
            action: value.action(),
            target: value.target(),
            profile: value.profile().clone(),
            evidence: value.evidence().into(),
            return_contract: value.return_contract(),
            completion_contract: value.completion_contract(),
            target_kind: value.target_kind(),
        }
    }
}
impl<const RECEIVED: bool> RoleAssignmentView<RECEIVED> {
    #[must_use]
    pub const fn attempt(&self) -> RoleAttemptPath {
        self.attempt
    }
    #[must_use]
    pub const fn action(&self) -> ActionKind {
        self.action
    }
    #[must_use]
    pub const fn target(&self) -> ActionTarget {
        self.target
    }
    #[must_use]
    pub const fn profile(&self) -> &RoleProfile {
        &self.profile
    }
    #[must_use]
    pub const fn evidence(&self) -> &AssignmentEvidenceView<RECEIVED> {
        &self.evidence
    }
    #[must_use]
    pub const fn return_contract(&self) -> ReturnContract {
        self.return_contract
    }
    #[must_use]
    pub const fn contract_revision(&self) -> crate::CompletionContractRevision {
        self.completion_contract.revision()
    }
}

/// Terminal state wins over current declaration changes; late submissions remain forbidden.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum RoleDisposition {
    SubmitOrReturn,
    ReturnOnly,
    Terminal,
}

impl LifecycleState {
    pub(crate) fn readable_role_disposition(
        &self,
        project: &ProjectKey,
        context: &LifecycleContext,
        record: &RoleAttemptRecord,
    ) -> Result<RoleDisposition> {
        if !record.is_live() {
            return Ok(RoleDisposition::Terminal);
        }
        if !self.role_assignment_is_actionable(record.assignment())? {
            return Ok(RoleDisposition::ReturnOnly);
        }
        match self.validate_role_owner_current(project, context, record) {
            Ok(()) => Ok(RoleDisposition::SubmitOrReturn),
            Err(error)
                if matches!(
                    error.kind(),
                    ErrorKind::Stale | ErrorKind::InvalidTransition
                ) =>
            {
                Ok(RoleDisposition::ReturnOnly)
            }
            Err(error) => Err(error),
        }
    }

    pub(crate) fn navigation_role_for_execution(
        &self,
        reference: &ExecutionReference,
    ) -> Option<RoleAttemptPath> {
        self.execution_references
            .iter()
            .find_map(|(identity, candidate)| {
                if candidate != reference {
                    return None;
                }
                match identity {
                    CompatibilityExecutionIdentity::Role(attempt) => Some(*attempt),
                    _ => None,
                }
            })
    }

    pub(crate) fn navigation_attestation(
        &self,
        reference: &ExecutionReference,
    ) -> Option<&AttestationRecord> {
        self.attestations.get(reference)
    }

    pub(crate) fn navigation_finding(
        &self,
        reference: FindingReference,
    ) -> Result<Option<Finding>> {
        Ok(self.findings()?.remove(&reference))
    }
}
