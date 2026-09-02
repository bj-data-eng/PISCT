use super::*;

/// Exact existence and epoch precondition for a project mutation.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub enum ProjectGuard {
    /// No project epoch has ever existed for this workspace-local code.
    Absent,
    /// A semantically deleted code retains this exact tombstone epoch.
    Exact(ProjectEpoch),
}

/// Creates a previously absent draft-only project.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct CreateProjectDraft {
    project: ProjectKey,
    guard: ProjectGuard,
    plan: DraftPlan,
}

impl CreateProjectDraft {
    /// Binds one complete validated draft to a first-ever project identity.
    pub fn new(project: ProjectKey, plan: DraftPlan) -> crate::Result<Self> {
        Self::with_guard(project, ProjectGuard::Absent, plan)
    }

    /// Reuses one semantically deleted code at its exact retained epoch.
    pub fn reuse(
        project: ProjectKey,
        tombstone: ProjectEpoch,
        plan: DraftPlan,
    ) -> crate::Result<Self> {
        Self::with_guard(project, ProjectGuard::Exact(tombstone), plan)
    }

    fn with_guard(
        project: ProjectKey,
        guard: ProjectGuard,
        plan: DraftPlan,
    ) -> crate::Result<Self> {
        validate_plan_project(&project, &plan)?;
        Ok(Self {
            project,
            guard,
            plan,
        })
    }

    /// Returns the portable project identity.
    #[must_use]
    pub const fn project(&self) -> &ProjectKey {
        &self.project
    }

    /// Returns the exact absence guard.
    #[must_use]
    pub const fn guard(&self) -> ProjectGuard {
        self.guard
    }

    /// Borrows the initial complete draft.
    #[must_use]
    pub const fn plan(&self) -> &DraftPlan {
        &self.plan
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateProjectDraftWire {
    project: ProjectKey,
    guard: ProjectGuard,
    plan: DraftPlan,
}

impl<'de> Deserialize<'de> for CreateProjectDraft {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = CreateProjectDraftWire::deserialize(deserializer)?;
        match wire.guard {
            ProjectGuard::Absent => Self::new(wire.project, wire.plan),
            ProjectGuard::Exact(tombstone) => Self::reuse(wire.project, tombstone, wire.plan),
        }
        .map_err(serde::de::Error::custom)
    }
}

/// Starts a mutable draft from one exact accepted project revision.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StartDraft {
    project: ProjectKey,
    epoch: ProjectEpoch,
    accepted: Option<ProjectRevision>,
}

impl StartDraft {
    /// Creates an exact start-draft request.
    #[must_use]
    pub const fn new(
        project: ProjectKey,
        epoch: ProjectEpoch,
        accepted: Option<ProjectRevision>,
    ) -> Self {
        Self {
            project,
            epoch,
            accepted,
        }
    }

    /// Returns the portable project identity.
    #[must_use]
    pub const fn project(&self) -> &ProjectKey {
        &self.project
    }

    /// Returns the exact project mutation epoch.
    #[must_use]
    pub const fn epoch(&self) -> ProjectEpoch {
        self.epoch
    }

    /// Returns the accepted revision from which the draft must start.
    #[must_use]
    pub const fn accepted(&self) -> Option<ProjectRevision> {
        self.accepted
    }
}

/// Replaces all authored content in one exact mutable draft.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ReplaceDraft {
    project: ProjectKey,
    epoch: ProjectEpoch,
    draft: DraftRevision,
    plan: DraftPlan,
}

/// Reconciles a concurrent draft to one exact newly accepted basis.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct RebaseDraft {
    project: ProjectKey,
    epoch: ProjectEpoch,
    draft: DraftRevision,
    accepted: ProjectRevision,
    plan: DraftPlan,
}

