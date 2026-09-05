use super::*;

/// Exact state returned after creating, starting, replacing, or moving a draft.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct DraftCurrent {
    epoch: ProjectEpoch,
    draft: DraftRevision,
}

impl DraftCurrent {
    pub(crate) const fn new(epoch: ProjectEpoch, draft: DraftRevision) -> Self {
        Self { epoch, draft }
    }

    #[must_use]
    pub const fn epoch(self) -> ProjectEpoch {
        self.epoch
    }

    #[must_use]
    pub const fn draft(self) -> DraftRevision {
        self.draft
    }
}

/// Exact candidate and reviewer package returned by publication.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct CandidatePublished {
    epoch: ProjectEpoch,
    candidate: CandidateReference,
    package: Box<PlanningReviewPackage>,
}

impl CandidatePublished {
    pub(crate) fn new(
        epoch: ProjectEpoch,
        candidate: CandidateReference,
        package: Box<PlanningReviewPackage>,
    ) -> crate::Result<Self> {
        if package.candidate() != candidate {
            return Err(invalid(
                "published candidate and planning-review package disagree",
            ));
        }
        Ok(Self {
            epoch,
            candidate,
            package,
        })
    }

    #[must_use]
    pub const fn epoch(&self) -> ProjectEpoch {
        self.epoch
    }

    #[must_use]
    pub const fn candidate(&self) -> CandidateReference {
        self.candidate
    }

    #[must_use]
    pub const fn package(&self) -> &PlanningReviewPackage {
        &self.package
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CandidatePublishedWire {
    epoch: ProjectEpoch,
    candidate: CandidateReference,
    package: Box<PlanningReviewPackage>,
}

impl<'de> Deserialize<'de> for CandidatePublished {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = CandidatePublishedWire::deserialize(deserializer)?;
        Self::new(wire.epoch, wire.candidate, wire.package).map_err(serde::de::Error::custom)
    }
}

/// Exact state returned after candidate confirmation.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct CandidateConfirmed {
    epoch: ProjectEpoch,
    accepted: ProjectRevision,
}

impl CandidateConfirmed {
    pub(crate) const fn new(epoch: ProjectEpoch, accepted: ProjectRevision) -> Self {
        Self { epoch, accepted }
    }

    #[must_use]
    pub const fn epoch(self) -> ProjectEpoch {
        self.epoch
    }

    #[must_use]
    pub const fn accepted(self) -> ProjectRevision {
        self.accepted
    }
}

/// Exact state returned after candidate abandonment.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct CandidateAbandoned {
    epoch: ProjectEpoch,
    candidate: CandidateReference,
}

impl CandidateAbandoned {
    pub(crate) const fn new(epoch: ProjectEpoch, candidate: CandidateReference) -> Self {
        Self { epoch, candidate }
    }

    #[must_use]
    pub const fn epoch(self) -> ProjectEpoch {
        self.epoch
    }

    #[must_use]
    pub const fn candidate(self) -> CandidateReference {
        self.candidate
    }
}

/// Exact state returned after an archive-state transition.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct ArchiveChanged {
    epoch: ProjectEpoch,
    archived: bool,
}

/// Exact state returned after a mutable draft is abandoned.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct DraftAbandoned {
    epoch: ProjectEpoch,
}

impl DraftAbandoned {
    pub(crate) const fn new(epoch: ProjectEpoch) -> Self {
        Self { epoch }
    }

    #[must_use]
    pub const fn epoch(self) -> ProjectEpoch {
        self.epoch
    }
}

impl ArchiveChanged {
    pub(crate) const fn new(epoch: ProjectEpoch, archived: bool) -> Self {
        Self { epoch, archived }
    }

    #[must_use]
    pub const fn epoch(self) -> ProjectEpoch {
        self.epoch
    }

    #[must_use]
    pub const fn is_archived(self) -> bool {
        self.archived
    }
}

/// Exact result of the one-time lifecycle-basis establishment.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct LifecycleBasisEstablished {
    epoch: ProjectEpoch,
    basis: LifecycleBasisAuthority,
}

impl LifecycleBasisEstablished {
    pub(crate) const fn new(epoch: ProjectEpoch, basis: LifecycleBasisAuthority) -> Self {
        Self { epoch, basis }
    }

    #[must_use]
    pub const fn epoch(&self) -> ProjectEpoch {
        self.epoch
    }

    #[must_use]
    pub const fn basis(&self) -> &LifecycleBasisAuthority {
        &self.basis
    }
}

/// Frozen role assignment derived and persisted by the core.
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RoleCheckedOut {
    epoch: ProjectEpoch,
    assignment: crate::RoleAssignment,
}

