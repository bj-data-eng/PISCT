//! Closed command and query surface for the owned core actor.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    path::{Path, PathBuf},
};

use pisct_git::{BlobRequirement, RepoPath, SymlinkPolicy};
use serde::{Deserialize, Serialize};

use crate::{
    ActionKind, ActionTarget, AttemptNumber, BasisObservation, CandidateReference,
    ConfirmationPreview, CoreError, DraftPlan, DraftRevision, EffectAttemptNumber, EffectCheckout,
    EffectSubmission, EntityKind, ErrorKind, FindingResolution, LifecycleBasisAuthority, Phase,
    PlanningReviewPackage, ProjectEpoch, ProjectKey, ProjectRevision, RepositoryAttachment,
    RepositoryBlobEvidence, RepositoryChangeKind, RepositoryFileReference, RepositoryImpact,
    RepositoryKey, RepositoryRevision, RoleAttemptPath, RoleSubmission, WorkspaceEpoch,
    model::{lineage_is_contextually_valid, revision_graph_is_acyclic},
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

fn validate_action_target(action: ActionKind, target: ActionTarget) -> crate::Result<()> {
    let spec = crate::workflow::action_spec(action)
        .ok_or_else(|| invalid("action is not active in the compiled workflow"))?;
    let matches = match (spec.target(), target) {
        (crate::workflow::TargetKind::Candidate, ActionTarget::Candidate(_))
        | (crate::workflow::TargetKind::Finding, ActionTarget::Finding(_)) => true,
        (kind, ActionTarget::Revision(revision)) => kind.matches(revision.path().kind()),
        _ => false,
    };
    if matches {
        Ok(())
    } else {
        Err(invalid(
            "action and target kinds contradict the compiled workflow",
        ))
    }
}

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

/// Establishes the one initial lifecycle evidence basis after planning is accepted.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct EstablishLifecycleBasis {
    project: ProjectKey,
    epoch: ProjectEpoch,
    basis: LifecycleBasisAuthority,
}

