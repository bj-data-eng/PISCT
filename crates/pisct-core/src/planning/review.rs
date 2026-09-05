use super::*;

/// The exact immutable changes frozen by one candidate publication.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CandidateDelta {
    pub(in crate::planning) added: Box<[RevisionPath]>,
    pub(in crate::planning) revised: Box<[RevisionPath]>,
    pub(in crate::planning) removed: Box<[RevisionPath]>,
    pub(in crate::planning) affected: Box<[PlanningPath]>,
}

impl CandidateDelta {
    #[must_use]
    pub fn added(&self) -> &[RevisionPath] {
        &self.added
    }

    #[must_use]
    pub fn revised(&self) -> &[RevisionPath] {
        &self.revised
    }

    #[must_use]
    pub fn removed(&self) -> &[RevisionPath] {
        &self.removed
    }

    #[must_use]
    pub fn affected(&self) -> &[PlanningPath] {
        &self.affected
    }
}

/// One named reference expanded with the exact immutable section content.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpandedReference {
    pub(in crate::planning) name: ReferenceName,
    pub(in crate::planning) target: RevisionLocator,
    pub(in crate::planning) heading: Heading,
    pub(in crate::planning) body: MarkdownBody,
}

impl ExpandedReference {
    #[must_use]
    pub const fn name(&self) -> &ReferenceName {
        &self.name
    }

    #[must_use]
    pub const fn target(&self) -> &RevisionLocator {
        &self.target
    }

    #[must_use]
    pub const fn heading(&self) -> &Heading {
        &self.heading
    }

    #[must_use]
    pub const fn body(&self) -> &MarkdownBody {
        &self.body
    }
}

/// Bounded, self-contained evidence supplied to a planning reviewer.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlanningReviewPackage {
    pub(in crate::planning) candidate: CandidateReference,
    pub(in crate::planning) basis: Option<ProjectRevision>,
    pub(in crate::planning) delta: CandidateDelta,
    pub(in crate::planning) before_documents: Box<[(RevisionPath, PlanningDocument)]>,
    pub(in crate::planning) documents: Box<[(RevisionPath, PlanningDocument)]>,
    pub(in crate::planning) before_git_scopes: Box<[(RevisionPath, Box<[GitScope]>)]>,
    pub(in crate::planning) git_scopes: Box<[(RevisionPath, Box<[GitScope]>)]>,
    pub(in crate::planning) before_dependencies: Box<[crate::model::Dependency]>,
    pub(in crate::planning) dependencies: Box<[crate::model::Dependency]>,
    pub(in crate::planning) before_lineage: Box<[Lineage]>,
    pub(in crate::planning) lineage: Box<[Lineage]>,
    pub(in crate::planning) before_references: Box<[ExpandedReference]>,
    pub(in crate::planning) references: Box<[ExpandedReference]>,
    pub(in crate::planning) before_source_basis: SourceBasis,
    pub(in crate::planning) source_basis: SourceBasis,
    pub(in crate::planning) active_conflicts: Box<[LivePlanningOwner]>,
}

impl PlanningReviewPackage {
    #[must_use]
    pub const fn candidate(&self) -> CandidateReference {
        self.candidate
    }

    #[must_use]
    pub const fn basis(&self) -> Option<ProjectRevision> {
        self.basis
    }

    #[must_use]
    pub const fn delta(&self) -> &CandidateDelta {
        &self.delta
    }

    /// Prior immutable documents required to understand revisions/removals.
    #[must_use]
    pub fn before_documents(&self) -> &[(RevisionPath, PlanningDocument)] {
        &self.before_documents
    }

    #[must_use]
    pub fn documents(&self) -> &[(RevisionPath, PlanningDocument)] {
        &self.documents
    }

    #[must_use]
    pub fn before_git_scopes(&self) -> &[(RevisionPath, Box<[GitScope]>)] {
        &self.before_git_scopes
    }

    #[must_use]
    pub fn git_scopes(&self) -> &[(RevisionPath, Box<[GitScope]>)] {
        &self.git_scopes
    }

    #[must_use]
    pub fn dependencies(&self) -> &[crate::model::Dependency] {
        &self.dependencies
    }

    #[must_use]
    pub fn before_dependencies(&self) -> &[crate::model::Dependency] {
        &self.before_dependencies
    }