impl RoleCheckedOut {
    pub(crate) const fn new(epoch: ProjectEpoch, assignment: crate::RoleAssignment) -> Self {
        Self { epoch, assignment }
    }

    #[must_use]
    pub const fn epoch(&self) -> ProjectEpoch {
        self.epoch
    }

    #[must_use]
    pub const fn assignment(&self) -> &crate::RoleAssignment {
        &self.assignment
    }
}

/// Immutable terminal return of one role attempt.
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RoleSubmitted {
    epoch: ProjectEpoch,
    submission: RoleSubmission,
    basis_after: Option<BasisObservation>,
}

impl RoleSubmitted {
    pub(crate) const fn new(
        epoch: ProjectEpoch,
        submission: RoleSubmission,
        basis_after: Option<BasisObservation>,
    ) -> Self {
        Self {
            epoch,
            submission,
            basis_after,
        }
    }

    #[must_use]
    pub const fn epoch(&self) -> ProjectEpoch {
        self.epoch
    }

    #[must_use]
    pub const fn submission(&self) -> &RoleSubmission {
        &self.submission
    }

    #[must_use]
    pub const fn basis_after(&self) -> Option<&BasisObservation> {
        self.basis_after.as_ref()
    }
}

/// Frozen external-effect checkout derived and persisted by the core.
#[cfg(test)]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EffectCheckedOut {
    epoch: ProjectEpoch,
    assignment: crate::EffectAssignment,
}

#[cfg(test)]
impl EffectCheckedOut {
    pub(crate) const fn new(epoch: ProjectEpoch, assignment: crate::EffectAssignment) -> Self {
        Self { epoch, assignment }
    }

    #[must_use]
    pub const fn epoch(&self) -> ProjectEpoch {
        self.epoch
    }

    #[must_use]
    pub const fn assignment(&self) -> &crate::EffectAssignment {
        &self.assignment
    }
}

/// Immutable terminal return of one external effect.
#[cfg(test)]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EffectSubmitted {
    epoch: ProjectEpoch,
    submission: EffectSubmission,
    basis_after: BasisObservation,
}

#[cfg(test)]
impl EffectSubmitted {
    pub(crate) const fn new(
        epoch: ProjectEpoch,
        submission: EffectSubmission,
        basis_after: BasisObservation,
    ) -> Self {
        Self {
            epoch,
            submission,
            basis_after,
        }
    }

    #[must_use]
    pub const fn epoch(&self) -> ProjectEpoch {
        self.epoch
    }

    #[must_use]
    pub const fn submission(&self) -> &EffectSubmission {
        &self.submission
    }

    #[must_use]
    pub const fn basis_after(&self) -> &BasisObservation {
        &self.basis_after
    }
}

/// Immutable accepted resolution binding for one blocking finding.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct FindingResolved {
    epoch: ProjectEpoch,
    resolution: FindingResolution,
}

impl FindingResolved {
    pub(crate) const fn new(epoch: ProjectEpoch, resolution: FindingResolution) -> Self {
        Self { epoch, resolution }
    }

    #[must_use]
    pub const fn epoch(&self) -> ProjectEpoch {
        self.epoch
    }

    #[must_use]
    pub const fn resolution(&self) -> &FindingResolution {
        &self.resolution
    }
}

/// Successful confirmation of one exact repository preview.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct RepositoryConfirmed {
    workspace_epoch: WorkspaceEpoch,
    attachment: RepositoryAttachment,
}

impl RepositoryConfirmed {
    pub(crate) fn new(
        workspace_epoch: WorkspaceEpoch,
        attachment: RepositoryAttachment,
    ) -> crate::Result<Self> {
        if attachment.result_workspace_epoch() != workspace_epoch {
            return Err(invalid(
                "repository confirmation epoch disagrees with its attachment",
            ));
        }
        Ok(Self {
            workspace_epoch,
            attachment,
        })
    }

    #[must_use]
    pub const fn workspace_epoch(&self) -> WorkspaceEpoch {
        self.workspace_epoch
    }

    #[must_use]
    pub const fn attachment(&self) -> &RepositoryAttachment {
        &self.attachment
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RepositoryConfirmedWire {
    workspace_epoch: WorkspaceEpoch,
    attachment: RepositoryAttachment,
}

impl<'de> Deserialize<'de> for RepositoryConfirmed {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = RepositoryConfirmedWire::deserialize(deserializer)?;
        Self::new(wire.workspace_epoch, wire.attachment).map_err(serde::de::Error::custom)
    }
}