impl EstablishLifecycleBasis {
    pub fn new(
        project: ProjectKey,
        epoch: ProjectEpoch,
        basis: LifecycleBasisAuthority,
    ) -> crate::Result<Self> {
        if basis.finalization_source().is_some() {
            return Err(invalid(
                "initial lifecycle basis cannot contain finalization source authority",
            ));
        }
        Ok(Self {
            project,
            epoch,
            basis,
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
    pub const fn basis(&self) -> &LifecycleBasisAuthority {
        &self.basis
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EstablishLifecycleBasisWire {
    project: ProjectKey,
    epoch: ProjectEpoch,
    basis: LifecycleBasisAuthority,
}

impl<'de> Deserialize<'de> for EstablishLifecycleBasis {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = EstablishLifecycleBasisWire::deserialize(deserializer)?;
        Self::new(wire.project, wire.epoch, wire.basis).map_err(serde::de::Error::custom)
    }
}

/// Requests the next exact worker or reviewer attempt for one declared action.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct CheckoutRole {
    project: ProjectKey,
    epoch: ProjectEpoch,
    action: ActionKind,
    target: ActionTarget,
    expected_attempt: AttemptNumber,
}

impl CheckoutRole {
    pub fn new(
        project: ProjectKey,
        epoch: ProjectEpoch,
        action: ActionKind,
        target: ActionTarget,
        expected_attempt: AttemptNumber,
    ) -> crate::Result<Self> {
        if target.project() != project.project() {
            return Err(invalid(
                "role checkout target belongs to a different project",
            ));
        }
        validate_action_target(action, target)?;
        if crate::workflow::action_spec(action)
            .and_then(|spec| spec.executor().role())
            .is_none()
        {
            return Err(invalid("role checkout action is not role-executed"));
        }
        Ok(Self {
            project,
            epoch,
            action,
            target,
            expected_attempt,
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
    pub const fn action(&self) -> ActionKind {
        self.action
    }

    #[must_use]
    pub const fn target(&self) -> ActionTarget {
        self.target
    }

    #[must_use]
    pub const fn expected_attempt(&self) -> AttemptNumber {
        self.expected_attempt
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CheckoutRoleWire {
    project: ProjectKey,
    epoch: ProjectEpoch,
    action: ActionKind,
    target: ActionTarget,
    expected_attempt: AttemptNumber,
}

impl<'de> Deserialize<'de> for CheckoutRole {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = CheckoutRoleWire::deserialize(deserializer)?;
        Self::new(
            wire.project,
            wire.epoch,
            wire.action,
            wire.target,
            wire.expected_attempt,
        )
        .map_err(serde::de::Error::custom)
    }
}

/// Returns one exact role outcome. The core observes and derives any
/// post-operation lifecycle basis; callers cannot author source authority.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct SubmitRole {
    project: ProjectKey,
    epoch: ProjectEpoch,
    submission: RoleSubmission,
}

impl SubmitRole {
    pub fn new(
        project: ProjectKey,
        epoch: ProjectEpoch,
        submission: RoleSubmission,
    ) -> crate::Result<Self> {
        if submission.attempt().revision().path().project() != project.project() {
            return Err(invalid("role submission belongs to a different project"));
        }
        Ok(Self {
            project,
            epoch,
            submission,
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
    pub const fn submission(&self) -> &RoleSubmission {
        &self.submission
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SubmitRoleWire {
    project: ProjectKey,
    epoch: ProjectEpoch,
    submission: RoleSubmission,
}

impl<'de> Deserialize<'de> for SubmitRole {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = SubmitRoleWire::deserialize(deserializer)?;
        Self::new(wire.project, wire.epoch, wire.submission).map_err(serde::de::Error::custom)
    }
}

/// Requests the next exact checkout for one declared external effect.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct CheckoutEffect {
    project: ProjectKey,
    epoch: ProjectEpoch,
    action: ActionKind,
    target: crate::RevisionPath,
    expected_attempt: EffectAttemptNumber,
}

impl CheckoutEffect {
    pub fn new(
        project: ProjectKey,
        epoch: ProjectEpoch,
        action: ActionKind,
        target: crate::RevisionPath,
        expected_attempt: EffectAttemptNumber,
    ) -> crate::Result<Self> {
        if target.path().project() != project.project() {
            return Err(invalid(
                "effect checkout target belongs to a different project",
            ));
        }
        validate_action_target(action, ActionTarget::Revision(target))?;
        if crate::workflow::action_spec(action)
            .is_none_or(|spec| spec.executor() != crate::ExecutorKind::ExternalEffect)
        {
            return Err(invalid("effect checkout action is not externally executed"));
        }
        Ok(Self {
            project,
            epoch,
            action,
            target,
            expected_attempt,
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
    pub const fn action(&self) -> ActionKind {
        self.action
    }

    #[must_use]
    pub const fn target(&self) -> crate::RevisionPath {
        self.target
    }

    #[must_use]
    pub const fn expected_attempt(&self) -> EffectAttemptNumber {
        self.expected_attempt
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CheckoutEffectWire {
    project: ProjectKey,
    epoch: ProjectEpoch,
    action: ActionKind,
    target: crate::RevisionPath,
    expected_attempt: EffectAttemptNumber,
}

impl<'de> Deserialize<'de> for CheckoutEffect {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = CheckoutEffectWire::deserialize(deserializer)?;
        Self::new(
            wire.project,
            wire.epoch,
            wire.action,
            wire.target,
            wire.expected_attempt,
        )
        .map_err(serde::de::Error::custom)
    }
}

/// Returns one exact external-effect outcome. The core observes and derives
/// its post-operation lifecycle basis.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct SubmitEffect {
    project: ProjectKey,
    epoch: ProjectEpoch,
    submission: EffectSubmission,
}

impl SubmitEffect {
    pub fn new(
        project: ProjectKey,
        epoch: ProjectEpoch,
        submission: EffectSubmission,
    ) -> crate::Result<Self> {
        if submission.outcome().checkout().target().path().project() != project.project() {
            return Err(invalid("effect submission belongs to a different project"));
        }
        Ok(Self {
            project,
            epoch,
            submission,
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
    pub const fn submission(&self) -> &EffectSubmission {
        &self.submission
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SubmitEffectWire {
    project: ProjectKey,
    epoch: ProjectEpoch,
    submission: EffectSubmission,
}

impl<'de> Deserialize<'de> for SubmitEffect {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = SubmitEffectWire::deserialize(deserializer)?;
        Self::new(wire.project, wire.epoch, wire.submission).map_err(serde::de::Error::custom)
    }
}

/// Binds one exact blocking finding to its authorized resolution paths.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ResolveFinding {
    project: ProjectKey,
    epoch: ProjectEpoch,
    resolution: FindingResolution,
}

impl ResolveFinding {
    pub fn new(
        project: ProjectKey,
        epoch: ProjectEpoch,
        resolution: FindingResolution,
    ) -> crate::Result<Self> {
        if resolution.finding().review().revision().path().project() != project.project()
            || resolution
                .targets()
                .iter()
                .any(|target| target.path().project() != project.project())
        {
            return Err(invalid("finding resolution crosses project boundaries"));
        }
        Ok(Self {
            project,
            epoch,
            resolution,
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
    pub const fn resolution(&self) -> &FindingResolution {
        &self.resolution
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ResolveFindingWire {
    project: ProjectKey,
    epoch: ProjectEpoch,
    resolution: FindingResolution,
}

impl<'de> Deserialize<'de> for ResolveFinding {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = ResolveFindingWire::deserialize(deserializer)?;
        Self::new(wire.project, wire.epoch, wire.resolution).map_err(serde::de::Error::custom)
    }
}

/// Exact workspace-epoch precondition frozen into a repository preview.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub enum WorkspaceGuard {
    /// The workspace has no persisted mutation epoch yet.
    Absent,
    /// The workspace must still have this exact epoch.
    Exact(WorkspaceEpoch),
}

impl WorkspaceGuard {
    /// Returns the epoch produced by one successful guarded mutation.
    pub(crate) fn result_epoch(self) -> crate::Result<WorkspaceEpoch> {
        match self {
            Self::Absent => Ok(WorkspaceEpoch::INITIAL),
            Self::Exact(epoch) => epoch
                .checked_next()
                .ok_or_else(|| resource_limit("workspace mutation epoch is exhausted")),
        }
    }
}

/// Reads one current workspace-local repository attachment.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RepositoryQuery {
    repository: RepositoryKey,
}

impl RepositoryQuery {
    #[must_use]
    pub const fn new(repository: RepositoryKey) -> Self {
        Self { repository }
    }

    #[must_use]
    pub const fn repository(&self) -> &RepositoryKey {
        &self.repository
    }
}

/// Observes a proposed first attachment, adoption, or reattachment without
/// mutating repository authority.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct RepositoryPreviewQuery {
    repository: RepositoryKey,
    worktree: PathBuf,
}

impl RepositoryPreviewQuery {
    pub fn new(repository: RepositoryKey, worktree: PathBuf) -> crate::Result<Self> {
        validate_worktree_argument(&worktree)?;
        Ok(Self {
            repository,
            worktree,
        })
    }

    #[must_use]
    pub const fn repository(&self) -> &RepositoryKey {
        &self.repository
    }

    #[must_use]
    pub fn worktree(&self) -> &Path {
        &self.worktree
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RepositoryPreviewQueryWire {
    repository: RepositoryKey,
    worktree: PathBuf,
}

impl<'de> Deserialize<'de> for RepositoryPreviewQuery {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = RepositoryPreviewQueryWire::deserialize(deserializer)?;
        Self::new(wire.repository, wire.worktree).map_err(serde::de::Error::custom)
    }
}

/// One live lifecycle owner which intersects a proposed repository change.
#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RepositoryBlockingOwner {
    project: ProjectKey,
    owner: crate::LiveLifecycleOwner,
}

impl RepositoryBlockingOwner {
    #[must_use]
    pub const fn new(project: ProjectKey, owner: crate::LiveLifecycleOwner) -> Self {
        Self { project, owner }
    }

    #[must_use]
    pub const fn project(&self) -> &ProjectKey {
        &self.project
    }

    #[must_use]
    pub const fn owner(&self) -> crate::LiveLifecycleOwner {
        self.owner
    }
}

/// Compact logical preview of a repository change.
///
/// Exact Git observations remain owner-private transient evidence. A preview
/// therefore must be confirmed through the same live owner, which reobserves
/// the requested worktree before committing any authority change.
#[derive(Clone, Eq, PartialEq, Serialize)]
pub struct RepositoryChangePreview {
    repository: RepositoryKey,
    guard: WorkspaceGuard,
    previous_revision: Option<RepositoryRevision>,
    next_revision: RepositoryRevision,
    kind: RepositoryChangeKind,
    head: crate::RepositoryHeadIdentity,
    impact: RepositoryImpact,
    affected_projects: Box<[ProjectKey]>,
    blockers: Box<[RepositoryBlockingOwner]>,
}

impl fmt::Debug for RepositoryChangePreview {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RepositoryChangePreview")
            .field("repository", &self.repository)
            .field("guard", &self.guard)
            .field("previous_revision", &self.previous_revision)
            .field("next_revision", &self.next_revision)
            .field("kind", &self.kind)
            .field("impact", &self.impact)
            .field("affected_project_count", &self.affected_projects.len())
            .field("blocker_count", &self.blockers.len())
            .finish_non_exhaustive()
    }
}

/// Grouped normalized inputs for a repository preview.
pub(crate) struct RepositoryChangePreviewParts {
    pub repository: RepositoryKey,
    pub guard: WorkspaceGuard,
    pub previous_revision: Option<RepositoryRevision>,
    pub next_revision: RepositoryRevision,
    pub kind: RepositoryChangeKind,
    pub head: crate::RepositoryHeadIdentity,
    pub impact: RepositoryImpact,
    pub affected_projects: Vec<ProjectKey>,
    pub blockers: Vec<RepositoryBlockingOwner>,
}

impl RepositoryChangePreview {
    pub(crate) fn new(parts: RepositoryChangePreviewParts) -> crate::Result<Self> {
        let RepositoryChangePreviewParts {
            repository,
            guard,
            previous_revision,
            next_revision,
            kind,
            head,
            impact,
            affected_projects,
            blockers,
        } = parts;
        let expected_next = previous_revision
            .map_or(
                Some(RepositoryRevision::INITIAL),
                RepositoryRevision::checked_next,
            )
            .ok_or_else(|| resource_limit("repository revision is exhausted"))?;
        if next_revision != expected_next {
            return Err(invalid(
                "repository preview does not consume the exact next revision",
            ));
        }
        let valid_shape = matches!(
            (previous_revision, kind, &impact),
            (
                None,
                RepositoryChangeKind::Attach,
                RepositoryImpact::EntireRepository
            ) | (
                Some(_),
                RepositoryChangeKind::Adopt,
                RepositoryImpact::Paths(_) | RepositoryImpact::EntireRepository
            ) | (
                Some(_),
                RepositoryChangeKind::Reattach,
                RepositoryImpact::None | RepositoryImpact::EntireRepository
            )
        );
        if !valid_shape {
            return Err(invalid(
                "repository preview kind, predecessor, and impact contradict one another",
            ));
        }
        if affected_projects.windows(2).any(|pair| pair[0] >= pair[1])
            || affected_projects
                .iter()
                .any(|project| project.workspace() != repository.workspace())
            || blockers.windows(2).any(|pair| pair[0] >= pair[1])
            || blockers.iter().any(|blocker| {
                let owner_project = match blocker.owner() {
                    crate::LiveLifecycleOwner::Role(attempt) => attempt.revision().path().project(),
                    crate::LiveLifecycleOwner::Effect(checkout) => {
                        checkout.target().path().project()
                    }
                };
                blocker.project().workspace() != repository.workspace()
                    || blocker.project().project() != owner_project
                    || (!matches!(impact, RepositoryImpact::None)
                        && affected_projects.binary_search(blocker.project()).is_err())
            })
        {
            return Err(invalid(
                "repository preview projects and blockers must be canonical and workspace-local",
            ));
        }
        Ok(Self {
            repository,
            guard,
            previous_revision,
            next_revision,
            kind,
            head,
            impact,
            affected_projects: affected_projects.into_boxed_slice(),
            blockers: blockers.into_boxed_slice(),
        })
    }

    #[must_use]
    pub const fn repository(&self) -> &RepositoryKey {
        &self.repository
    }

    #[must_use]
    pub const fn guard(&self) -> WorkspaceGuard {
        self.guard
    }

    #[must_use]
    pub const fn previous_revision(&self) -> Option<RepositoryRevision> {
        self.previous_revision
    }

    #[must_use]
    pub const fn next_revision(&self) -> RepositoryRevision {
        self.next_revision
    }

    #[must_use]
    pub const fn kind(&self) -> RepositoryChangeKind {
        self.kind
    }

    #[must_use]
    pub const fn head(&self) -> &crate::RepositoryHeadIdentity {
        &self.head
    }

    #[must_use]
    pub const fn impact(&self) -> &RepositoryImpact {
        &self.impact
    }

    #[must_use]
    pub fn affected_projects(&self) -> &[ProjectKey] {
        &self.affected_projects
    }

    #[must_use]
    pub fn blockers(&self) -> &[RepositoryBlockingOwner] {
        &self.blockers
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RepositoryChangePreviewWire {
    repository: RepositoryKey,
    guard: WorkspaceGuard,
    previous_revision: Option<RepositoryRevision>,
    next_revision: RepositoryRevision,
    kind: RepositoryChangeKind,
    head: crate::RepositoryHeadIdentity,
    impact: RepositoryImpact,
    affected_projects: Vec<ProjectKey>,
    blockers: Vec<RepositoryBlockingOwner>,
}

impl<'de> Deserialize<'de> for RepositoryChangePreview {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = RepositoryChangePreviewWire::deserialize(deserializer)?;
        Self::new(RepositoryChangePreviewParts {
            repository: wire.repository,
            guard: wire.guard,
            previous_revision: wire.previous_revision,
            next_revision: wire.next_revision,
            kind: wire.kind,
            head: wire.head,
            impact: wire.impact,
            affected_projects: wire.affected_projects,
            blockers: wire.blockers,
        })
        .map_err(serde::de::Error::custom)
    }
}

/// Confirms exactly one previously observed repository change.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ConfirmRepository {
    preview: RepositoryChangePreview,
    worktree: PathBuf,
}

impl ConfirmRepository {
    pub fn new(preview: RepositoryChangePreview, worktree: PathBuf) -> crate::Result<Self> {
        validate_worktree_argument(&worktree)?;
        Ok(Self { preview, worktree })
    }

    #[must_use]
    pub const fn preview(&self) -> &RepositoryChangePreview {
        &self.preview
    }

    #[must_use]
    pub fn worktree(&self) -> &Path {
        &self.worktree
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfirmRepositoryWire {
    preview: RepositoryChangePreview,
    worktree: PathBuf,
}

impl<'de> Deserialize<'de> for ConfirmRepository {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = ConfirmRepositoryWire::deserialize(deserializer)?;
        Self::new(wire.preview, wire.worktree).map_err(serde::de::Error::custom)
    }
}

/// Reads one repository-explicit live file reference at an exact logical basis.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RepositoryFileReferenceQuery {
    repository: RepositoryKey,
    revision: RepositoryRevision,
    path: RepoPath,
    symlink_policy: SymlinkPolicy,
}

impl RepositoryFileReferenceQuery {
    #[must_use]
    pub const fn new(
        repository: RepositoryKey,
        revision: RepositoryRevision,
        path: RepoPath,
        symlink_policy: SymlinkPolicy,
    ) -> Self {
        Self {
            repository,
            revision,
            path,
            symlink_policy,
        }
    }

    #[must_use]
    pub const fn repository(&self) -> &RepositoryKey {
        &self.repository
    }

    #[must_use]
    pub const fn revision(&self) -> RepositoryRevision {
        self.revision
    }

    #[must_use]
    pub const fn path(&self) -> &RepoPath {
        &self.path
    }

    #[must_use]
    pub const fn symlink_policy(&self) -> SymlinkPolicy {
        self.symlink_policy
    }
}

/// Reads one immutable blob from the current exact logical repository basis.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RepositoryBlobQuery {
    repository: RepositoryKey,
    revision: RepositoryRevision,
    path: RepoPath,
    requirement: BlobRequirement,
}

impl RepositoryBlobQuery {
    #[must_use]
    pub const fn new(
        repository: RepositoryKey,
        revision: RepositoryRevision,
        path: RepoPath,
        requirement: BlobRequirement,
    ) -> Self {
        Self {
            repository,
            revision,
            path,
            requirement,
        }
    }

    #[must_use]
    pub const fn repository(&self) -> &RepositoryKey {
        &self.repository
    }

    #[must_use]
    pub const fn revision(&self) -> RepositoryRevision {
        self.revision
    }

    #[must_use]
    pub const fn path(&self) -> &RepoPath {
        &self.path
    }

    #[must_use]
    pub const fn requirement(&self) -> BlobRequirement {
        self.requirement
    }
}

fn validate_worktree_argument(path: &Path) -> crate::Result<()> {
    if !path.is_absolute() || path.to_str().is_none() {
        return Err(invalid(
            "repository worktree argument must be an absolute UTF-8 path",
        ));
    }
    Ok(())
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
    ConfirmRepository(ConfirmRepository),
    CreateProjectDraft(CreateProjectDraft),
    StartDraft(StartDraft),
    ReplaceDraft(ReplaceDraft),
    RebaseDraft(RebaseDraft),
    AbandonDraft(AbandonDraft),
    MoveDraftSubtree(MoveDraftSubtree),
    PublishDraft(PublishDraft),
    EstablishLifecycleBasis(EstablishLifecycleBasis),
    CheckoutRole(CheckoutRole),
    SubmitRole(SubmitRole),
    CheckoutEffect(CheckoutEffect),
    SubmitEffect(Box<SubmitEffect>),
    ResolveFinding(ResolveFinding),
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

/// Closed read-only interface serialized with mutations.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    deny_unknown_fields,
    tag = "query",
    content = "request",
    rename_all = "snake_case"
)]
pub enum Query {
    Repository(RepositoryQuery),
    RepositoryPreview(RepositoryPreviewQuery),
    RepositoryFileReference(RepositoryFileReferenceQuery),
    RepositoryBlob(RepositoryBlobQuery),
    Project(ProjectQuery),
    Draft(ProjectQuery),
    PlanningReviewPackage(PlanningReviewPackageQuery),
    ConfirmationPreview(ConfirmationPreviewQuery),
    PublishedClause(PublishedClauseQuery),
    AcceptedPlanning(AcceptedPlanningQuery),
    Lifecycle(LifecycleQuery),
    ActionAuthority(ActionAuthorityQuery),
    RoleAttempt(RoleAttemptQuery),
    Effect(EffectQuery),
    FindingResolution(FindingResolutionQuery),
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
            || !revision_graph_is_acyclic(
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
        if !lineage_is_contextually_valid(&lineage, project.project(), Some(accepted.get())) {
            return Err(invalid(
                "accepted lineage must be canonical, current, project-local, and acyclic",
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

/// Exact result of the one-time lifecycle-basis establishment.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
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
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EffectCheckedOut {
    epoch: ProjectEpoch,
    assignment: crate::EffectAssignment,
}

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
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EffectSubmitted {
    epoch: ProjectEpoch,
    submission: EffectSubmission,
    basis_after: BasisObservation,
}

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

/// Successful result of one authoritative command.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    deny_unknown_fields,
    tag = "result",
    content = "value",
    rename_all = "snake_case"
)]
pub enum CommandResult {
    RepositoryConfirmed(RepositoryConfirmed),
    DraftCurrent(DraftCurrent),
    DraftAbandoned(DraftAbandoned),
    CandidatePublished(CandidatePublished),
    CandidateConfirmed(CandidateConfirmed),
    CandidateAbandoned(CandidateAbandoned),
    LifecycleBasisEstablished(LifecycleBasisEstablished),
    RoleCheckedOut(RoleCheckedOut),
    RoleSubmitted(RoleSubmitted),
    EffectCheckedOut(EffectCheckedOut),
    EffectSubmitted(Box<EffectSubmitted>),
    FindingResolved(FindingResolved),
    DraftProjectDeleted,
    ArchiveChanged(ArchiveChanged),
}

/// Current normalized lifecycle records plus derived action authority.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct LifecycleSnapshot {
    project: ProjectKey,
    epoch: ProjectEpoch,
    projection: crate::LifecycleProjection,
    authorities: Box<[crate::ActionAuthority]>,
    live_owners: Box<[crate::LiveLifecycleOwner]>,
}

impl LifecycleSnapshot {
    pub(crate) fn new(
        project: ProjectKey,
        epoch: ProjectEpoch,
        projection: crate::LifecycleProjection,
        authorities: impl Into<Box<[crate::ActionAuthority]>>,
        live_owners: impl Into<Box<[crate::LiveLifecycleOwner]>>,
    ) -> crate::Result<Self> {
        let authorities = authorities.into();
        let live_owners = live_owners.into();
        if projection.project() != project.project()
            || authorities
                .iter()
                .any(|authority| authority.target().project() != project.project())
            || authorities
                .windows(2)
                .any(|pair| pair[0].canonical_sort_key() >= pair[1].canonical_sort_key())
            || live_owners.windows(2).any(|pair| pair[0] >= pair[1])
            || live_owners.iter().any(|owner| match owner {
                crate::LiveLifecycleOwner::Role(attempt) => {
                    attempt.revision().path().project() != project.project()
                }
                crate::LiveLifecycleOwner::Effect(checkout) => {
                    checkout.target().path().project() != project.project()
                }
            })
        {
            return Err(invalid(
                "lifecycle snapshot must be canonical and project-local",
            ));
        }
        Ok(Self {
            project,
            epoch,
            projection,
            authorities,
            live_owners,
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
    pub const fn projection(&self) -> &crate::LifecycleProjection {
        &self.projection
    }

    #[must_use]
    pub fn authorities(&self) -> &[crate::ActionAuthority] {
        &self.authorities
    }

    #[must_use]
    pub fn live_owners(&self) -> &[crate::LiveLifecycleOwner] {
        &self.live_owners
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LifecycleSnapshotWire {
    project: ProjectKey,
    epoch: ProjectEpoch,
    projection: crate::LifecycleProjection,
    authorities: Box<[crate::ActionAuthority]>,
    live_owners: Box<[crate::LiveLifecycleOwner]>,
}

impl<'de> Deserialize<'de> for LifecycleSnapshot {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = LifecycleSnapshotWire::deserialize(deserializer)?;
        Self::new(
            wire.project,
            wire.epoch,
            wire.projection,
            wire.authorities,
            wire.live_owners,
        )
        .map_err(serde::de::Error::custom)
    }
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
    Repository(RepositoryAttachment),
    RepositoryPreview(RepositoryChangePreview),
    RepositoryFileReference(RepositoryFileReference),
    RepositoryBlob(RepositoryBlobEvidence),
    Project(ProjectSnapshot),
    Draft(crate::ProjectDraft),
    PlanningReviewPackage(Box<PlanningReviewPackage>),
    ConfirmationPreview(ConfirmationPreview),
    PublishedClause(PublishedClause),
    AcceptedPlanning(AcceptedPlanning),
    Lifecycle(LifecycleSnapshot),
    ActionAuthority(crate::ActionAuthority),
    RoleAttempt(Box<crate::RoleAttemptRecord>),
    Effect(Box<crate::EffectRecord>),
    FindingResolution(crate::FindingResolution),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        CyclePath, DocumentSection, DraftEntity, Heading, InitiativePath, MarkdownBody, PathCode,
        PathVersion, PlanningDocument, PlanningPath, ProjectPath, RevisionPath, SequencePath,
        TaskPath, WorkspaceName,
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
        assert_ne!(
            WorkspaceGuard::Absent,
            WorkspaceGuard::Exact(WorkspaceEpoch::INITIAL)
        );
    }

    #[test]
    fn repository_preview_requires_an_absolute_utf8_worktree() {
        let repository = RepositoryKey::new(
            WorkspaceName::new("workspace").expect("workspace"),
            crate::RepositoryName::new("source").expect("repository"),
        );
        assert!(
            RepositoryPreviewQuery::new(repository.clone(), PathBuf::from("relative")).is_err()
        );
        let absolute = std::env::current_dir().expect("current directory");
        assert!(RepositoryPreviewQuery::new(repository, absolute).is_ok());
    }

    #[test]
    fn confirmation_request_keeps_exact_project_scope() {
        let project_key = project();
        let request = ConfirmCandidate::new(
            project_key.clone(),
            ProjectEpoch::INITIAL,
            CandidateReference::new(project_key.project(), ProjectRevision::INITIAL),
        )
        .expect("valid confirmation request");
        assert_eq!(request.project(), &project_key);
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
    fn lifecycle_inputs_cannot_author_initial_finalization_or_post_basis() {
        let project_key = project();
        let initial = crate::LifecycleBasisAuthority::new(
            crate::CheckPolicyBasis::new("checks-v1").expect("check policy"),
            crate::ToolchainBasis::new("toolchain-v1").expect("toolchain"),
            crate::ConfigurationBasis::new("configuration-v1").expect("configuration"),
            crate::SourceBasis::empty(),
            Some(crate::SourceBasis::empty()),
        );
        assert!(
            EstablishLifecycleBasis::new(
                project_key.clone(),
                ProjectEpoch::INITIAL,
                initial.clone(),
            )
            .is_err()
        );
        assert!(
            serde_json::from_value::<EstablishLifecycleBasis>(serde_json::json!({
                "project": project_key,
                "epoch": ProjectEpoch::INITIAL,
                "basis": initial,
            }))
            .is_err()
        );

        let attempt = "P01/I01/S01/C01/T01/V01/W01"
            .parse::<crate::RoleAttemptPath>()
            .expect("attempt");
        let request = SubmitRole::new(
            project(),
            ProjectEpoch::INITIAL,
            crate::RoleSubmission::returned(attempt, crate::ReturnReason::Returned),
        )
        .expect("submission request");
        let mut wire = serde_json::to_value(request).expect("submission wire");
        wire.as_object_mut().expect("request object").insert(
            "basis_after".to_owned(),
            serde_json::json!({"unknown": null}),
        );
        assert!(serde_json::from_value::<SubmitRole>(wire).is_err());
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

        let project_revision =
            crate::RevisionPath::new(project.project().into(), crate::PathVersion::INITIAL);
        assert!(
            CheckoutRole::new(
                project.clone(),
                ProjectEpoch::INITIAL,
                ActionKind::TaskImplementation,
                ActionTarget::Revision(project_revision),
                AttemptNumber::INITIAL,
            )
            .is_err()
        );
        let valid = CheckoutRole::new(
            project,
            ProjectEpoch::INITIAL,
            ActionKind::ProjectReview,
            ActionTarget::Revision(project_revision),
            AttemptNumber::INITIAL,
        )
        .expect("valid project-review checkout");
        let mut wire = serde_json::to_value(valid).expect("checkout wire");
        wire["action"] = serde_json::json!("task_implementation");
        assert!(serde_json::from_value::<CheckoutRole>(wire).is_err());
    }

    #[test]
    fn accepted_planning_rejects_cyclic_or_future_relations_on_construction_and_wire() {
        let key = project();
        let project = key.project();
        let initiative = InitiativePath::new(project, PathCode::new(1).expect("initiative"));
        let sequence = SequencePath::new(initiative, PathCode::new(1).expect("sequence"));
        let cycle = CyclePath::new(sequence, PathCode::new(1).expect("cycle"));
        let first = RevisionPath::new(
            TaskPath::new(cycle, PathCode::new(1).expect("task")).into(),
            PathVersion::INITIAL,
        );
        let second = RevisionPath::new(
            TaskPath::new(cycle, PathCode::new(2).expect("task")).into(),
            PathVersion::INITIAL,
        );
        let mut revisions = [
            RevisionPath::new(PlanningPath::Project(project), PathVersion::INITIAL),
            RevisionPath::new(initiative.into(), PathVersion::INITIAL),
            RevisionPath::new(sequence.into(), PathVersion::INITIAL),
            RevisionPath::new(cycle.into(), PathVersion::INITIAL),
            first,
            second,
        ];
        revisions.sort_by_key(|revision| revision.path());
        let document = PlanningDocument::new(
            Heading::new("Entity").expect("heading"),
            vec![DocumentSection::new(
                Heading::new("Scope").expect("heading"),
                MarkdownBody::new("Immutable planning evidence.").expect("body"),
                Vec::new(),
            )],
            &crate::CoreLimits::default(),
        )
        .expect("document");
        let content = |dependencies: Vec<crate::Dependency>, lineage: Vec<crate::Lineage>| {
            AcceptedPlanningContent {
                selection: revisions
                    .iter()
                    .map(|revision| (revision.path(), *revision))
                    .collect(),
                documents: revisions
                    .iter()
                    .map(|revision| (*revision, document.clone()))
                    .collect(),
                dependencies,
                references: crate::NamedReferenceSet::new(Vec::new()).expect("references"),
                lineage,
            }
        };

        let mut cyclic_dependencies = vec![
            crate::Dependency::new(first, second).expect("forward dependency"),
            crate::Dependency::new(second, first).expect("reverse dependency"),
        ];
        cyclic_dependencies.sort();
        assert!(
            AcceptedPlanning::new(
                key.clone(),
                ProjectEpoch::INITIAL,
                ProjectRevision::INITIAL,
                content(cyclic_dependencies, Vec::new()),
                &crate::CoreLimits::default(),
            )
            .is_err()
        );

        let mut cyclic_lineage = vec![
            crate::Lineage::new(
                crate::LineageKind::Remediates,
                first,
                second,
                ProjectRevision::INITIAL,
            )
            .expect("forward lineage"),
            crate::Lineage::new(
                crate::LineageKind::Remediates,
                second,
                first,
                ProjectRevision::INITIAL,
            )
            .expect("reverse lineage"),
        ];
        cyclic_lineage.sort();
        assert!(
            AcceptedPlanning::new(
                key.clone(),
                ProjectEpoch::INITIAL,
                ProjectRevision::INITIAL,
                content(Vec::new(), cyclic_lineage),
                &crate::CoreLimits::default(),
            )
            .is_err()
        );

        let current_lineage = crate::Lineage::new(
            crate::LineageKind::Remediates,
            first,
            second,
            ProjectRevision::INITIAL,
        )
        .expect("current lineage");
        let accepted = AcceptedPlanning::new(
            key,
            ProjectEpoch::INITIAL,
            ProjectRevision::INITIAL,
            content(Vec::new(), vec![current_lineage]),
            &crate::CoreLimits::default(),
        )
        .expect("valid accepted planning");
        let mut wire = serde_json::to_value(accepted).expect("accepted planning wire");
        wire["lineage"][0]["established_in"] = serde_json::json!(2);
        assert!(serde_json::from_value::<AcceptedPlanning>(wire).is_err());
    }
}
