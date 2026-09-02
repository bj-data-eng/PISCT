use super::*;

/// Reads the current planning projection for one project.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectQuery {
    project: ProjectKey,
}

impl ProjectQuery {
    #[must_use]
    pub const fn new(project: ProjectKey) -> Self {
        Self { project }
    }

    #[must_use]
    pub const fn project(&self) -> &ProjectKey {
        &self.project
    }
}

/// Recomputes exact affected-only confirmation state.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ConfirmationPreviewQuery {
    project: ProjectKey,
    epoch: ProjectEpoch,
    candidate: CandidateReference,
}

/// Reads one exact current candidate's bounded planning-review package.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PlanningReviewPackageQuery {
    project: ProjectKey,
    epoch: ProjectEpoch,
    candidate: CandidateReference,
}

impl PlanningReviewPackageQuery {
    pub fn new(
        project: ProjectKey,
        epoch: ProjectEpoch,
        candidate: CandidateReference,
    ) -> crate::Result<Self> {
        validate_candidate_project(&project, candidate)?;
        Ok(Self {
            project,
            epoch,
            candidate,
        })
    }

    #[must_use]
    pub const fn project(&self) -> &ProjectKey {
        &self.project
    }

    #[must_use]
    pub const fn epoch(&self) -> ProjectEpoch {
        self.epoch
    }

    #[must_use]
    pub const fn candidate(&self) -> CandidateReference {
        self.candidate
    }
}

impl ConfirmationPreviewQuery {
    pub fn new(
        project: ProjectKey,
        epoch: ProjectEpoch,
        candidate: CandidateReference,
    ) -> crate::Result<Self> {
        validate_candidate_project(&project, candidate)?;
        Ok(Self {
            project,
            epoch,
            candidate,
        })
    }

    #[must_use]
    pub const fn project(&self) -> &ProjectKey {
        &self.project
    }

    #[must_use]
    pub const fn epoch(&self) -> ProjectEpoch {
        self.epoch
    }

    #[must_use]
    pub const fn candidate(&self) -> CandidateReference {
        self.candidate
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PlanningReviewPackageQueryWire {
    project: ProjectKey,
    epoch: ProjectEpoch,
    candidate: CandidateReference,
}

impl<'de> Deserialize<'de> for PlanningReviewPackageQuery {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = PlanningReviewPackageQueryWire::deserialize(deserializer)?;
        Self::new(wire.project, wire.epoch, wire.candidate).map_err(serde::de::Error::custom)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfirmationPreviewQueryWire {
    project: ProjectKey,
    epoch: ProjectEpoch,
    candidate: CandidateReference,
}

impl<'de> Deserialize<'de> for ConfirmationPreviewQuery {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = ConfirmationPreviewQueryWire::deserialize(deserializer)?;
        Self::new(wire.project, wire.epoch, wire.candidate).map_err(serde::de::Error::custom)
    }
}

/// Resolves one permanent published `Path/V@clause` locator.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PublishedClauseQuery {
    project: ProjectKey,
    locator: crate::RevisionLocator,
}

impl PublishedClauseQuery {
    pub fn new(project: ProjectKey, locator: crate::RevisionLocator) -> crate::Result<Self> {
        if locator.revision().path().project() != project.project() {
            return Err(invalid("published clause belongs to a different project"));
        }
        Ok(Self { project, locator })
    }

    #[must_use]
    pub const fn project(&self) -> &ProjectKey {
        &self.project
    }

    #[must_use]
    pub const fn locator(&self) -> &crate::RevisionLocator {
        &self.locator
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PublishedClauseQueryWire {
    project: ProjectKey,
    locator: crate::RevisionLocator,
}

impl<'de> Deserialize<'de> for PublishedClauseQuery {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = PublishedClauseQueryWire::deserialize(deserializer)?;
        Self::new(wire.project, wire.locator).map_err(serde::de::Error::custom)
    }
}

/// Reads the exact current accepted planning projection at one project epoch.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AcceptedPlanningQuery {
    project: ProjectKey,
    epoch: ProjectEpoch,
}

impl AcceptedPlanningQuery {
    #[must_use]
    pub const fn new(project: ProjectKey, epoch: ProjectEpoch) -> Self {
        Self { project, epoch }
    }

    #[must_use]
    pub const fn project(&self) -> &ProjectKey {
        &self.project
    }

    #[must_use]
    pub const fn epoch(&self) -> ProjectEpoch {
        self.epoch
    }
}

/// Reads complete current lifecycle authority for one project.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LifecycleQuery {
    project: ProjectKey,
}