impl RebaseDraft {
    pub fn new(
        project: ProjectKey,
        epoch: ProjectEpoch,
        draft: DraftRevision,
        accepted: ProjectRevision,
        plan: DraftPlan,
    ) -> crate::Result<Self> {
        validate_plan_project(&project, &plan)?;
        Ok(Self {
            project,
            epoch,
            draft,
            accepted,
            plan,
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
    pub const fn draft(&self) -> DraftRevision {
        self.draft
    }

    #[must_use]
    pub const fn accepted(&self) -> ProjectRevision {
        self.accepted
    }

    #[must_use]
    pub const fn plan(&self) -> &DraftPlan {
        &self.plan
    }
}

/// Explicitly abandons one exact current mutable draft.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AbandonDraft {
    project: ProjectKey,
    epoch: ProjectEpoch,
    draft: DraftRevision,
}

impl AbandonDraft {
    #[must_use]
    pub const fn new(project: ProjectKey, epoch: ProjectEpoch, draft: DraftRevision) -> Self {
        Self {
            project,
            epoch,
            draft,
        }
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
    pub const fn draft(&self) -> DraftRevision {
        self.draft
    }
}

impl ReplaceDraft {
    /// Creates a stale-guarded complete draft replacement.
    pub fn new(
        project: ProjectKey,
        epoch: ProjectEpoch,
        draft: DraftRevision,
        plan: DraftPlan,
    ) -> crate::Result<Self> {
        validate_plan_project(&project, &plan)?;
        Ok(Self {
            project,
            epoch,
            draft,
            plan,
        })
    }

    /// Returns the portable project identity.
    #[must_use]
    pub const fn project(&self) -> &ProjectKey {
        &self.project
    }

    /// Returns the exact project mutation epoch.
    #[must_use]
    pub const fn epoch(&self) -> ProjectEpoch {
        self.epoch
    }

    /// Returns the exact mutable draft revision.
    #[must_use]
    pub const fn draft(&self) -> DraftRevision {
        self.draft
    }

    /// Borrows the complete replacement.
    #[must_use]
    pub const fn plan(&self) -> &DraftPlan {
        &self.plan
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReplaceDraftWire {
    project: ProjectKey,
    epoch: ProjectEpoch,
    draft: DraftRevision,
    plan: DraftPlan,
}

impl<'de> Deserialize<'de> for ReplaceDraft {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = ReplaceDraftWire::deserialize(deserializer)?;
        Self::new(wire.project, wire.epoch, wire.draft, wire.plan).map_err(serde::de::Error::custom)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RebaseDraftWire {
    project: ProjectKey,
    epoch: ProjectEpoch,
    draft: DraftRevision,
    accepted: ProjectRevision,
    plan: DraftPlan,
}

impl<'de> Deserialize<'de> for RebaseDraft {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = RebaseDraftWire::deserialize(deserializer)?;
        Self::new(
            wire.project,
            wire.epoch,
            wire.draft,
            wire.accepted,
            wire.plan,
        )
        .map_err(serde::de::Error::custom)
    }
}

/// Moves one wholly unissued subtree inside the current mutable draft.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct MoveDraftSubtree {
    project: ProjectKey,
    epoch: ProjectEpoch,
    draft: DraftRevision,
    source: crate::PlanningPath,
    destination: crate::PlanningPath,
}

impl MoveDraftSubtree {
    /// Creates an exact path-move request.
    pub fn new(
        project: ProjectKey,
        epoch: ProjectEpoch,
        draft: DraftRevision,
        source: crate::PlanningPath,
        destination: crate::PlanningPath,
    ) -> crate::Result<Self> {
        if source.kind() == EntityKind::Project
            || source.kind() != destination.kind()
            || source.project() != project.project()
            || destination.project() != project.project()
        {
            return Err(invalid(
                "subtree move requires compatible non-project paths in the request project",
            ));
        }
        Ok(Self {
            project,
            epoch,
            draft,
            source,
            destination,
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
    pub const fn draft(&self) -> DraftRevision {
        self.draft
    }

    #[must_use]
    pub const fn source(&self) -> crate::PlanningPath {
        self.source
    }

    #[must_use]
    pub const fn destination(&self) -> crate::PlanningPath {
        self.destination
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MoveDraftSubtreeWire {
    project: ProjectKey,
    epoch: ProjectEpoch,
    draft: DraftRevision,
    source: crate::PlanningPath,
    destination: crate::PlanningPath,
}

impl<'de> Deserialize<'de> for MoveDraftSubtree {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = MoveDraftSubtreeWire::deserialize(deserializer)?;
        Self::new(
            wire.project,
            wire.epoch,
            wire.draft,
            wire.source,
            wire.destination,
        )
        .map_err(serde::de::Error::custom)
    }
}

/// Freezes the current draft as a new immutable candidate.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PublishDraft {
    project: ProjectKey,
    epoch: ProjectEpoch,
    draft: DraftRevision,
    accepted: Option<ProjectRevision>,
    supersedes: Option<CandidateReference>,
}

impl PublishDraft {
    /// Publishes against the accepted basis and optionally supersedes an exact candidate.
    pub fn new(
        project: ProjectKey,
        epoch: ProjectEpoch,
        draft: DraftRevision,
        accepted: Option<ProjectRevision>,
        supersedes: Option<CandidateReference>,
    ) -> crate::Result<Self> {
        if let Some(candidate) = supersedes {
            validate_candidate_project(&project, candidate)?;
        }
        Ok(Self {
            project,
            epoch,
            draft,
            accepted,
            supersedes,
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
    pub const fn draft(&self) -> DraftRevision {
        self.draft
    }

    #[must_use]
    pub const fn accepted(&self) -> Option<ProjectRevision> {
        self.accepted
    }

    #[must_use]
    pub const fn supersedes(&self) -> Option<CandidateReference> {
        self.supersedes
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PublishDraftWire {
    project: ProjectKey,
    epoch: ProjectEpoch,
    draft: DraftRevision,
    accepted: Option<ProjectRevision>,
    supersedes: Option<CandidateReference>,
}

impl<'de> Deserialize<'de> for PublishDraft {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = PublishDraftWire::deserialize(deserializer)?;
        Self::new(
            wire.project,
            wire.epoch,
            wire.draft,
            wire.accepted,
            wire.supersedes,
        )
        .map_err(serde::de::Error::custom)
    }
}

/// Atomically promotes one reviewed candidate after affected-only rechecking.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ConfirmCandidate {
    project: ProjectKey,
    epoch: ProjectEpoch,
    candidate: CandidateReference,
}

impl ConfirmCandidate {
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
struct ConfirmCandidateWire {
    project: ProjectKey,
    epoch: ProjectEpoch,
    candidate: CandidateReference,
}

impl<'de> Deserialize<'de> for ConfirmCandidate {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = ConfirmCandidateWire::deserialize(deserializer)?;
        Self::new(wire.project, wire.epoch, wire.candidate).map_err(serde::de::Error::custom)
    }
}

/// Abandons one published-but-unconfirmed candidate.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct AbandonCandidate {
    project: ProjectKey,
    epoch: ProjectEpoch,
    candidate: CandidateReference,
}

impl AbandonCandidate {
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
struct AbandonCandidateWire {
    project: ProjectKey,
    epoch: ProjectEpoch,
    candidate: CandidateReference,
}

impl<'de> Deserialize<'de> for AbandonCandidate {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = AbandonCandidateWire::deserialize(deserializer)?;
        Self::new(wire.project, wire.epoch, wire.candidate).map_err(serde::de::Error::custom)
    }
}

/// Semantically deletes one never-published, never-issued draft project.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DeleteDraftProject {
    project: ProjectKey,
    epoch: ProjectEpoch,
    draft: DraftRevision,
}

impl DeleteDraftProject {
    #[must_use]
    pub const fn new(project: ProjectKey, epoch: ProjectEpoch, draft: DraftRevision) -> Self {
        Self {
            project,
            epoch,
            draft,
        }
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
    pub const fn draft(&self) -> DraftRevision {
        self.draft
    }
}

/// Archives or restores one published project.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SetProjectArchived {
    project: ProjectKey,
    epoch: ProjectEpoch,
    accepted: ProjectRevision,
    archived: bool,
}

impl SetProjectArchived {
    #[must_use]
    pub const fn new(
        project: ProjectKey,
        epoch: ProjectEpoch,
        accepted: ProjectRevision,
        archived: bool,
    ) -> Self {
        Self {
            project,
            epoch,
            accepted,
            archived,
        }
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
    pub const fn accepted(&self) -> ProjectRevision {
        self.accepted
    }

    #[must_use]
    pub const fn archived(&self) -> bool {
        self.archived
    }
}
