//! Host links over owner-produced completion and execution projections.

use super::*;

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[serde(bound(
    deserialize = "core::RoleAssignmentView<RECEIVED>: Deserialize<'de>, core::RoleSubmissionView<RECEIVED>: Deserialize<'de>, core::FindingContextView<RECEIVED>: Deserialize<'de>"
))]
#[schemars(rename = "RoleInspection")]
pub struct RoleInspection<const RECEIVED: bool = false> {
    project: core::ProjectKey,
    epoch: core::ProjectEpoch,
    assignment: core::RoleAssignmentView<RECEIVED>,
    disposition: core::RoleDisposition,
    submission: Option<core::RoleSubmissionView<RECEIVED>>,
    basis_after: Option<core::BasisObservation>,
    findings: Box<[core::FindingContextView<RECEIVED>]>,
    evidence_read: Option<ReadLink>,
}

impl From<core::RoleContextView> for RoleInspection {
    fn from(value: core::RoleContextView) -> Self {
        Self {
            project: value.project().clone(),
            epoch: value.epoch(),
            assignment: value.assignment().clone(),
            disposition: value.disposition(),
            submission: value.submission().cloned(),
            basis_after: value.basis_after().cloned(),
            findings: value.findings().into(),
            evidence_read: value.submission().map(|_| {
                ReadLink::new(Read::RoleEvidence(
                    core::RoleContextQuery::new(
                        value.project().workspace().clone(),
                        value.assignment().attempt(),
                    )
                    .with_epoch(value.epoch()),
                ))
            }),
        }
    }
}

impl<const RECEIVED: bool> RoleInspection<RECEIVED> {
    #[must_use]
    pub const fn project(&self) -> &core::ProjectKey {
        &self.project
    }
    #[must_use]
    pub const fn epoch(&self) -> core::ProjectEpoch {
        self.epoch
    }
    #[must_use]
    pub const fn assignment(&self) -> &core::RoleAssignmentView<RECEIVED> {
        &self.assignment
    }
    #[must_use]
    pub const fn disposition(&self) -> core::RoleDisposition {
        self.disposition
    }
    #[must_use]
    pub const fn submission(&self) -> Option<&core::RoleSubmissionView<RECEIVED>> {
        self.submission.as_ref()
    }
    #[must_use]
    pub const fn basis_after(&self) -> Option<&core::BasisObservation> {
        self.basis_after.as_ref()
    }
    #[must_use]
    pub fn findings(&self) -> &[core::FindingContextView<RECEIVED>] {
        &self.findings
    }
    #[must_use]
    pub const fn evidence_read(&self) -> Option<&ReadLink> {
        self.evidence_read.as_ref()
    }
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[serde(bound(deserialize = "RoleInspection<RECEIVED>: Deserialize<'de>"))]
#[schemars(rename = "ExecutionInspectionView")]
pub struct ExecutionInspectionView<const RECEIVED: bool = false> {
    epoch: core::ProjectEpoch,
    execution: core::ExecutionInspection,
    completion: Option<core::CompletionInspection>,
    role: Option<Box<RoleInspection<RECEIVED>>>,
    attestation: Option<core::AttestationReceipt>,
}

impl From<core::ExecutionContextView> for ExecutionInspectionView {
    fn from(value: core::ExecutionContextView) -> Self {
        Self {
            epoch: value.epoch(),
            execution: value.execution().clone(),
            completion: value.completion().cloned(),
            role: value
                .role()
                .cloned()
                .map(RoleInspection::from)
                .map(Box::new),
            attestation: value.attestation().cloned(),
        }
    }
}

impl<const RECEIVED: bool> ExecutionInspectionView<RECEIVED> {
    #[must_use]
    pub const fn epoch(&self) -> core::ProjectEpoch {
        self.epoch
    }
    #[must_use]
    pub const fn execution(&self) -> &core::ExecutionInspection {
        &self.execution
    }
    #[must_use]
    pub const fn completion(&self) -> Option<&core::CompletionInspection> {
        self.completion.as_ref()
    }
    #[must_use]
    pub fn role(&self) -> Option<&RoleInspection<RECEIVED>> {
        self.role.as_deref()
    }
    #[must_use]
    pub const fn attestation(&self) -> Option<&core::AttestationReceipt> {
        self.attestation.as_ref()
    }
}