impl LifecycleQuery {
    #[must_use]
    pub const fn new(project: ProjectKey) -> Self {
        Self { project }
    }

    #[must_use]
    pub const fn project(&self) -> &ProjectKey {
        &self.project
    }
}

/// Reads derived authority for one exact declared action target.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ActionAuthorityQuery {
    project: ProjectKey,
    action: ActionKind,
    target: ActionTarget,
}

impl ActionAuthorityQuery {
    pub fn new(
        project: ProjectKey,
        action: ActionKind,
        target: ActionTarget,
    ) -> crate::Result<Self> {
        if target.project() != project.project() {
            return Err(invalid(
                "action-authority target belongs to a different project",
            ));
        }
        validate_action_target(action, target)?;
        Ok(Self {
            project,
            action,
            target,
        })
    }

    #[must_use]
    pub const fn project(&self) -> &ProjectKey {
        &self.project
    }

    #[must_use]
    pub const fn action(&self) -> ActionKind {
        self.action
    }

    #[must_use]
    pub const fn target(&self) -> ActionTarget {
        self.target
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ActionAuthorityQueryWire {
    project: ProjectKey,
    action: ActionKind,
    target: ActionTarget,
}

impl<'de> Deserialize<'de> for ActionAuthorityQuery {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = ActionAuthorityQueryWire::deserialize(deserializer)?;
        Self::new(wire.project, wire.action, wire.target).map_err(serde::de::Error::custom)
    }
}

/// Reads one exact immutable role-attempt record.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct RoleAttemptQuery {
    project: ProjectKey,
    attempt: RoleAttemptPath,
}

impl RoleAttemptQuery {
    pub fn new(project: ProjectKey, attempt: RoleAttemptPath) -> crate::Result<Self> {
        if attempt.revision().path().project() != project.project() {
            return Err(invalid("role attempt belongs to a different project"));
        }
        Ok(Self { project, attempt })
    }

    #[must_use]
    pub const fn project(&self) -> &ProjectKey {
        &self.project
    }

    #[must_use]
    pub const fn attempt(&self) -> RoleAttemptPath {
        self.attempt
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RoleAttemptQueryWire {
    project: ProjectKey,
    attempt: RoleAttemptPath,
}

impl<'de> Deserialize<'de> for RoleAttemptQuery {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = RoleAttemptQueryWire::deserialize(deserializer)?;
        Self::new(wire.project, wire.attempt).map_err(serde::de::Error::custom)
    }
}

/// Reads one exact immutable external-effect record.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct EffectQuery {
    project: ProjectKey,
    checkout: EffectCheckout,
}

impl EffectQuery {
    pub fn new(project: ProjectKey, checkout: EffectCheckout) -> crate::Result<Self> {
        if checkout.target().path().project() != project.project() {
            return Err(invalid("effect checkout belongs to a different project"));
        }
        Ok(Self { project, checkout })
    }

    #[must_use]
    pub const fn project(&self) -> &ProjectKey {
        &self.project
    }

    #[must_use]
    pub const fn checkout(&self) -> EffectCheckout {
        self.checkout
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EffectQueryWire {
    project: ProjectKey,
    checkout: EffectCheckout,
}

impl<'de> Deserialize<'de> for EffectQuery {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = EffectQueryWire::deserialize(deserializer)?;
        Self::new(wire.project, wire.checkout).map_err(serde::de::Error::custom)
    }
}

/// Reads one exact immutable finding-resolution binding.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct FindingResolutionQuery {
    project: ProjectKey,
    finding: crate::FindingReference,
}

impl FindingResolutionQuery {
    pub fn new(project: ProjectKey, finding: crate::FindingReference) -> crate::Result<Self> {
        if finding.review().revision().path().project() != project.project() {
            return Err(invalid("finding belongs to a different project"));
        }
        Ok(Self { project, finding })
    }

    #[must_use]
    pub const fn project(&self) -> &ProjectKey {
        &self.project
    }

    #[must_use]
    pub const fn finding(&self) -> crate::FindingReference {
        self.finding
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FindingResolutionQueryWire {
    project: ProjectKey,
    finding: crate::FindingReference,
}

impl<'de> Deserialize<'de> for FindingResolutionQuery {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = FindingResolutionQueryWire::deserialize(deserializer)?;
        Self::new(wire.project, wire.finding).map_err(serde::de::Error::custom)
    }
}
