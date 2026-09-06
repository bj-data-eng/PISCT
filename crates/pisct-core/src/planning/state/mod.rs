//! The sole mutable planning authority and its transition partitions.

use super::*;

mod candidate_transitions;
mod draft_transitions;
mod recovery;
mod retry;
pub(in crate::planning) mod validation;

/// Proof that a draft-only project can be semantically removed by its owner.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProjectDeletion {
    project: ProjectPath,
    draft_revision: DraftRevision,
}

impl ProjectDeletion {
    #[must_use]
    pub const fn project(self) -> ProjectPath {
        self.project
    }

    #[must_use]
    pub const fn draft_revision(self) -> DraftRevision {
        self.draft_revision
    }
}

/// Pure authoritative planning state for one project.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectPlanning {
    pub(in crate::planning) project: ProjectPath,
    pub(in crate::planning) limits: CoreLimits,
    pub(in crate::planning) accepted_revision: Option<ProjectRevision>,
    pub(in crate::planning) accepted: BTreeMap<PlanningPath, RevisionPath>,
    pub(in crate::planning) accepted_dependencies: BTreeSet<crate::model::Dependency>,
    pub(in crate::planning) accepted_references: NamedReferenceSet,
    pub(in crate::planning) lineage: BTreeSet<Lineage>,
    pub(in crate::planning) documents: BTreeMap<RevisionPath, PlanningDocument>,
    pub(in crate::planning) last_project_revision: Option<ProjectRevision>,
    pub(in crate::planning) last_draft_revision: Option<DraftRevision>,
    pub(in crate::planning) last_path_versions: BTreeMap<PlanningPath, PathVersion>,
    pub(in crate::planning) draft: Option<ProjectDraft>,
    pub(in crate::planning) draft_history: Vec<DraftHistory>,
    pub(in crate::planning) candidate: Option<PlanningCandidate>,
    pub(in crate::planning) history: Vec<CandidateHistory>,
    pub(in crate::planning) locked_prefixes: BTreeSet<PlanningPath>,
    pub(in crate::planning) archived: bool,
    pub(in crate::planning) ever_published: bool,
    pub(in crate::planning) purge_baseline: Option<Box<PlanningPurgeBaseline>>,
}

/// Normalized planning components exchanged with the persistence projection.
/// This is an in-memory authority seam, not a persisted aggregate document.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct PlanningProjection {
    pub(in crate::planning) project: ProjectPath,
    pub(in crate::planning) accepted_revision: Option<ProjectRevision>,
    pub(in crate::planning) accepted: BTreeMap<PlanningPath, RevisionPath>,
    pub(in crate::planning) accepted_dependencies: BTreeSet<crate::model::Dependency>,
    pub(in crate::planning) accepted_references: NamedReferenceSet,
    pub(in crate::planning) lineage: BTreeSet<Lineage>,
    pub(in crate::planning) documents: BTreeMap<RevisionPath, PlanningDocument>,
    pub(in crate::planning) draft: Option<ProjectDraft>,
    pub(in crate::planning) draft_history: Vec<DraftHistory>,
    pub(in crate::planning) candidate: Option<PlanningCandidate>,
    pub(in crate::planning) candidate_history: Vec<CandidateHistory>,
    pub(in crate::planning) locked_prefixes: BTreeSet<PlanningPath>,
    pub(in crate::planning) archived: bool,
    pub(in crate::planning) purge_baseline: Option<Box<PlanningPurgeBaseline>>,
}

/// Grouped normalized input for rebuilding one planning projection without a
/// wide positional constructor.
pub(crate) struct PlanningProjectionParts {
    pub(crate) project: ProjectPath,
    pub(crate) accepted_revision: Option<ProjectRevision>,
    pub(crate) accepted: BTreeMap<PlanningPath, RevisionPath>,
    pub(crate) accepted_dependencies: BTreeSet<crate::model::Dependency>,
    pub(crate) accepted_references: NamedReferenceSet,
    pub(crate) lineage: BTreeSet<Lineage>,
    pub(crate) documents: BTreeMap<RevisionPath, PlanningDocument>,
    pub(crate) draft: Option<ProjectDraft>,
    pub(crate) draft_history: Vec<DraftHistory>,
    pub(crate) candidate: Option<PlanningCandidate>,
    pub(crate) candidate_history: Vec<CandidateHistory>,
    pub(crate) locked_prefixes: BTreeSet<PlanningPath>,
    pub(crate) archived: bool,
    pub(crate) purge_baseline: Option<Box<PlanningPurgeBaseline>>,
}