    #[must_use]
    pub fn lineage(&self) -> &[Lineage] {
        &self.lineage
    }

    #[must_use]
    pub fn before_lineage(&self) -> &[Lineage] {
        &self.before_lineage
    }

    #[must_use]
    pub fn references(&self) -> &[ExpandedReference] {
        &self.references
    }

    #[must_use]
    pub fn before_references(&self) -> &[ExpandedReference] {
        &self.before_references
    }

    /// Current repository authority for scopes retained from accepted planning.
    #[must_use]
    pub const fn before_source_basis(&self) -> &SourceBasis {
        &self.before_source_basis
    }

    /// Current repository authority for the candidate's authored scopes.
    #[must_use]
    pub const fn source_basis(&self) -> &SourceBasis {
        &self.source_basis
    }

    /// Exact affected live owners observed when this candidate was frozen.
    #[must_use]
    pub fn active_conflicts(&self) -> &[LivePlanningOwner] {
        &self.active_conflicts
    }
}

/// Minimal immutable evidence from a planning-review attempt. The review is
/// evidence only; an accepted verdict does not promote the candidate.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlanningReviewEvidence {
    pub(in crate::planning) candidate: CandidateReference,
    pub(in crate::planning) decision: ReviewDecision,
}

impl PlanningReviewEvidence {
    /// Binds a complete typed reviewer decision to one exact candidate.
    pub fn new(candidate: CandidateReference, decision: ReviewDecision) -> Result<Self> {
        let attempted = decision.attempt();
        if attempted.role() != RoleKind::Reviewer
            || attempted.revision().path() != PlanningPath::Project(candidate.project())
            || attempted.revision().version().get() != candidate.revision().get()
        {
            return Err(invalid(
                "planning review evidence requires a reviewer R attempt on the exact candidate project revision",
            ));
        }
        Ok(Self {
            candidate,
            decision,
        })
    }

    #[must_use]
    pub const fn candidate(&self) -> CandidateReference {
        self.candidate
    }

    #[must_use]
    pub const fn decision(&self) -> &ReviewDecision {
        &self.decision
    }

    #[must_use]
    pub const fn verdict(&self) -> ReviewVerdict {
        self.decision.verdict()
    }
}

/// One provider-neutral execution that blocks promotion of affected planning.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub struct LivePlanningOwner {
    execution: crate::ExecutionReference,
    revision: RevisionPath,
}

impl LivePlanningOwner {
    pub(crate) fn new(
        execution: crate::ExecutionReference,
        revision: RevisionPath,
    ) -> Result<Self> {
        if execution.project().project() != revision.path().project() {
            return Err(invalid("live planning owner crosses project boundaries"));
        }
        Ok(Self {
            execution,
            revision,
        })
    }

    #[must_use]
    pub const fn execution(&self) -> &crate::ExecutionReference {
        &self.execution
    }

    #[must_use]
    pub const fn revision(&self) -> RevisionPath {
        self.revision
    }
}

impl<'de> Deserialize<'de> for LivePlanningOwner {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Wire {
            execution: crate::ExecutionReference,
            revision: RevisionPath,
        }

        let wire = Wire::deserialize(deserializer)?;
        Self::new(wire.execution, wire.revision).map_err(serde::de::Error::custom)
    }
}

/// Exact confirmation preview. It contains no whole-context digest; promotion
/// rechecks the candidate identity, accepted basis, and current live owners.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConfirmationPreview {
    pub(in crate::planning) candidate: CandidateReference,
    pub(in crate::planning) basis: Option<ProjectRevision>,
    pub(in crate::planning) affected: Box<[PlanningPath]>,
    pub(in crate::planning) blockers: Box<[LivePlanningOwner]>,
}

impl ConfirmationPreview {
    #[must_use]
    pub const fn candidate(&self) -> CandidateReference {
        self.candidate
    }

    #[must_use]
    pub const fn basis(&self) -> Option<ProjectRevision> {
        self.basis
    }

    #[must_use]
    pub fn affected(&self) -> &[PlanningPath] {
        &self.affected
    }

    #[must_use]
    pub fn blockers(&self) -> &[LivePlanningOwner] {
        &self.blockers
    }

    #[must_use]
    pub fn is_ready(&self) -> bool {
        self.blockers.is_empty()
    }
}
