use super::*;

/// One immutable, published, not-yet-confirmed project candidate.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlanningCandidate {
    pub(in crate::planning) reference: CandidateReference,
    pub(in crate::planning) basis: Option<ProjectRevision>,
    pub(in crate::planning) source_draft_revision: DraftRevision,
    pub(in crate::planning) selection: BTreeMap<PlanningPath, RevisionPath>,
    pub(in crate::planning) git_scopes: BTreeMap<PlanningPath, Box<[GitScope]>>,
    pub(in crate::planning) before_source_basis: SourceBasis,
    pub(in crate::planning) source_basis: SourceBasis,
    pub(in crate::planning) dependencies: BTreeSet<crate::model::Dependency>,
    pub(in crate::planning) references: NamedReferenceSet,
    pub(in crate::planning) lineage: BTreeSet<Lineage>,
    pub(in crate::planning) delta: CandidateDelta,
    pub(in crate::planning) package: PlanningReviewPackage,
    pub(in crate::planning) reviews: Vec<PlanningReviewEvidence>,
}

impl PlanningCandidate {
    #[must_use]
    pub const fn reference(&self) -> CandidateReference {
        self.reference
    }

    #[must_use]
    pub const fn basis(&self) -> Option<ProjectRevision> {
        self.basis
    }

    #[must_use]
    pub const fn source_draft_revision(&self) -> DraftRevision {
        self.source_draft_revision
    }

    #[must_use]
    pub fn selection(&self) -> impl ExactSizeIterator<Item = (PlanningPath, RevisionPath)> + '_ {
        self.selection
            .iter()
            .map(|(path, revision)| (*path, *revision))
    }

    #[must_use]
    pub fn git_scopes_for(&self, path: PlanningPath) -> Option<&[GitScope]> {
        self.git_scopes.get(&path).map(AsRef::as_ref)
    }

    pub fn git_scopes(&self) -> impl Iterator<Item = &GitScope> {
        self.git_scopes.values().flat_map(|scopes| scopes.iter())
    }

    #[must_use]
    pub const fn source_basis(&self) -> &SourceBasis {
        &self.source_basis
    }

    pub(crate) const fn before_source_basis(&self) -> &SourceBasis {
        &self.before_source_basis
    }

    #[must_use]
    pub fn dependencies(&self) -> impl ExactSizeIterator<Item = crate::model::Dependency> + '_ {
        self.dependencies.iter().copied()
    }

    #[must_use]
    pub const fn references(&self) -> &NamedReferenceSet {
        &self.references
    }

    #[must_use]
    pub fn lineage(&self) -> impl ExactSizeIterator<Item = Lineage> + '_ {
        self.lineage.iter().copied()
    }

    #[must_use]
    pub const fn delta(&self) -> &CandidateDelta {
        &self.delta
    }

    #[must_use]
    pub const fn review_package(&self) -> &PlanningReviewPackage {
        &self.package
    }

    #[must_use]
    pub fn reviews(&self) -> &[PlanningReviewEvidence] {
        &self.reviews
    }

    #[must_use]
    pub fn latest_review(&self) -> Option<&PlanningReviewEvidence> {
        self.reviews.last()
    }

    pub(crate) fn with_reviews(mut self, reviews: Vec<PlanningReviewEvidence>) -> Result<Self> {
        self.reviews = reviews;
        validate_candidate_reviews(&self)?;
        Ok(self)
    }
}

/// Why a published candidate left the current-candidate slot.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CandidateDisposition {
    Confirmed,
    Abandoned,
    Superseded(CandidateSupersession),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CandidateSupersession {
    pub(in crate::planning) by: CandidateReference,
}

impl CandidateDisposition {
    #[must_use]
    pub const fn superseded(by: CandidateReference) -> Self {
        Self::Superseded(CandidateSupersession { by })
    }
}

impl CandidateSupersession {
    #[must_use]
    pub const fn by(self) -> CandidateReference {
        self.by
    }
}

/// One immutable candidate-history entry.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CandidateHistory {
    pub(in crate::planning) candidate: PlanningCandidate,
    pub(in crate::planning) disposition: CandidateDisposition,
}

impl CandidateHistory {
    pub(crate) const fn new(
        candidate: PlanningCandidate,
        disposition: CandidateDisposition,
    ) -> Self {
        Self {
            candidate,
            disposition,
        }
    }

    #[must_use]
    pub const fn reference(&self) -> CandidateReference {
        self.candidate.reference
    }

    /// Borrows the complete immutable candidate, including its review
    /// evidence and frozen review package.
    #[must_use]
    pub const fn candidate(&self) -> &PlanningCandidate {
        &self.candidate
    }

    #[must_use]
    pub const fn disposition(&self) -> CandidateDisposition {
        self.disposition
    }
}