impl PlanningProjection {
    pub(crate) fn new(parts: PlanningProjectionParts) -> Self {
        let PlanningProjectionParts {
            project,
            accepted_revision,
            accepted,
            accepted_dependencies,
            accepted_references,
            lineage,
            documents,
            draft,
            draft_history,
            candidate,
            candidate_history,
            locked_prefixes,
            archived,
            purge_baseline,
        } = parts;
        Self {
            project,
            accepted_revision,
            accepted,
            accepted_dependencies,
            accepted_references,
            lineage,
            documents,
            draft,
            draft_history,
            candidate,
            candidate_history,
            locked_prefixes,
            archived,
            purge_baseline,
        }
    }

    pub(crate) const fn accepted_revision(&self) -> Option<ProjectRevision> {
        self.accepted_revision
    }

    pub(crate) fn accepted(&self) -> &BTreeMap<PlanningPath, RevisionPath> {
        &self.accepted
    }

    pub(crate) fn accepted_dependencies(&self) -> &BTreeSet<crate::model::Dependency> {
        &self.accepted_dependencies
    }

    pub(crate) const fn accepted_references(&self) -> &NamedReferenceSet {
        &self.accepted_references
    }

    pub(crate) fn lineage(&self) -> &BTreeSet<Lineage> {
        &self.lineage
    }

    pub(crate) fn documents(&self) -> &BTreeMap<RevisionPath, PlanningDocument> {
        &self.documents
    }

    pub(crate) const fn draft(&self) -> Option<&ProjectDraft> {
        self.draft.as_ref()
    }

    pub(crate) fn draft_history(&self) -> &[DraftHistory] {
        &self.draft_history
    }

    pub(crate) const fn candidate(&self) -> Option<&PlanningCandidate> {
        self.candidate.as_ref()
    }

    pub(crate) fn candidate_history(&self) -> &[CandidateHistory] {
        &self.candidate_history
    }

    pub(crate) const fn is_archived(&self) -> bool {
        self.archived
    }

    pub(crate) fn purge_baseline(&self) -> Option<&PlanningPurgeBaseline> {
        self.purge_baseline.as_deref()
    }
}

impl ProjectPlanning {
    /// Starts a draft-only project. No P/I/S/C/T version is consumed until
    /// publication succeeds.
    pub fn new(project: ProjectPath, initial: DraftPlan, limits: CoreLimits) -> Result<Self> {
        if initial.project != project {
            return Err(invalid("initial draft belongs to a different project"));
        }
        initial.validate(&limits)?;
        Ok(Self {
            project,
            limits,
            accepted_revision: None,
            accepted: BTreeMap::new(),
            accepted_dependencies: BTreeSet::new(),
            accepted_references: empty_references()?,
            lineage: BTreeSet::new(),
            documents: BTreeMap::new(),
            last_project_revision: None,
            last_draft_revision: Some(DraftRevision::INITIAL),
            last_path_versions: BTreeMap::new(),
            draft: Some(ProjectDraft {
                base: None,
                revision: DraftRevision::INITIAL,
                plan: initial,
            }),
            draft_history: Vec::new(),
            candidate: None,
            history: Vec::new(),
            locked_prefixes: BTreeSet::new(),
            archived: false,
            ever_published: false,
            purge_baseline: None,
        })
    }

    #[must_use]
    pub const fn project(&self) -> ProjectPath {
        self.project
    }

    #[must_use]
    pub const fn limits(&self) -> &CoreLimits {
        &self.limits
    }

    pub(crate) fn purge_checkpoints(
        &self,
    ) -> impl Iterator<Item = (ProjectRevision, DraftRevision, &SourceBasis)> {
        self.purge_baseline.iter().flat_map(|baseline| {
            baseline
                .replay_roots()
                .iter()
                .chain(std::iter::once(baseline.as_ref()))
                .filter_map(|checkpoint| {
                    Some((
                        checkpoint.last_project_revision()?,
                        checkpoint.last_draft_revision()?,
                        checkpoint.source_basis()?,
                    ))
                })
        })
    }

    pub(crate) fn purge_baseline(&self) -> Option<&PlanningPurgeBaseline> {
        self.purge_baseline.as_deref()
    }

