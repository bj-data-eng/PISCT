//! Closed command and query surface for the owned core actor.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::{
    CandidateReference, ConfirmationPreview, CoreError, DraftPlan, DraftRevision, EntityKind,
    ErrorKind, Phase, PlanningReviewPackage, ProjectEpoch, ProjectKey, ProjectRevision,
    ReviewDecision, RoleKind,
};

fn invalid(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::InvalidInput, Phase::Normalize, message)
}

fn resource_limit(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::ResourceLimit, Phase::Normalize, message)
}

fn validate_plan_project(project: &ProjectKey, plan: &DraftPlan) -> crate::Result<()> {
    if project.project() == plan.project() {
        Ok(())
    } else {
        Err(invalid("draft plan belongs to a different project"))
    }
}

fn validate_candidate_project(
    project: &ProjectKey,
    candidate: CandidateReference,
) -> crate::Result<()> {
    if project.project() == candidate.project() {
        Ok(())
    } else {
        Err(invalid("candidate belongs to a different project"))
    }
}

fn acyclic(edges: impl IntoIterator<Item = (crate::RevisionPath, crate::RevisionPath)>) -> bool {
    let mut incoming = BTreeMap::<crate::RevisionPath, usize>::new();
    let mut outgoing = BTreeMap::<crate::RevisionPath, Vec<crate::RevisionPath>>::new();
    for (source, target) in edges {
        incoming.entry(source).or_default();
        *incoming.entry(target).or_default() += 1;
        outgoing.entry(source).or_default().push(target);
    }
    let mut ready = incoming
        .iter()
        .filter_map(|(node, degree)| (*degree == 0).then_some(*node))
        .collect::<BTreeSet<_>>();
    let mut visited = 0usize;
    while let Some(node) = ready.pop_first() {
        visited += 1;
        for target in outgoing.get(&node).into_iter().flatten() {
            let degree = incoming
                .get_mut(target)
                .expect("every target is initialized above");
            *degree -= 1;
            if *degree == 0 {
                ready.insert(*target);
            }
        }
    }
    visited == incoming.len()
}

/// Exact existence and epoch precondition for a project mutation.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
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

/// Records immutable planning-review evidence without promotion.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct RecordPlanningReview {
    project: ProjectKey,
    epoch: ProjectEpoch,
    candidate: CandidateReference,
    decision: ReviewDecision,
}