    #[must_use]
    pub const fn accepted_revision(&self) -> Option<ProjectRevision> {
        self.accepted_revision
    }

    #[must_use]
    pub const fn draft(&self) -> Option<&ProjectDraft> {
        self.draft.as_ref()
    }

    #[must_use]
    pub fn draft_history(&self) -> &[DraftHistory] {
        &self.draft_history
    }

    #[must_use]
    pub const fn candidate(&self) -> Option<&PlanningCandidate> {
        self.candidate.as_ref()
    }

    #[must_use]
    pub fn history(&self) -> &[CandidateHistory] {
        &self.history
    }

    #[must_use]
    pub const fn is_archived(&self) -> bool {
        self.archived
    }

    #[must_use]
    pub fn accepted_selection(
        &self,
    ) -> impl ExactSizeIterator<Item = (PlanningPath, RevisionPath)> + '_ {
        self.accepted
            .iter()
            .map(|(path, revision)| (*path, *revision))
    }

    /// Every authored scope that can affect current accepted or candidate
    /// planning. Duplicate scopes across the before/candidate snapshots are
    /// harmless here; each snapshot is independently canonical.
    pub(crate) fn git_scopes(&self) -> impl Iterator<Item = &GitScope> {
        self.accepted_git_scopes_map()
            .into_iter()
            .flat_map(|scopes| scopes.values().flat_map(|values| values.iter()))
            .chain(
                self.candidate
                    .iter()
                    .flat_map(PlanningCandidate::git_scopes),
            )
    }

    pub(crate) fn draft_git_scopes(&self) -> impl Iterator<Item = &GitScope> {
        self.draft.iter().flat_map(|draft| draft.plan.git_scopes())
    }

    pub(crate) fn accepted_git_scopes_for(&self, path: PlanningPath) -> Option<&[GitScope]> {
        self.accepted_git_scopes_map()?
            .get(&path)
            .map(AsRef::as_ref)
    }

    pub(crate) fn accepted_git_scope_allocations(
        &self,
    ) -> impl Iterator<Item = (PlanningPath, &[GitScope])> {
        self.accepted_git_scopes_map()
            .into_iter()
            .flat_map(|scopes| scopes.iter().map(|(path, scopes)| (*path, scopes.as_ref())))
    }

    pub(crate) fn accepted_source_basis(&self) -> Option<&SourceBasis> {
        self.accepted_candidate()
            .map(PlanningCandidate::source_basis)
            .or_else(|| {
                self.purge_baseline
                    .as_deref()
                    .and_then(PlanningPurgeBaseline::source_basis)
            })
    }

    /// Immutable source selections which were promoted by an accepted
    /// planning confirmation. Lifecycle basis-history replay uses these as
    /// the only non-owner provenance for a source-plane transition.
    pub(crate) fn confirmed_source_bases(
        &self,
    ) -> impl Iterator<Item = (CandidateReference, &SourceBasis)> {
        self.purge_baseline
            .iter()
            .flat_map(|baseline| {
                baseline
                    .confirmed_source_bases()
                    .iter()
                    .map(|(candidate, source)| (*candidate, source))
            })
            .chain(
                self.history
                    .iter()
                    .filter(|entry| self.is_post_purge_candidate(entry.reference()))
                    .filter(|entry| entry.disposition() == CandidateDisposition::Confirmed)
                    .map(|entry| (entry.reference(), entry.candidate().source_basis())),
            )
    }

    /// Every immutable planning source basis retained in current candidate or
    /// candidate history. Duplicates are intentional: cross-projection reload
    /// validates each stored authority-bearing field, not only the currently
    /// selected snapshot.
    pub(crate) fn persisted_source_bases(&self) -> Vec<&SourceBasis> {
        let mut values = self
            .purge_baseline
            .iter()
            .flat_map(|baseline| {
                baseline
                    .confirmed_source_bases()
                    .iter()
                    .map(|(_, source)| source)
            })
            .collect::<Vec<_>>();
        values.extend(
            self.candidate
                .iter()
                .chain(self.history.iter().map(CandidateHistory::candidate))
                .flat_map(|candidate| {
                    [
                        candidate.before_source_basis(),
                        candidate.source_basis(),
                        candidate.review_package().before_source_basis(),
                        candidate.review_package().source_basis(),
                    ]
                }),
        );
        values
    }

    pub(in crate::planning) fn accepted_candidate(&self) -> Option<&PlanningCandidate> {
        self.history
            .iter()
            .rev()
            .find(|entry| {
                self.is_post_purge_candidate(entry.reference())
                    && entry.disposition() == CandidateDisposition::Confirmed
            })
            .map(CandidateHistory::candidate)
    }

    pub(in crate::planning) fn is_post_purge_candidate(
        &self,
        candidate: CandidateReference,
    ) -> bool {
        self.purge_baseline.as_ref().is_none_or(|baseline| {
            baseline
                .last_project_revision()
                .is_none_or(|cutoff| candidate.revision() > cutoff)
        })
    }

    pub(in crate::planning) fn is_post_purge_draft(&self, revision: DraftRevision) -> bool {
        self.purge_baseline.as_ref().is_none_or(|baseline| {
            baseline
                .last_draft_revision()
                .is_none_or(|cutoff| revision > cutoff)
        })
    }

    pub(in crate::planning) fn accepted_git_scopes_map(
        &self,
    ) -> Option<&BTreeMap<PlanningPath, Box<[GitScope]>>> {
        self.accepted_candidate()
            .map(|candidate| &candidate.git_scopes)
            .or_else(|| {
                self.purge_baseline
                    .as_deref()
                    .map(PlanningPurgeBaseline::git_scopes)
            })
    }

    /// Returns every immutable planning-document revision retained by this
    /// project, including revisions reachable only through historical drafts
    /// and candidates. Lifecycle reconstruction uses this as the closed
    /// authority for all persisted revision references.
    pub(crate) fn immutable_document_revisions(
        &self,
    ) -> impl ExactSizeIterator<Item = RevisionPath> + '_ {
        self.documents.keys().copied()
    }

    /// Returns the latest confirmed candidate generation whose affected scope
    /// overlaps each currently selected path.
    pub(crate) fn accepted_impact_generations(
        &self,
    ) -> Result<BTreeMap<PlanningPath, ProjectRevision>> {
        let mut generations = self
            .purge_baseline
            .iter()
            .flat_map(|baseline| baseline.impact_generations().iter().copied())
            .collect::<BTreeMap<_, _>>();
        let mut prior = self
            .purge_baseline
            .as_deref()
            .map(|baseline| SemanticSnapshot::from_purge_baseline(baseline, &self.documents))
            .transpose()?
            .unwrap_or_else(SemanticSnapshot::empty);
        let mut confirmed = self
            .history
            .iter()
            .filter(|entry| {
                self.is_post_purge_candidate(entry.reference())
                    && entry.disposition() == CandidateDisposition::Confirmed
            })
            .collect::<Vec<_>>();
        confirmed.sort_by_key(|entry| entry.reference().revision());
        for entry in confirmed {
            let generation = entry.reference().revision();
            let current = SemanticSnapshot::from_candidate(entry.candidate(), &self.documents)?;
            let affected = semantic_changes(self.project, &prior, &current);
            let selection = entry
                .candidate()
                .selection()
                .map(|(path, _)| path)
                .collect::<BTreeSet<_>>();
            generations.retain(|path, _| selection.contains(path));
            for path in selection {
                if affected.iter().any(|affected| {
                    path == *affected
                        || path.is_descendant_of(*affected)
                        || affected.is_descendant_of(path)
                }) {
                    generations.insert(path, generation);
                }
            }
            prior = current;
        }
        if generations.keys().copied().collect::<BTreeSet<_>>()
            != self.accepted.keys().copied().collect()
        {
            return Err(corrupt(
                "accepted planning lacks a complete per-path impact generation",
            ));
        }
        Ok(generations)
    }

    /// Returns the exact current candidate impact derived from its immutable
    /// accepted-basis and draft snapshots, rather than its frozen review
    /// presentation delta.
    pub(crate) fn candidate_semantic_impact(&self) -> Result<Option<BTreeSet<PlanningPath>>> {
        let before = SemanticSnapshot::from_accepted(self)?;
        self.candidate
            .as_ref()
            .map(|candidate| {
                let current = SemanticSnapshot::from_candidate(candidate, &self.documents)?;
                Ok(semantic_changes(self.project, &before, &current))
            })
            .transpose()
    }

    /// Returns every confirmed generation whose accepted review remains part
    /// of immutable planning authority.
    pub(crate) fn confirmed_planning_reviews(
        &self,
    ) -> Result<BTreeMap<ProjectRevision, RoleAttemptPath>> {
        let mut reviews = self
            .purge_baseline
            .iter()
            .flat_map(|baseline| {
                baseline
                    .replay_roots()
                    .iter()
                    .chain(std::iter::once(baseline.as_ref()))
            })
            .flat_map(|baseline| baseline.planning_reviews().iter().copied())
            .collect::<BTreeMap<_, _>>();
        for entry in self
            .history
            .iter()
            .filter(|entry| entry.disposition() == CandidateDisposition::Confirmed)
        {
            let generation = entry.reference().revision();
            let review = entry
                .candidate()
                .latest_review()
                .filter(|review| review.verdict() == ReviewVerdict::Accepted)
                .ok_or_else(|| corrupt("confirmed generation lacks an accepted review"))?;
            let attempt = review.decision().attempt();
            if reviews
                .insert(generation, attempt)
                .is_some_and(|existing| existing != attempt)
            {
                return Err(corrupt(
                    "confirmed generation has conflicting planning-review provenance",
                ));
            }
        }
        Ok(reviews)
    }

    /// Returns the exact accepted planning-review attempt for every confirmed
    /// candidate generation retained by current planning impact.
    #[cfg(test)]
    pub(crate) fn accepted_planning_reviews(
        &self,
    ) -> Result<BTreeMap<ProjectRevision, RoleAttemptPath>> {
        let required = self
            .accepted_impact_generations()?
            .into_values()
            .collect::<BTreeSet<_>>();
        let mut reviews = self.confirmed_planning_reviews()?;
        reviews.retain(|generation, _| required.contains(generation));
        if reviews.keys().copied().collect::<BTreeSet<_>>() != required {
            return Err(corrupt(
                "accepted planning impact lacks exact review provenance",
            ));
        }
        Ok(reviews)
    }

    pub(crate) fn planning_reviews_for(
        &self,
        required: &BTreeSet<ProjectRevision>,
    ) -> Result<BTreeMap<ProjectRevision, RoleAttemptPath>> {
        let mut reviews = self.confirmed_planning_reviews()?;
        reviews.retain(|generation, _| required.contains(generation));
        if reviews.keys().copied().collect::<BTreeSet<_>>() != *required {
            return Err(corrupt(
                "planning compatibility generation lacks exact accepted review provenance",
            ));
        }
        Ok(reviews)
    }

    #[must_use]
    pub fn accepted_dependencies(
        &self,
    ) -> impl ExactSizeIterator<Item = crate::model::Dependency> + '_ {
        self.accepted_dependencies.iter().copied()
    }

    #[must_use]
    pub const fn accepted_references(&self) -> &NamedReferenceSet {
        &self.accepted_references
    }

    #[must_use]
    pub fn lineage(&self) -> impl ExactSizeIterator<Item = Lineage> + '_ {
        self.lineage.iter().copied()
    }

    #[must_use]
    pub fn document(&self, revision: RevisionPath) -> Option<&PlanningDocument> {
        self.documents.get(&revision)
    }
}

pub(in crate::planning) fn validate_derived_locked_prefixes(
    project: ProjectPath,
    locked_prefixes: &BTreeSet<PlanningPath>,
) -> Result<()> {
    for path in locked_prefixes {
        if path.project() != project {
            return Err(invalid("derived identity lock crosses project boundaries"));
        }
        let mut parent = path.parent();
        while let Some(prefix) = parent {
            if !locked_prefixes.contains(&prefix) {
                return Err(invalid(
                    "derived identity locks require complete semantic-prefix closure",
                ));
            }
            parent = prefix.parent();
        }
    }
    Ok(())
}

pub(in crate::planning) fn same_frozen_candidate(
    left: &PlanningCandidate,
    right: &PlanningCandidate,
) -> bool {
    left.reference == right.reference
        && left.basis == right.basis
        && left.source_draft_revision == right.source_draft_revision
        && left.selection == right.selection
        && left.git_scopes == right.git_scopes
        && left.before_source_basis == right.before_source_basis
        && left.source_basis == right.source_basis
        && left.dependencies == right.dependencies
        && left.references == right.references
        && left.lineage == right.lineage
        && left.delta == right.delta
        && left.package == right.package
}