impl RecordPlanningReview {
    pub fn new(
        project: ProjectKey,
        epoch: ProjectEpoch,
        candidate: CandidateReference,
        decision: ReviewDecision,
    ) -> crate::Result<Self> {
        validate_candidate_project(&project, candidate)?;
        let target = decision.attempt().revision();
        if decision.attempt().role() != RoleKind::Reviewer
            || target.path().kind() != EntityKind::Project
            || target.path().project() != project.project()
            || target.version().get() != candidate.revision().get()
        {
            return Err(invalid(
                "planning review must use a reviewer attempt for the exact candidate project revision",
            ));
        }
        Ok(Self {
            project,
            epoch,
            candidate,
            decision,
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

    #[must_use]
    pub const fn decision(&self) -> &ReviewDecision {
        &self.decision
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecordPlanningReviewWire {
    project: ProjectKey,
    epoch: ProjectEpoch,
    candidate: CandidateReference,
    decision: ReviewDecision,
}

impl<'de> Deserialize<'de> for RecordPlanningReview {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = RecordPlanningReviewWire::deserialize(deserializer)?;
        Self::new(wire.project, wire.epoch, wire.candidate, wire.decision)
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

/// Closed mutation interface serialized by the core owner.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    deny_unknown_fields,
    tag = "command",
    content = "request",
    rename_all = "snake_case"
)]
pub enum Command {
    CreateProjectDraft(CreateProjectDraft),
    StartDraft(StartDraft),
    ReplaceDraft(ReplaceDraft),
    RebaseDraft(RebaseDraft),
    AbandonDraft(AbandonDraft),
    MoveDraftSubtree(MoveDraftSubtree),
    PublishDraft(PublishDraft),
    RecordPlanningReview(RecordPlanningReview),
    ConfirmCandidate(ConfirmCandidate),
    AbandonCandidate(AbandonCandidate),
    DeleteDraftProject(DeleteDraftProject),
    SetProjectArchived(SetProjectArchived),
}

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

/// Closed read-only interface serialized with mutations.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    deny_unknown_fields,
    tag = "query",
    content = "request",
    rename_all = "snake_case"
)]
pub enum Query {
    Project(ProjectQuery),
    Draft(ProjectQuery),
    PlanningReviewPackage(PlanningReviewPackageQuery),
    ConfirmationPreview(ConfirmationPreviewQuery),
    PublishedClause(PublishedClauseQuery),
    AcceptedPlanning(AcceptedPlanningQuery),
}

/// Current planning projection for one project.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ProjectSnapshot {
    project: ProjectKey,
    epoch: ProjectEpoch,
    accepted: Option<ProjectRevision>,
    draft: Option<DraftRevision>,
    candidate: Option<CandidateReference>,
    review: Option<crate::PlanningReviewEvidence>,
    archived: bool,
}

impl ProjectSnapshot {
    pub(crate) fn new(
        project: ProjectKey,
        epoch: ProjectEpoch,
        accepted: Option<ProjectRevision>,
        draft: Option<DraftRevision>,
        candidate: Option<CandidateReference>,
        review: Option<crate::PlanningReviewEvidence>,
        archived: bool,
    ) -> crate::Result<Self> {
        if let Some(candidate) = candidate {
            validate_candidate_project(&project, candidate)?;
        }
        if review
            .as_ref()
            .is_some_and(|review| Some(review.candidate()) != candidate)
        {
            return Err(invalid(
                "project snapshot review does not belong to its current candidate",
            ));
        }
        if archived && (accepted.is_none() || draft.is_some() || candidate.is_some()) {
            return Err(invalid(
                "an archived project requires accepted planning and no draft or candidate",
            ));
        }
        Ok(Self {
            project,
            epoch,
            accepted,
            draft,
            candidate,
            review,
            archived,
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
    pub const fn accepted(&self) -> Option<ProjectRevision> {
        self.accepted
    }

    #[must_use]
    pub const fn draft(&self) -> Option<DraftRevision> {
        self.draft
    }

    #[must_use]
    pub const fn candidate(&self) -> Option<CandidateReference> {
        self.candidate
    }

    #[must_use]
    pub const fn review(&self) -> Option<&crate::PlanningReviewEvidence> {
        self.review.as_ref()
    }

    #[must_use]
    pub const fn is_archived(&self) -> bool {
        self.archived
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectSnapshotWire {
    project: ProjectKey,
    epoch: ProjectEpoch,
    accepted: Option<ProjectRevision>,
    draft: Option<DraftRevision>,
    candidate: Option<CandidateReference>,
    review: Option<crate::PlanningReviewEvidence>,
    archived: bool,
}

impl<'de> Deserialize<'de> for ProjectSnapshot {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = ProjectSnapshotWire::deserialize(deserializer)?;
        Self::new(
            wire.project,
            wire.epoch,
            wire.accepted,
            wire.draft,
            wire.candidate,
            wire.review,
            wire.archived,
        )
        .map_err(serde::de::Error::custom)
    }
}

/// Resolved immutable published section content.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PublishedClause {
    locator: crate::RevisionLocator,
    heading: crate::Heading,
    body: crate::MarkdownBody,
}

impl PublishedClause {
    pub(crate) fn new(
        locator: crate::RevisionLocator,
        heading: crate::Heading,
        body: crate::MarkdownBody,
        limits: &crate::CoreLimits,
    ) -> crate::Result<Self> {
        if heading
            .as_str()
            .len()
            .checked_add(body.as_str().len())
            .is_none_or(|bytes| bytes > limits.max_document_bytes())
        {
            return Err(resource_limit(
                "published clause exceeds the intrinsic document byte limit",
            ));
        }
        Ok(Self {
            locator,
            heading,
            body,
        })
    }

    #[must_use]
    pub const fn locator(&self) -> &crate::RevisionLocator {
        &self.locator
    }

    #[must_use]
    pub const fn heading(&self) -> &crate::Heading {
        &self.heading
    }

    #[must_use]
    pub const fn body(&self) -> &crate::MarkdownBody {
        &self.body
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PublishedClauseWire {
    locator: crate::RevisionLocator,
    heading: crate::Heading,
    body: crate::MarkdownBody,
}

impl<'de> Deserialize<'de> for PublishedClause {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = PublishedClauseWire::deserialize(deserializer)?;
        Self::new(
            wire.locator,
            wire.heading,
            wire.body,
            &crate::CoreLimits::intrinsic_decode(),
        )
        .map_err(serde::de::Error::custom)
    }
}

/// Bounded current accepted planning needed by downstream package builders.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct AcceptedPlanning {
    project: ProjectKey,
    epoch: ProjectEpoch,
    accepted: ProjectRevision,
    selection: Box<[(crate::PlanningPath, crate::RevisionPath)]>,
    documents: Box<[(crate::RevisionPath, crate::PlanningDocument)]>,
    dependencies: Box<[crate::Dependency]>,
    references: crate::NamedReferenceSet,
    lineage: Box<[crate::Lineage]>,
}

pub(crate) struct AcceptedPlanningContent {
    pub(crate) selection: Vec<(crate::PlanningPath, crate::RevisionPath)>,
    pub(crate) documents: Vec<(crate::RevisionPath, crate::PlanningDocument)>,
    pub(crate) dependencies: Vec<crate::Dependency>,
    pub(crate) references: crate::NamedReferenceSet,
    pub(crate) lineage: Vec<crate::Lineage>,
}

impl AcceptedPlanning {
    pub(crate) fn new(
        project: ProjectKey,
        epoch: ProjectEpoch,
        accepted: ProjectRevision,
        content: AcceptedPlanningContent,
        limits: &crate::CoreLimits,
    ) -> crate::Result<Self> {
        let AcceptedPlanningContent {
            selection,
            documents,
            dependencies,
            references,
            lineage,
        } = content;
        let maximum_documents = limits.max_selected_entities_per_project().saturating_mul(2);
        if selection.len() > limits.max_selected_entities_per_project()
            || documents.len() > maximum_documents
            || references.len() > limits.max_selected_entities_per_project()
            || lineage.len() > limits.max_selected_entities_per_project()
        {
            return Err(resource_limit(
                "accepted planning exceeds an intrinsic collection limit",
            ));
        }
        let mut document_bytes = 0usize;
        for (_, document) in &documents {
            document.validate(limits).map_err(|error| {
                invalid(format!("accepted planning document is invalid: {error}"))
            })?;
            document_bytes = document_bytes
                .checked_add(crate::planning::encode_document(document).encode().len())
                .ok_or_else(|| resource_limit("accepted planning document size overflowed"))?;
        }
        if document_bytes > limits.max_review_package_bytes() {
            return Err(resource_limit(
                "accepted planning exceeds the intrinsic package byte limit",
            ));
        }
        if selection.is_empty()
            || selection.windows(2).any(|pair| pair[0].0 >= pair[1].0)
            || selection.iter().any(|(path, revision)| {
                path.project() != project.project() || revision.path() != *path
            })
            || !selection.iter().any(|(path, revision)| {
                path.kind() == EntityKind::Project && revision.version().get() == accepted.get()
            })
        {
            return Err(invalid(
                "accepted selection must be canonical and contain the accepted project revision",
            ));
        }
        if documents.windows(2).any(|pair| pair[0].0 >= pair[1].0)
            || documents
                .iter()
                .any(|(revision, _)| revision.path().project() != project.project())
        {
            return Err(invalid(
                "accepted planning documents must be canonical and project-local",
            ));
        }
        let selected = selection
            .iter()
            .map(|(_, revision)| *revision)
            .collect::<BTreeSet<_>>();
        let available = documents
            .iter()
            .map(|(revision, _)| *revision)
            .collect::<BTreeSet<_>>();
        if !selected.is_subset(&available) {
            return Err(invalid(
                "accepted planning omits a selected immutable document",
            ));
        }
        let mut per_dependent = BTreeMap::new();
        let mut per_graph = BTreeMap::new();
        for dependency in &dependencies {
            *per_dependent
                .entry(dependency.dependent().path())
                .or_insert(0usize) += 1;
            let boundary = dependency
                .dependent()
                .path()
                .parent()
                .ok_or_else(|| invalid("accepted dependency has no local graph boundary"))?;
            *per_graph.entry(boundary).or_insert(0usize) += 1;
        }
        if per_dependent
            .values()
            .any(|count| *count > limits.max_dependencies_per_entity())
            || per_graph
                .values()
                .any(|count| *count > limits.max_sequence_edges())
            || dependencies.windows(2).any(|pair| pair[0] >= pair[1])
            || dependencies.iter().any(|dependency| {
                !selected.contains(&dependency.predecessor())
                    || !selected.contains(&dependency.dependent())
            })
            || !acyclic(
                dependencies
                    .iter()
                    .map(|edge| (edge.predecessor(), edge.dependent())),
            )
        {
            return Err(invalid(
                "accepted dependencies must be canonical and target selected revisions",
            ));
        }
        if references.as_slice().iter().any(|reference| {
            let target = reference.target();
            target.revision().path().project() != project.project()
                || documents
                    .binary_search_by_key(&target.revision(), |(revision, _)| *revision)
                    .ok()
                    .and_then(|index| documents[index].1.section(target.clause()))
                    .is_none()
        }) {
            return Err(invalid(
                "accepted named references require included project-local documents",
            ));
        }
        if lineage.windows(2).any(|pair| pair[0] >= pair[1])
            || lineage.iter().any(|edge| {
                edge.source().path().project() != project.project()
                    || edge.target().path().project() != project.project()
            })
            || !acyclic(lineage.iter().map(|edge| (edge.source(), edge.target())))
        {
            return Err(invalid(
                "accepted lineage must be canonical and project-local",
            ));
        }
        Ok(Self {
            project,
            epoch,
            accepted,
            selection: selection.into_boxed_slice(),
            documents: documents.into_boxed_slice(),
            dependencies: dependencies.into_boxed_slice(),
            references,
            lineage: lineage.into_boxed_slice(),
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
    pub const fn accepted(&self) -> ProjectRevision {
        self.accepted
    }

    #[must_use]
    pub fn selection(&self) -> &[(crate::PlanningPath, crate::RevisionPath)] {
        &self.selection
    }

    #[must_use]
    pub fn documents(&self) -> &[(crate::RevisionPath, crate::PlanningDocument)] {
        &self.documents
    }

    #[must_use]
    pub fn dependencies(&self) -> &[crate::Dependency] {
        &self.dependencies
    }

    #[must_use]
    pub const fn references(&self) -> &crate::NamedReferenceSet {
        &self.references
    }

    #[must_use]
    pub fn lineage(&self) -> &[crate::Lineage] {
        &self.lineage
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AcceptedPlanningWire {
    project: ProjectKey,
    epoch: ProjectEpoch,
    accepted: ProjectRevision,
    selection: Vec<(crate::PlanningPath, crate::RevisionPath)>,
    documents: Vec<(crate::RevisionPath, crate::PlanningDocument)>,
    dependencies: Vec<crate::Dependency>,
    references: crate::NamedReferenceSet,
    lineage: Vec<crate::Lineage>,
}

impl<'de> Deserialize<'de> for AcceptedPlanning {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = AcceptedPlanningWire::deserialize(deserializer)?;
        Self::new(
            wire.project,
            wire.epoch,
            wire.accepted,
            AcceptedPlanningContent {
                selection: wire.selection,
                documents: wire.documents,
                dependencies: wire.dependencies,
                references: wire.references,
                lineage: wire.lineage,
            },
            &crate::CoreLimits::intrinsic_decode(),
        )
        .map_err(serde::de::Error::custom)
    }
}

/// Exact state returned after creating, starting, replacing, or moving a draft.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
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

/// Exact state returned after planning-review evidence is recorded.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PlanningReviewRecorded {
    epoch: ProjectEpoch,
    candidate: CandidateReference,
}

impl PlanningReviewRecorded {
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

/// Exact state returned after candidate confirmation.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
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
pub struct ArchiveChanged {
    epoch: ProjectEpoch,
    archived: bool,
}

/// Exact state returned after a mutable draft is abandoned.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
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

/// Successful result of one authoritative command.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    deny_unknown_fields,
    tag = "result",
    content = "value",
    rename_all = "snake_case"
)]
pub enum CommandResult {
    DraftCurrent(DraftCurrent),
    DraftAbandoned(DraftAbandoned),
    CandidatePublished(CandidatePublished),
    PlanningReviewRecorded(PlanningReviewRecorded),
    CandidateConfirmed(CandidateConfirmed),
    CandidateAbandoned(CandidateAbandoned),
    DraftProjectDeleted,
    ArchiveChanged(ArchiveChanged),
}

/// Successful result of one read-only query.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    deny_unknown_fields,
    tag = "result",
    content = "value",
    rename_all = "snake_case"
)]
pub enum QueryResult {
    Project(ProjectSnapshot),
    Draft(crate::ProjectDraft),
    PlanningReviewPackage(Box<PlanningReviewPackage>),
    ConfirmationPreview(ConfirmationPreview),
    PublishedClause(PublishedClause),
    AcceptedPlanning(AcceptedPlanning),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        DocumentSection, DraftEntity, Heading, MarkdownBody, PathCode, PlanningDocument,
        ProjectPath, WorkspaceName,
    };

    fn project() -> ProjectKey {
        ProjectKey::new(
            WorkspaceName::new("workspace").expect("workspace"),
            ProjectPath::new(PathCode::new(1).expect("path")),
        )
    }

    fn plan(project: ProjectPath) -> DraftPlan {
        let document = PlanningDocument::new(
            Heading::new("Project").expect("heading"),
            vec![DocumentSection::new(
                Heading::new("Scope").expect("heading"),
                MarkdownBody::new("Bounded scope.").expect("body"),
                Vec::new(),
            )],
            &crate::CoreLimits::default(),
        )
        .expect("document");
        DraftPlan::new(
            project,
            vec![DraftEntity::new(project.into(), document)],
            Vec::new(),
            Vec::new(),
            Vec::new(),
            &crate::CoreLimits::default(),
        )
        .expect("plan")
    }

    #[test]
    fn project_guard_distinguishes_absence_from_exact_epoch() {
        assert_ne!(
            ProjectGuard::Absent,
            ProjectGuard::Exact(ProjectEpoch::INITIAL)
        );
    }

    #[test]
    fn confirmation_request_keeps_exact_project_scope() {
        let project = project();
        let request = ConfirmCandidate::new(
            project.clone(),
            ProjectEpoch::INITIAL,
            CandidateReference::new(project.project(), ProjectRevision::INITIAL),
        )
        .expect("valid confirmation request");
        assert_eq!(request.project(), &project);
    }

    #[test]
    fn command_wire_rejects_unknown_envelope_and_request_fields() {
        let project = project();
        let command = Command::ConfirmCandidate(
            ConfirmCandidate::new(
                project.clone(),
                ProjectEpoch::INITIAL,
                CandidateReference::new(project.project(), ProjectRevision::INITIAL),
            )
            .expect("valid confirmation request"),
        );
        let mut envelope = serde_json::to_value(&command).expect("command wire");
        envelope["unexpected"] = serde_json::json!(true);
        assert!(serde_json::from_value::<Command>(envelope).is_err());

        let mut request = serde_json::to_value(command).expect("command wire");
        request["request"]["unexpected"] = serde_json::json!(true);
        assert!(serde_json::from_value::<Command>(request).is_err());
    }

    #[test]
    fn request_constructors_and_wires_reject_cross_project_authority() {
        let project = project();
        let other = ProjectPath::new(PathCode::new(2).expect("path"));
        assert!(CreateProjectDraft::new(project.clone(), plan(other)).is_err());
        assert!(
            ConfirmCandidate::new(
                project.clone(),
                ProjectEpoch::INITIAL,
                CandidateReference::new(other, ProjectRevision::INITIAL),
            )
            .is_err()
        );

        let request = CreateProjectDraft::new(project.clone(), plan(project.project()))
            .expect("valid create request");
        let mut wire = serde_json::to_value(request).expect("request wire");
        wire["project"]["project"] = serde_json::json!("P02");
        assert!(serde_json::from_value::<CreateProjectDraft>(wire).is_err());

        let reuse = CreateProjectDraft::reuse(
            project.clone(),
            ProjectEpoch::new(7).expect("epoch"),
            plan(project.project()),
        )
        .expect("valid guarded reuse");
        assert_eq!(
            reuse.guard(),
            ProjectGuard::Exact(ProjectEpoch::new(7).expect("epoch"))
        );
        let wire = serde_json::to_value(&reuse).expect("reuse wire");
        assert_eq!(
            serde_json::from_value::<CreateProjectDraft>(wire.clone()).expect("reuse round trip"),
            reuse
        );
        let mut missing_guard = wire;
        missing_guard
            .as_object_mut()
            .expect("request object")
            .remove("guard");
        assert!(serde_json::from_value::<CreateProjectDraft>(missing_guard).is_err());

        let request = ConfirmCandidate::new(
            project.clone(),
            ProjectEpoch::INITIAL,
            CandidateReference::new(project.project(), ProjectRevision::INITIAL),
        )
        .expect("valid confirmation request");
        let mut wire = serde_json::to_value(request).expect("request wire");
        wire["candidate"]["project"] = serde_json::json!("P02");
        assert!(serde_json::from_value::<ConfirmCandidate>(wire).is_err());
    }
}
