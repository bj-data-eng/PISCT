//! Pure project-planning transitions.
//!
//! This module owns no database, repository, or rule-engine handles.  It turns
//! validated planning inputs into immutable candidate and accepted snapshots;
//! the core actor persists the resulting authoritative values atomically.

use std::collections::{BTreeMap, BTreeSet};

use pisct_state_machine::Value;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

use crate::{
    document::{
        DocumentError, Heading, MarkdownBody, NamedReference, NamedReferenceSet, PlanningDocument,
        ReferenceName,
    },
    error::{CoreError, ErrorKind, Phase, Result},
    limits::CoreLimits,
    model::{
        CandidateReference, DraftRevision, EffectCheckout, Lineage, LineageKind, ProjectRevision,
        ReviewDecision, ReviewVerdict, RoleKind, lineage_is_contextually_valid,
        revision_graph_is_acyclic,
    },
    path::{
        ClauseNumber, EntityKind, PathVersion, PlanningPath, ProjectPath, RevisionLocator,
        RevisionPath, RoleAttemptPath,
    },
    repository::{GitScope, SourceBasis, normalize_scopes},
};

/// One complete authored document at a manually selected P/I/S/C/T path.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DraftEntity {
    path: PlanningPath,
    document: PlanningDocument,
    git_scopes: Box<[GitScope]>,
}

impl DraftEntity {
    /// Binds an authored document to its manually chosen path.
    #[must_use]
    pub fn new(path: PlanningPath, document: PlanningDocument) -> Self {
        Self {
            path,
            document,
            git_scopes: Box::new([]),
        }
    }

    /// Binds a document to canonical, non-overlapping authored Git scopes.
    pub fn scoped(
        path: PlanningPath,
        document: PlanningDocument,
        git_scopes: Vec<GitScope>,
    ) -> Result<Self> {
        Ok(Self {
            path,
            document,
            git_scopes: normalize_scopes(git_scopes)?,
        })
    }

    #[must_use]
    pub const fn path(&self) -> PlanningPath {
        self.path
    }

    #[must_use]
    pub const fn document(&self) -> &PlanningDocument {
        &self.document
    }

    #[must_use]
    pub fn git_scopes(&self) -> &[GitScope] {
        &self.git_scopes
    }
}

/// One unversioned predecessor edge in a mutable planning draft.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct DraftDependency {
    predecessor: PlanningPath,
    dependent: PlanningPath,
}

impl DraftDependency {
    /// Constructs a task edge within one cycle or a cycle edge within one
    /// sequence.
    pub fn new(predecessor: PlanningPath, dependent: PlanningPath) -> Result<Self> {
        let same_boundary = match (predecessor, dependent) {
            (PlanningPath::Task(left), PlanningPath::Task(right)) => left.cycle() == right.cycle(),
            (PlanningPath::Cycle(left), PlanningPath::Cycle(right)) => {
                left.sequence() == right.sequence()
            }
            _ => false,
        };
        if !same_boundary || predecessor == dependent {
            return Err(invalid(
                "draft dependencies must connect distinct tasks in one cycle or cycles in one sequence",
            ));
        }
        Ok(Self {
            predecessor,
            dependent,
        })
    }

    #[must_use]
    pub const fn predecessor(self) -> PlanningPath {
        self.predecessor
    }

    #[must_use]
    pub const fn dependent(self) -> PlanningPath {
        self.dependent
    }
}

/// One authored reference that is resolved to an immutable locator only when
/// its draft is published.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DraftReference {
    name: ReferenceName,
    target: PlanningPath,
    clause: ClauseNumber,
}

impl DraftReference {
    #[must_use]
    pub const fn new(name: ReferenceName, target: PlanningPath, clause: ClauseNumber) -> Self {
        Self {
            name,
            target,
            clause,
        }
    }

    #[must_use]
    pub const fn name(&self) -> &ReferenceName {
        &self.name
    }

    #[must_use]
    pub const fn target(&self) -> PlanningPath {
        self.target
    }

    #[must_use]
    pub const fn clause(&self) -> &ClauseNumber {
        &self.clause
    }
}

/// One project-local lineage intention resolved against accepted and candidate
/// path revisions during publication.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct DraftLineage {
    kind: LineageKind,
    source: PlanningPath,
    target: PlanningPath,
}

impl DraftLineage {
    pub fn new(kind: LineageKind, source: PlanningPath, target: PlanningPath) -> Result<Self> {
        if source.project() != target.project() {
            return Err(invalid("draft lineage cannot cross project boundaries"));
        }
        match kind {
            LineageKind::Supersedes | LineageKind::Reopens if source != target => {
                return Err(invalid(
                    "supersedes and reopens identify two versions of one path",
                ));
            }
            LineageKind::SplitFrom | LineageKind::MergedFrom
                if source == target || source.kind() != target.kind() =>
            {
                return Err(invalid(
                    "split and merge lineage require distinct paths of the same kind",
                ));
            }
            LineageKind::Supersedes
            | LineageKind::Reopens
            | LineageKind::Remediates
            | LineageKind::SplitFrom
            | LineageKind::MergedFrom => {}
        }
        Ok(Self {
            kind,
            source,
            target,
        })
    }

    #[must_use]
    pub const fn kind(self) -> LineageKind {
        self.kind
    }

    #[must_use]
    pub const fn source(self) -> PlanningPath {
        self.source
    }

    #[must_use]
    pub const fn target(self) -> PlanningPath {
        self.target
    }
}

/// One complete mutable project selection before immutable versions are
/// allocated.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DraftPlan {
    project: ProjectPath,
    entities: BTreeMap<PlanningPath, PlanningDocument>,
    git_scopes: BTreeMap<PlanningPath, Box<[GitScope]>>,
    dependencies: BTreeSet<DraftDependency>,
    references: Box<[DraftReference]>,
    lineage: BTreeSet<DraftLineage>,
}

impl DraftPlan {
    /// Constructs a complete normalized planning snapshot. Inputs must already
    /// be in canonical path/name order so wire decoders cannot silently repair
    /// duplicate or reordered authority.
    pub fn new(
        project: ProjectPath,
        entities: Vec<DraftEntity>,
        dependencies: Vec<DraftDependency>,
        references: Vec<DraftReference>,
        lineage: Vec<DraftLineage>,
        limits: &CoreLimits,
    ) -> Result<Self> {
        if entities
            .windows(2)
            .any(|pair| pair[0].path() >= pair[1].path())
        {
            return Err(invalid(
                "draft entities must be strictly path-sorted and unique",
            ));
        }
        if dependencies.windows(2).any(|pair| pair[0] >= pair[1]) {
            return Err(invalid(
                "draft dependencies must be strictly sorted and unique",
            ));
        }
        if references
            .windows(2)
            .any(|pair| pair[0].name() >= pair[1].name())
        {
            return Err(invalid(
                "draft references must be strictly name-sorted and unique",
            ));
        }
        if lineage.windows(2).any(|pair| pair[0] >= pair[1]) {
            return Err(invalid("draft lineage must be strictly sorted and unique"));
        }

        let mut documents = BTreeMap::new();
        let mut git_scopes = BTreeMap::new();
        for entity in entities {
            documents.insert(entity.path, entity.document);
            git_scopes.insert(entity.path, entity.git_scopes);
        }
        let plan = Self {
            project,
            entities: documents,
            git_scopes,
            dependencies: dependencies.into_iter().collect(),
            references: references.into_boxed_slice(),
            lineage: lineage.into_iter().collect(),
        };
        plan.validate(limits)?;
        Ok(plan)
    }

    #[must_use]
    pub const fn project(&self) -> ProjectPath {
        self.project
    }

    #[must_use]
    pub fn entities(&self) -> impl ExactSizeIterator<Item = (PlanningPath, &PlanningDocument)> {
        self.entities
            .iter()
            .map(|(path, document)| (*path, document))
    }

    /// Returns the authored scopes for one exact draft path.
    #[must_use]
    pub fn git_scopes_for(&self, path: PlanningPath) -> Option<&[GitScope]> {
        self.git_scopes.get(&path).map(AsRef::as_ref)
    }

    /// Returns every project-wide authored scope in canonical path/scope order.
    pub fn git_scopes(&self) -> impl Iterator<Item = &GitScope> {
        self.git_scopes.values().flat_map(|scopes| scopes.iter())
    }

    #[must_use]
    pub fn dependencies(&self) -> impl ExactSizeIterator<Item = DraftDependency> + '_ {
        self.dependencies.iter().copied()
    }

    #[must_use]
    pub fn references(&self) -> &[DraftReference] {
        &self.references
    }

    #[must_use]
    pub fn lineage(&self) -> impl ExactSizeIterator<Item = DraftLineage> + '_ {
        self.lineage.iter().copied()
    }

    fn validate(&self, limits: &CoreLimits) -> Result<()> {
        if self.entities.len() > limits.max_selected_entities_per_project() {
            return Err(resource_limit("selected entity limit exceeded"));
        }
        if !self.entities.contains_key(&self.project.into()) {
            return Err(invalid("a draft must contain its project document"));
        }
        for (path, document) in &self.entities {
            if path.project() != self.project {
                return Err(invalid("a draft cannot cross project boundaries"));
            }
            document
                .validate(limits)
                .map_err(|error| document_error("invalid draft document", error))?;
            if let Some(parent) = path.parent()
                && !self.entities.contains_key(&parent)
            {
                return Err(invalid("every selected path must have its selected parent"));
            }
        }
        if self.git_scopes.keys().copied().collect::<BTreeSet<_>>()
            != self.entities.keys().copied().collect()
        {
            return Err(invalid(
                "draft Git-scope entries must exactly cover authored planning paths",
            ));
        }
        validate_project_scope_partition(self.git_scopes())?;
        let mut per_dependent = BTreeMap::<PlanningPath, usize>::new();
        let mut per_local_graph = BTreeMap::<PlanningPath, usize>::new();
        for dependency in &self.dependencies {
            if !self.entities.contains_key(&dependency.predecessor)
                || !self.entities.contains_key(&dependency.dependent)
            {
                return Err(invalid("draft dependencies must target selected paths"));
            }
            let count = per_dependent.entry(dependency.dependent).or_default();
            *count += 1;
            if *count > limits.max_dependencies_per_entity() {
                return Err(resource_limit("per-entity dependency limit exceeded"));
            }
            let boundary = dependency
                .dependent
                .parent()
                .ok_or_else(|| corrupt("dependency target has no local graph boundary"))?;
            let edge_count = per_local_graph.entry(boundary).or_default();
            *edge_count += 1;
            if *edge_count > limits.max_sequence_edges() {
                return Err(resource_limit("local dependency edge limit exceeded"));
            }
        }
        validate_dependency_dag(&self.dependencies)?;
        for reference in &self.references {
            let document = self
                .entities
                .get(&reference.target)
                .ok_or_else(|| invalid("draft reference targets an unselected path"))?;
            if document.section(&reference.clause).is_none() {
                return Err(invalid("draft reference targets an unknown clause"));
            }
        }
        for edge in &self.lineage {
            if edge.source.project() != self.project || edge.target.project() != self.project {
                return Err(invalid("draft lineage cannot cross project boundaries"));
            }
        }
        Ok(())
    }
}

/// A stale-guarded mutable project draft.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectDraft {
    base: Option<ProjectRevision>,
    revision: DraftRevision,
    plan: DraftPlan,
}

/// Why one immutable draft revision left the mutable slot.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DraftDisposition {
    Replaced(DraftReplacement),
    Consumed(DraftConsumption),
    Abandoned,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DraftReplacement {
    next: DraftRevision,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DraftConsumption {
    candidate: CandidateReference,
}

impl DraftDisposition {
    #[must_use]
    pub const fn replaced(next: DraftRevision) -> Self {
        Self::Replaced(DraftReplacement { next })
    }

    #[must_use]
    pub const fn consumed(candidate: CandidateReference) -> Self {
        Self::Consumed(DraftConsumption { candidate })
    }
}

impl DraftReplacement {
    #[must_use]
    pub const fn next(self) -> DraftRevision {
        self.next
    }
}

impl DraftConsumption {
    #[must_use]
    pub const fn candidate(self) -> CandidateReference {
        self.candidate
    }
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "disposition", rename_all = "snake_case", deny_unknown_fields)]
enum DraftDispositionWire {
    Replaced { next: DraftRevision },
    Consumed { candidate: CandidateReference },
    Abandoned,
}

impl Serialize for DraftDisposition {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match *self {
            Self::Replaced(value) => DraftDispositionWire::Replaced { next: value.next },
            Self::Consumed(value) => DraftDispositionWire::Consumed {
                candidate: value.candidate,
            },
            Self::Abandoned => DraftDispositionWire::Abandoned,
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for DraftDisposition {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        Ok(match DraftDispositionWire::deserialize(deserializer)? {
            DraftDispositionWire::Replaced { next } => Self::replaced(next),
            DraftDispositionWire::Consumed { candidate } => Self::consumed(candidate),
            DraftDispositionWire::Abandoned => Self::Abandoned,
        })
    }
}

/// One retained immutable draft revision for retry and recovery.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DraftHistory {
    draft: ProjectDraft,
    disposition: DraftDisposition,
}

impl DraftHistory {
    pub(crate) const fn new(draft: ProjectDraft, disposition: DraftDisposition) -> Self {
        Self { draft, disposition }
    }

    #[must_use]
    pub const fn draft(&self) -> &ProjectDraft {
        &self.draft
    }

    #[must_use]
    pub const fn disposition(&self) -> DraftDisposition {
        self.disposition
    }
}

impl ProjectDraft {
    pub(crate) const fn from_parts(
        base: Option<ProjectRevision>,
        revision: DraftRevision,
        plan: DraftPlan,
    ) -> Self {
        Self {
            base,
            revision,
            plan,
        }
    }

    #[must_use]
    pub const fn base(&self) -> Option<ProjectRevision> {
        self.base
    }

    #[must_use]
    pub const fn revision(&self) -> DraftRevision {
        self.revision
    }

    #[must_use]
    pub const fn plan(&self) -> &DraftPlan {
        &self.plan
    }
}

/// The exact immutable changes frozen by one candidate publication.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CandidateDelta {
    added: Box<[RevisionPath]>,
    revised: Box<[RevisionPath]>,
    removed: Box<[RevisionPath]>,
    affected: Box<[PlanningPath]>,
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
    name: ReferenceName,
    target: RevisionLocator,
    heading: Heading,
    body: MarkdownBody,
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
    candidate: CandidateReference,
    basis: Option<ProjectRevision>,
    delta: CandidateDelta,
    before_documents: Box<[(RevisionPath, PlanningDocument)]>,
    documents: Box<[(RevisionPath, PlanningDocument)]>,
    before_git_scopes: Box<[(RevisionPath, Box<[GitScope]>)]>,
    git_scopes: Box<[(RevisionPath, Box<[GitScope]>)]>,
    before_dependencies: Box<[crate::model::Dependency]>,
    dependencies: Box<[crate::model::Dependency]>,
    before_lineage: Box<[Lineage]>,
    lineage: Box<[Lineage]>,
    before_references: Box<[ExpandedReference]>,
    references: Box<[ExpandedReference]>,
    before_source_basis: SourceBasis,
    source_basis: SourceBasis,
    active_conflicts: Box<[LivePlanningOwner]>,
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
    candidate: CandidateReference,
    decision: ReviewDecision,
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

/// One immutable, published, not-yet-confirmed project candidate.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlanningCandidate {
    reference: CandidateReference,
    basis: Option<ProjectRevision>,
    source_draft_revision: DraftRevision,
    selection: BTreeMap<PlanningPath, RevisionPath>,
    git_scopes: BTreeMap<PlanningPath, Box<[GitScope]>>,
    before_source_basis: SourceBasis,
    source_basis: SourceBasis,
    dependencies: BTreeSet<crate::model::Dependency>,
    references: NamedReferenceSet,
    lineage: BTreeSet<Lineage>,
    delta: CandidateDelta,
    package: PlanningReviewPackage,
    reviews: Vec<PlanningReviewEvidence>,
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
    by: CandidateReference,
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
    candidate: PlanningCandidate,
    disposition: CandidateDisposition,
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

/// Class of live authority that can block promotion of affected planning.
/// One exact live attempt or effect supplied by the owning lifecycle layer.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveOwnerKind {
    RoleAttempt,
    ExternalEffect,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(tag = "owner", content = "identity", rename_all = "snake_case")]
pub enum LivePlanningOwner {
    RoleAttempt(RoleAttemptPath),
    ExternalEffect(EffectCheckout),
}

impl LivePlanningOwner {
    #[must_use]
    pub const fn role(attempt: RoleAttemptPath) -> Self {
        Self::RoleAttempt(attempt)
    }

    #[must_use]
    pub const fn effect(checkout: EffectCheckout) -> Self {
        Self::ExternalEffect(checkout)
    }

    #[must_use]
    pub const fn revision(self) -> RevisionPath {
        match self {
            Self::RoleAttempt(attempt) => attempt.revision(),
            Self::ExternalEffect(checkout) => checkout.target(),
        }
    }

    #[must_use]
    pub const fn kind(self) -> LiveOwnerKind {
        match self {
            Self::RoleAttempt(_) => LiveOwnerKind::RoleAttempt,
            Self::ExternalEffect(_) => LiveOwnerKind::ExternalEffect,
        }
    }
}

/// Exact confirmation preview. It contains no whole-context digest; promotion
/// rechecks the candidate identity, accepted basis, and current live owners.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConfirmationPreview {
    candidate: CandidateReference,
    basis: Option<ProjectRevision>,
    affected: Box<[PlanningPath]>,
    blockers: Box<[LivePlanningOwner]>,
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
    project: ProjectPath,
    limits: CoreLimits,
    accepted_revision: Option<ProjectRevision>,
    accepted: BTreeMap<PlanningPath, RevisionPath>,
    accepted_dependencies: BTreeSet<crate::model::Dependency>,
    accepted_references: NamedReferenceSet,
    lineage: BTreeSet<Lineage>,
    documents: BTreeMap<RevisionPath, PlanningDocument>,
    last_project_revision: Option<ProjectRevision>,
    last_draft_revision: Option<DraftRevision>,
    last_path_versions: BTreeMap<PlanningPath, PathVersion>,
    draft: Option<ProjectDraft>,
    draft_history: Vec<DraftHistory>,
    candidate: Option<PlanningCandidate>,
    history: Vec<CandidateHistory>,
    locked_prefixes: BTreeSet<PlanningPath>,
    archived: bool,
    ever_published: bool,
}

/// Normalized planning components exchanged with the persistence projection.
/// This is an in-memory authority seam, not a persisted aggregate document.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct PlanningProjection {
    project: ProjectPath,
    accepted_revision: Option<ProjectRevision>,
    accepted: BTreeMap<PlanningPath, RevisionPath>,
    accepted_dependencies: BTreeSet<crate::model::Dependency>,
    accepted_references: NamedReferenceSet,
    lineage: BTreeSet<Lineage>,
    documents: BTreeMap<RevisionPath, PlanningDocument>,
    draft: Option<ProjectDraft>,
    draft_history: Vec<DraftHistory>,
    candidate: Option<PlanningCandidate>,
    candidate_history: Vec<CandidateHistory>,
    locked_prefixes: BTreeSet<PlanningPath>,
    archived: bool,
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
        self.accepted_candidate()
            .into_iter()
            .flat_map(PlanningCandidate::git_scopes)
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
        self.accepted_candidate()?.git_scopes_for(path)
    }

    pub(crate) fn accepted_git_scope_allocations(
        &self,
    ) -> impl Iterator<Item = (PlanningPath, &[GitScope])> {
        self.accepted_candidate().into_iter().flat_map(|candidate| {
            candidate
                .git_scopes
                .iter()
                .map(|(path, scopes)| (*path, scopes.as_ref()))
        })
    }

    pub(crate) fn accepted_source_basis(&self) -> Option<&SourceBasis> {
        self.accepted_candidate()
            .map(PlanningCandidate::source_basis)
    }

    /// Immutable source selections which were promoted by an accepted
    /// planning confirmation. Lifecycle basis-history replay uses these as
    /// the only non-owner provenance for a source-plane transition.
    pub(crate) fn confirmed_source_bases(
        &self,
    ) -> impl Iterator<Item = (CandidateReference, &SourceBasis)> {
        self.history
            .iter()
            .filter(|entry| entry.disposition() == CandidateDisposition::Confirmed)
            .map(|entry| (entry.reference(), entry.candidate().source_basis()))
    }

    /// Every immutable planning source basis retained in current candidate or
    /// candidate history. Duplicates are intentional: cross-projection reload
    /// validates each stored authority-bearing field, not only the currently
    /// selected snapshot.
    pub(crate) fn persisted_source_bases(&self) -> Vec<&SourceBasis> {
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
            })
            .collect()
    }

    fn accepted_candidate(&self) -> Option<&PlanningCandidate> {
        self.history
            .iter()
            .rev()
            .find(|entry| entry.disposition() == CandidateDisposition::Confirmed)
            .map(CandidateHistory::candidate)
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
        let mut generations = BTreeMap::new();
        let mut confirmed = self
            .history
            .iter()
            .filter(|entry| entry.disposition() == CandidateDisposition::Confirmed)
            .collect::<Vec<_>>();
        confirmed.sort_by_key(|entry| entry.reference().revision());
        for entry in confirmed {
            let generation = entry.reference().revision();
            let selection = entry
                .candidate()
                .selection()
                .map(|(path, _)| path)
                .collect::<BTreeSet<_>>();
            generations.retain(|path, _| selection.contains(path));
            for path in selection {
                if entry.candidate().delta().affected().iter().any(|affected| {
                    path == *affected
                        || path.is_descendant_of(*affected)
                        || affected.is_descendant_of(path)
                }) {
                    generations.insert(path, generation);
                }
            }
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

    /// Returns the exact accepted planning-review attempt for every confirmed
    /// candidate generation retained by current planning impact.
    pub(crate) fn accepted_planning_reviews(
        &self,
    ) -> Result<BTreeMap<ProjectRevision, RoleAttemptPath>> {
        let required = self
            .accepted_impact_generations()?
            .into_values()
            .collect::<BTreeSet<_>>();
        let mut reviews = BTreeMap::new();
        for entry in self
            .history
            .iter()
            .filter(|entry| entry.disposition() == CandidateDisposition::Confirmed)
        {
            let generation = entry.reference().revision();
            if !required.contains(&generation) {
                continue;
            }
            let review = entry
                .candidate()
                .latest_review()
                .filter(|review| review.verdict() == ReviewVerdict::Accepted)
                .ok_or_else(|| corrupt("confirmed impact generation lacks an accepted review"))?;
            reviews.insert(generation, review.decision().attempt());
        }
        if reviews.keys().copied().collect::<BTreeSet<_>>() != required {
            return Err(corrupt(
                "accepted planning impact lacks exact review provenance",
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

    pub(crate) fn retry_create(&self, initial: &DraftPlan) -> bool {
        self.accepted_revision.is_none()
            && self.candidate.is_none()
            && self.history.is_empty()
            && self.draft_history.is_empty()
            && self.draft.as_ref().is_some_and(|draft| {
                draft.base.is_none()
                    && draft.revision == DraftRevision::INITIAL
                    && draft.plan == *initial
            })
    }

    pub(crate) fn retry_start(
        &self,
        expected_accepted: Option<ProjectRevision>,
    ) -> Result<Option<DraftRevision>> {
        let expected_plan = match expected_accepted {
            Some(revision) => {
                let candidate = self
                    .history
                    .iter()
                    .find(|entry| {
                        entry.disposition == CandidateDisposition::Confirmed
                            && entry.reference().revision() == revision
                    })
                    .map(CandidateHistory::candidate)
                    .ok_or_else(|| corrupt("draft retry basis is not retained"))?;
                Some(self.candidate_as_draft(candidate)?)
            }
            None => None,
        };
        let replacement_targets = self
            .draft_history
            .iter()
            .filter_map(|entry| match entry.disposition {
                DraftDisposition::Replaced(replacement) => Some(replacement.next()),
                DraftDisposition::Consumed(_) | DraftDisposition::Abandoned => None,
            })
            .collect::<BTreeSet<_>>();
        let mut matches = self
            .draft
            .iter()
            .chain(self.draft_history.iter().map(DraftHistory::draft))
            .filter(|draft| {
                draft.revision != DraftRevision::INITIAL
                    && draft.base == expected_accepted
                    && !replacement_targets.contains(&draft.revision)
                    && expected_plan
                        .as_ref()
                        .is_none_or(|plan| draft.plan == *plan)
            })
            .map(ProjectDraft::revision);
        let result = matches.next();
        Ok(if matches.next().is_none() {
            result
        } else {
            None
        })
    }

    pub(crate) fn retry_replace(
        &self,
        expected: DraftRevision,
        replacement: &DraftPlan,
    ) -> Option<DraftRevision> {
        let entry = self
            .draft_history
            .iter()
            .find(|entry| entry.draft.revision == expected)?;
        let DraftDisposition::Replaced(transition) = entry.disposition else {
            return None;
        };
        let next = transition.next();
        self.draft_by_revision(next)
            .filter(|draft| draft.base == entry.draft.base && draft.plan == *replacement)
            .map(|_| next)
    }

    pub(crate) fn retry_rebase(
        &self,
        expected: DraftRevision,
        accepted: ProjectRevision,
        replacement: &DraftPlan,
    ) -> Option<DraftRevision> {
        let entry = self
            .draft_history
            .iter()
            .find(|entry| entry.draft.revision == expected)?;
        let DraftDisposition::Replaced(transition) = entry.disposition else {
            return None;
        };
        let next = transition.next();
        self.draft_by_revision(next)
            .filter(|draft| draft.base == Some(accepted) && draft.plan == *replacement)
            .map(|_| next)
    }

    pub(crate) fn retry_move(
        &self,
        expected: DraftRevision,
        source: PlanningPath,
        destination: PlanningPath,
    ) -> Option<DraftRevision> {
        let entry = self
            .draft_history
            .iter()
            .find(|entry| entry.draft.revision == expected)?;
        let DraftDisposition::Replaced(replacement) = entry.disposition else {
            return None;
        };
        let next = replacement.next();
        let expected_plan =
            move_subtree(&entry.draft.plan, source, destination, &self.limits).ok()?;
        self.draft_by_revision(next)
            .filter(|draft| draft.base == entry.draft.base && draft.plan == expected_plan)
            .map(|_| next)
    }

    pub(crate) fn retry_abandon_draft(&self, expected: DraftRevision) -> bool {
        self.draft_history.iter().any(|entry| {
            entry.draft.revision == expected && entry.disposition == DraftDisposition::Abandoned
        })
    }

    pub(crate) fn retry_publish(
        &self,
        expected_draft: DraftRevision,
        expected_accepted: Option<ProjectRevision>,
        supersedes: Option<CandidateReference>,
    ) -> Option<&PlanningCandidate> {
        self.candidate
            .iter()
            .chain(self.history.iter().map(CandidateHistory::candidate))
            .find(|candidate| {
                let recorded_supersession = self.history.iter().find_map(|entry| {
                    (entry.disposition == (CandidateDisposition::superseded(candidate.reference)))
                        .then_some(entry.reference())
                });
                candidate.source_draft_revision == expected_draft
                    && candidate.basis == expected_accepted
                    && recorded_supersession == supersedes
            })
    }

    pub(crate) fn retry_confirm(&self, reference: CandidateReference) -> Option<ProjectRevision> {
        self.history
            .iter()
            .find(|entry| {
                entry.reference() == reference
                    && entry.disposition == CandidateDisposition::Confirmed
            })
            .map(|entry| entry.reference().revision())
    }

    pub(crate) fn retry_abandon_candidate(&self, reference: CandidateReference) -> bool {
        self.history.iter().any(|entry| {
            entry.reference() == reference && entry.disposition == CandidateDisposition::Abandoned
        })
    }

    pub(crate) fn retry_archive(&self, expected_accepted: ProjectRevision, archived: bool) -> bool {
        self.accepted_revision == Some(expected_accepted) && self.archived == archived
    }

    /// Starts a new mutable draft from the exact accepted project revision.
    /// A current candidate does not prevent concurrent drafting.
    pub fn start_draft(
        &mut self,
        expected_accepted: Option<ProjectRevision>,
    ) -> Result<DraftRevision> {
        self.require_active()?;
        if self.draft.is_some() {
            return Err(conflict("a mutable draft already exists"));
        }
        if self.accepted_revision != expected_accepted {
            return Err(stale("accepted project revision changed"));
        }
        let plan = if expected_accepted.is_some() {
            self.accepted_as_draft()?
        } else if let Some(candidate) = &self.candidate {
            self.candidate_as_draft(candidate)?
        } else if let Some(previous) = self.draft_history.last() {
            previous.draft.plan.clone()
        } else {
            return Err(transition(
                "an initial draft requires authored content or a published candidate basis",
            ));
        };
        let revision = next_optional_draft_revision(self.last_draft_revision)?;
        self.last_draft_revision = Some(revision);
        self.draft = Some(ProjectDraft {
            base: expected_accepted,
            revision,
            plan,
        });
        Ok(revision)
    }

    /// Replaces the complete authored draft and advances its exact stale guard.
    pub fn replace_draft(
        &mut self,
        expected: DraftRevision,
        replacement: DraftPlan,
    ) -> Result<DraftRevision> {
        self.require_active()?;
        replacement.validate(&self.limits)?;
        if replacement.project != self.project {
            return Err(invalid("replacement draft belongs to another project"));
        }
        let draft = self
            .draft
            .as_ref()
            .ok_or_else(|| transition("no mutable draft exists"))?;
        if draft.revision != expected {
            return Err(stale("draft revision changed"));
        }
        let prior = draft.clone();
        let next = next_optional_draft_revision(self.last_draft_revision)?;
        self.draft_history.push(DraftHistory {
            draft: prior,
            disposition: DraftDisposition::replaced(next),
        });
        self.last_draft_revision = Some(next);
        self.draft = Some(ProjectDraft {
            base: draft.base,
            revision: next,
            plan: replacement,
        });
        Ok(next)
    }

    /// Reconciles a stale concurrent draft against the exact newly accepted
    /// basis using a coordinator-supplied complete replacement. No authored
    /// content is silently merged or discarded.
    pub fn rebase_draft(
        &mut self,
        expected_draft: DraftRevision,
        expected_accepted: ProjectRevision,
        replacement: DraftPlan,
    ) -> Result<DraftRevision> {
        self.require_active()?;
        if self.accepted_revision != Some(expected_accepted) {
            return Err(stale("accepted project revision changed"));
        }
        replacement.validate(&self.limits)?;
        if replacement.project != self.project {
            return Err(invalid("rebased draft belongs to another project"));
        }
        let draft = self
            .draft
            .as_ref()
            .ok_or_else(|| transition("no mutable draft exists"))?;
        if draft.revision != expected_draft {
            return Err(stale("draft revision changed"));
        }
        let prior = draft.clone();
        let revision = next_optional_draft_revision(self.last_draft_revision)?;
        self.draft_history.push(DraftHistory {
            draft: prior,
            disposition: DraftDisposition::replaced(revision),
        });
        self.last_draft_revision = Some(revision);
        self.draft = Some(ProjectDraft {
            base: Some(expected_accepted),
            revision,
            plan: replacement,
        });
        Ok(revision)
    }

    /// Explicitly abandons one exact mutable draft without changing a current
    /// candidate or accepted planning.
    pub fn abandon_draft(&mut self, expected: DraftRevision) -> Result<()> {
        self.require_active()?;
        let draft = self
            .draft
            .as_ref()
            .ok_or_else(|| transition("no mutable draft exists"))?;
        if draft.revision != expected {
            return Err(stale("draft revision changed"));
        }
        let draft = self.draft.take().expect("draft checked above");
        self.draft_history.push(DraftHistory {
            draft,
            disposition: DraftDisposition::Abandoned,
        });
        Ok(())
    }

    /// Moves a wholly unissued subtree to a compatible unused path and updates
    /// its internal dependencies, references, and lineage intentions.
    pub fn move_draft_subtree(
        &mut self,
        expected: DraftRevision,
        source: PlanningPath,
        destination: PlanningPath,
    ) -> Result<DraftRevision> {
        self.require_active()?;
        if source.kind() == EntityKind::Project
            || source.kind() != destination.kind()
            || source.project() != self.project
            || destination.project() != self.project
        {
            return Err(invalid(
                "a movable subtree requires compatible non-project paths in one project",
            ));
        }
        if self.locked_prefixes.iter().any(|locked| {
            *locked == source
                || locked.is_descendant_of(source)
                || *locked == destination
                || locked.is_descendant_of(destination)
        }) {
            return Err(transition(
                "a subtree move cannot source from or intersect an issued identity",
            ));
        }
        let draft = self
            .draft
            .as_ref()
            .ok_or_else(|| transition("no mutable draft exists"))?;
        if draft.revision != expected {
            return Err(stale("draft revision changed"));
        }
        let moved = move_subtree(&draft.plan, source, destination, &self.limits)?;
        let next = next_optional_draft_revision(self.last_draft_revision)?;
        self.draft_history.push(DraftHistory {
            draft: draft.clone(),
            disposition: DraftDisposition::replaced(next),
        });
        self.last_draft_revision = Some(next);
        self.draft = Some(ProjectDraft {
            base: draft.base,
            revision: next,
            plan: moved,
        });
        Ok(next)
    }

    /// Publishes the current draft against its exact accepted basis. Successful
    /// publication consumes one project V and an independent V for every new
    /// or changed path; later rejection or abandonment never returns them.
    pub fn publish(
        &mut self,
        expected_draft: DraftRevision,
        expected_accepted: Option<ProjectRevision>,
        live_owners: &[LivePlanningOwner],
    ) -> Result<CandidateReference> {
        self.publish_with_source(
            expected_draft,
            expected_accepted,
            live_owners,
            SourceBasis::empty(),
            SourceBasis::empty(),
        )
    }

    /// Publishes while freezing the current logical repository basis for the
    /// union of accepted and candidate authored scopes.
    pub(crate) fn publish_with_source(
        &mut self,
        expected_draft: DraftRevision,
        expected_accepted: Option<ProjectRevision>,
        live_owners: &[LivePlanningOwner],
        before_source_basis: SourceBasis,
        source_basis: SourceBasis,
    ) -> Result<CandidateReference> {
        self.require_active()?;
        validate_live_owners(live_owners, self.project)?;
        if self.candidate.is_some() {
            return Err(conflict(
                "a candidate already exists; abandon or explicitly supersede it",
            ));
        }
        let candidate = self.prepare_candidate(
            expected_draft,
            expected_accepted,
            live_owners,
            before_source_basis,
            source_basis,
        )?;
        let reference = candidate.reference;
        self.install_candidate(candidate);
        Ok(reference)
    }

    /// Atomically replaces one exact current candidate with the current draft.
    /// The old immutable candidate remains consumed history.
    pub fn publish_superseding(
        &mut self,
        superseded: CandidateReference,
        expected_draft: DraftRevision,
        expected_accepted: Option<ProjectRevision>,
        live_owners: &[LivePlanningOwner],
    ) -> Result<CandidateReference> {
        self.publish_superseding_with_source(
            superseded,
            expected_draft,
            expected_accepted,
            live_owners,
            SourceBasis::empty(),
            SourceBasis::empty(),
        )
    }

    pub(crate) fn publish_superseding_with_source(
        &mut self,
        superseded: CandidateReference,
        expected_draft: DraftRevision,
        expected_accepted: Option<ProjectRevision>,
        live_owners: &[LivePlanningOwner],
        before_source_basis: SourceBasis,
        source_basis: SourceBasis,
    ) -> Result<CandidateReference> {
        validate_live_owners(live_owners, self.project)?;
        self.require_candidate(superseded)?;
        let mut proposal = self.clone();
        let superseded_candidate = proposal
            .candidate
            .take()
            .expect("candidate checked before cloning");
        let replacement = proposal.prepare_candidate(
            expected_draft,
            expected_accepted,
            live_owners,
            before_source_basis,
            source_basis,
        )?;
        let replacement_reference = replacement.reference;
        proposal.history.push(CandidateHistory {
            candidate: superseded_candidate,
            disposition: CandidateDisposition::superseded(replacement_reference),
        });
        let reference = replacement.reference;
        proposal.install_candidate(replacement);
        *self = proposal;
        Ok(reference)
    }

    /// Records immutable planning-review evidence without promoting planning.
    pub fn record_planning_review(&mut self, evidence: PlanningReviewEvidence) -> Result<()> {
        self.require_active()?;
        let candidate = self.require_candidate_mut(evidence.candidate)?;
        let review_target = candidate
            .selection
            .get(&candidate.reference.project().into())
            .copied()
            .ok_or_else(|| corrupt("candidate has no project review target"))?;
        if evidence.decision().attempt().revision() != review_target {
            return Err(invalid(
                "planning review attempt does not target the candidate project revision",
            ));
        }
        if candidate.reviews.last().is_some_and(|prior| {
            prior.decision().attempt().attempt() >= evidence.decision().attempt().attempt()
        }) {
            return Err(conflict(
                "planning review attempts must be strictly increasing",
            ));
        }
        if candidate
            .reviews
            .last()
            .is_some_and(|prior| prior.verdict() == ReviewVerdict::Accepted)
        {
            return Err(conflict("an accepted candidate review is already current"));
        }
        if evidence
            .decision()
            .findings()
            .iter()
            .any(|finding| !candidate_has_review_subject(candidate, finding.subject()))
        {
            return Err(invalid(
                "planning review finding subject is outside the frozen review package",
            ));
        }
        candidate.reviews.push(evidence);
        Ok(())
    }

    /// Computes exact affected-only blockers for an accepted planning review.
    pub fn preview_confirmation(
        &self,
        candidate: CandidateReference,
        live_owners: &[LivePlanningOwner],
    ) -> Result<ConfirmationPreview> {
        self.require_active()?;
        let candidate = self.require_candidate(candidate)?;
        if candidate
            .latest_review()
            .map(PlanningReviewEvidence::verdict)
            != Some(ReviewVerdict::Accepted)
        {
            return Err(transition(
                "candidate confirmation requires accepted planning-review evidence",
            ));
        }
        validate_live_owners(live_owners, self.project)?;
        let blockers = affected_blockers(candidate.delta.affected(), live_owners);
        Ok(ConfirmationPreview {
            candidate: candidate.reference,
            basis: candidate.basis,
            affected: candidate.delta.affected.clone(),
            blockers: blockers.into_boxed_slice(),
        })
    }

    /// Atomically promotes an accepted candidate after recomputing affected
    /// live ownership. Unaffected attempts and effects do not block promotion.
    pub fn confirm(
        &mut self,
        preview: &ConfirmationPreview,
        live_owners: &[LivePlanningOwner],
    ) -> Result<ProjectRevision> {
        self.require_active()?;
        let candidate = self.require_candidate(preview.candidate)?;
        if candidate.basis != preview.basis
            || candidate.delta.affected() != preview.affected()
            || self.accepted_revision != preview.basis
        {
            return Err(stale("confirmation preview is no longer current"));
        }
        if candidate
            .latest_review()
            .map(PlanningReviewEvidence::verdict)
            != Some(ReviewVerdict::Accepted)
        {
            return Err(transition(
                "candidate confirmation requires accepted planning-review evidence",
            ));
        }
        validate_live_owners(live_owners, self.project)?;
        let blockers = affected_blockers(candidate.delta.affected(), live_owners);
        if !preview.blockers.is_empty() || !blockers.is_empty() {
            return Err(transition(
                "affected live attempts or effects must return before confirmation",
            ));
        }

        let candidate = self.candidate.take().expect("candidate checked above");
        let clear_published_draft = self
            .draft
            .as_ref()
            .is_some_and(|draft| draft.revision == candidate.source_draft_revision);
        self.accepted_revision = Some(candidate.reference.revision());
        self.accepted = candidate.selection.clone();
        self.accepted_dependencies = candidate.dependencies.clone();
        self.accepted_references = candidate.references.clone();
        self.lineage = candidate.lineage.clone();
        let reference = candidate.reference;
        let revision = reference.revision();
        self.history.push(CandidateHistory {
            candidate,
            disposition: CandidateDisposition::Confirmed,
        });
        if clear_published_draft {
            let draft = self.draft.take().expect("published draft checked above");
            self.draft_history.push(DraftHistory {
                draft,
                disposition: DraftDisposition::consumed(reference),
            });
        }
        Ok(revision)
    }

    /// Explicitly abandons one exact candidate without changing accepted
    /// planning or returning any consumed version number.
    pub fn abandon_candidate(&mut self, reference: CandidateReference) -> Result<()> {
        self.require_active()?;
        self.require_candidate(reference)?;
        let candidate = self.candidate.take().expect("candidate checked above");
        self.history.push(CandidateHistory {
            candidate,
            disposition: CandidateDisposition::Abandoned,
        });
        Ok(())
    }

    /// Permanently locks the attempted path and every semantic prefix against
    /// later subtree movement or identity recycling.
    pub fn record_role_attempt(&mut self, revision: RevisionPath) -> Result<()> {
        self.require_active()?;
        if self.accepted.get(&revision.path()) != Some(&revision) {
            return Err(stale(
                "role attempt does not target current accepted planning",
            ));
        }
        let mut path = Some(revision.path());
        while let Some(current) = path {
            self.locked_prefixes.insert(current);
            path = current.parent();
        }
        Ok(())
    }

    /// Installs lifecycle-derived identity locks for one in-memory transition.
    ///
    /// Attempt history is the sole persisted authority. These prefixes are a
    /// transient validation view and are intentionally absent from the
    /// normalized planning projection.
    pub(crate) fn with_derived_locked_prefixes(
        mut self,
        locked_prefixes: BTreeSet<PlanningPath>,
    ) -> Result<Self> {
        validate_derived_locked_prefixes(self.project, &locked_prefixes)?;
        self.locked_prefixes = locked_prefixes;
        Ok(self)
    }

    /// Produces a deletion proof only for a never-published, never-issued draft
    /// project. The owning actor performs the actual semantic deletion.
    pub fn semantic_delete(self, expected_draft: DraftRevision) -> Result<ProjectDeletion> {
        if self.ever_published || !self.locked_prefixes.is_empty() || self.candidate.is_some() {
            return Err(transition(
                "published or issued projects cannot be semantically deleted",
            ));
        }
        let draft = self
            .draft
            .ok_or_else(|| transition("draft-only deletion requires a mutable draft"))?;
        if draft.revision != expected_draft {
            return Err(stale("draft revision changed"));
        }
        Ok(ProjectDeletion {
            project: self.project,
            draft_revision: draft.revision,
        })
    }

    /// Archives or restores a published project against its exact accepted
    /// revision. Archive state does not rewrite immutable planning.
    pub fn set_archived(
        &mut self,
        expected_accepted: ProjectRevision,
        archived: bool,
    ) -> Result<()> {
        if !self.ever_published {
            return Err(transition("a draft-only project cannot be archived"));
        }
        if self.accepted_revision != Some(expected_accepted) {
            return Err(stale("accepted project revision changed"));
        }
        if self.archived == archived {
            return Err(conflict("archive state is already current"));
        }
        if archived && (self.draft.is_some() || self.candidate.is_some()) {
            return Err(transition(
                "current drafts and candidates must resolve before archival",
            ));
        }
        self.archived = archived;
        Ok(())
    }

    fn prepare_candidate(
        &self,
        expected_draft: DraftRevision,
        expected_accepted: Option<ProjectRevision>,
        live_owners: &[LivePlanningOwner],
        before_source_basis: SourceBasis,
        source_basis: SourceBasis,
    ) -> Result<PlanningCandidate> {
        let draft = self
            .draft
            .as_ref()
            .ok_or_else(|| transition("no mutable draft exists"))?;
        if draft.revision != expected_draft {
            return Err(stale("draft revision changed"));
        }
        if draft.base != expected_accepted || self.accepted_revision != expected_accepted {
            return Err(stale("draft accepted basis changed"));
        }
        draft.plan.validate(&self.limits)?;

        let mut before_scopes = self
            .accepted_candidate()
            .into_iter()
            .flat_map(PlanningCandidate::git_scopes)
            .cloned()
            .collect::<Vec<_>>();
        let mut current_scopes = draft.plan.git_scopes().cloned().collect::<Vec<_>>();
        before_scopes.sort();
        current_scopes.sort();
        if !before_source_basis.scopes().eq(before_scopes.iter())
            || !source_basis.scopes().eq(current_scopes.iter())
        {
            return Err(stale(
                "publication source bases do not exactly cover accepted and candidate Git scopes",
            ));
        }

        let project_revision = next_project_revision(self.last_project_revision)?;
        let reference = CandidateReference::new(self.project, project_revision);
        let mut last_versions = self.last_path_versions.clone();
        let direct_changes = derive_semantic_changes(self, &draft.plan)?;
        if self.accepted_revision.is_some() && direct_changes.is_empty() {
            return Err(transition(
                "planning publication contains no semantic change",
            ));
        }
        let mut versioned_changes = direct_changes.clone();
        if !versioned_changes.is_empty() {
            // The project revision is the candidate identity and therefore
            // advances for every substantive project-scoped delta. Unchanged
            // intermediate ancestors retain their independent path versions.
            versioned_changes.insert(self.project.into());
        }
        let mut selection = BTreeMap::new();
        let mut added = Vec::new();
        let mut revised = Vec::new();
        for path in draft.plan.entities.keys() {
            let selected = match self.accepted.get(path) {
                Some(current) if !versioned_changes.contains(path) => *current,
                Some(_) => {
                    let revision = allocate_path_version(*path, &mut last_versions)?;
                    revised.push(revision);
                    revision
                }
                None => {
                    let revision = allocate_path_version(*path, &mut last_versions)?;
                    added.push(revision);
                    revision
                }
            };
            selection.insert(*path, selected);
        }
        let removed = self
            .accepted
            .iter()
            .filter(|(path, _)| !selection.contains_key(path))
            .map(|(_, revision)| *revision)
            .collect::<Vec<_>>();

        let dependencies = resolve_dependencies(&draft.plan.dependencies, &selection)?;
        let references =
            resolve_references(&draft.plan.references, &selection, &draft.plan.entities)?;
        let lineage = resolve_lineage(
            &draft.plan.lineage,
            &self.accepted,
            &selection,
            &self.lineage,
            project_revision,
        )?;
        validate_lineage_dag(&lineage)?;

        let affected = derive_affected(
            &direct_changes,
            &self.accepted_dependencies,
            &dependencies,
            &self.accepted_references,
            &references,
            &self.lineage,
            &lineage,
        );
        let mutation_count = added.len()
            + revised.len()
            + removed.len()
            + symmetric_difference_len(&self.accepted_dependencies, &dependencies)
            + reference_difference_len(&self.accepted_references, &references)
            + symmetric_difference_len(&self.lineage, &lineage);
        if mutation_count > self.limits.max_mutations_per_transition() {
            return Err(resource_limit(
                "planning transition mutation limit exceeded",
            ));
        }
        let delta = CandidateDelta {
            added: added.into_boxed_slice(),
            revised: revised.into_boxed_slice(),
            removed: removed.into_boxed_slice(),
            affected: affected.into_boxed_slice(),
        };
        let empty_before_scopes = BTreeMap::new();
        let before_git_scopes = self
            .accepted_candidate()
            .map_or(&empty_before_scopes, |candidate| &candidate.git_scopes);
        let package = build_review_package(ReviewPackageInput {
            candidate: reference,
            basis: expected_accepted,
            delta: &delta,
            before_selection: &self.accepted,
            immutable_documents: &self.documents,
            selection: &selection,
            authored_documents: &draft.plan.entities,
            before_git_scopes,
            git_scopes: &draft.plan.git_scopes,
            before_dependencies: &self.accepted_dependencies,
            dependencies: &dependencies,
            before_lineage: &self.lineage,
            lineage: &lineage,
            before_references: &self.accepted_references,
            references: &references,
            live_owners,
            before_source_basis: before_source_basis.clone(),
            source_basis: source_basis.clone(),
            limits: &self.limits,
        })?;
        Ok(PlanningCandidate {
            reference,
            basis: expected_accepted,
            source_draft_revision: expected_draft,
            selection,
            git_scopes: draft.plan.git_scopes.clone(),
            before_source_basis,
            source_basis,
            dependencies,
            references,
            lineage,
            delta,
            package,
            reviews: Vec::new(),
        })
    }

    fn install_candidate(&mut self, candidate: PlanningCandidate) {
        let plan = &self.draft.as_ref().expect("candidate came from draft").plan;
        for (path, revision) in &candidate.selection {
            if !self.documents.contains_key(revision) {
                let document = plan
                    .entities
                    .get(path)
                    .expect("candidate selection came from draft")
                    .clone();
                self.documents.insert(*revision, document);
            }
            self.last_path_versions
                .entry(*path)
                .and_modify(|version| *version = (*version).max(revision.version()))
                .or_insert(revision.version());
        }
        self.last_project_revision = Some(candidate.reference.revision());
        self.ever_published = true;
        self.candidate = Some(candidate);
    }

    fn accepted_as_draft(&self) -> Result<DraftPlan> {
        let accepted_candidate = self
            .accepted_candidate()
            .ok_or_else(|| corrupt("accepted planning lacks its confirmed candidate"))?;
        let entities = self
            .accepted
            .iter()
            .map(|(path, revision)| {
                let document = self
                    .documents
                    .get(revision)
                    .cloned()
                    .ok_or_else(|| corrupt("accepted planning document is missing"))?;
                let scopes = accepted_candidate
                    .git_scopes_for(*path)
                    .ok_or_else(|| corrupt("accepted planning Git scopes are missing"))?;
                DraftEntity::scoped(*path, document, scopes.to_vec()).map_err(as_corrupt)
            })
            .collect::<Result<Vec<_>>>()?;
        let dependencies = self
            .accepted_dependencies
            .iter()
            .map(|edge| DraftDependency::new(edge.predecessor().path(), edge.dependent().path()))
            .collect::<Result<Vec<_>>>()?;
        let references = self
            .accepted_references
            .as_slice()
            .iter()
            .map(|reference| {
                DraftReference::new(
                    reference.name().clone(),
                    reference.target().revision().path(),
                    reference.target().clause().clone(),
                )
            })
            .collect::<Vec<_>>();
        DraftPlan::new(
            self.project,
            entities,
            dependencies,
            references,
            Vec::new(),
            &self.limits,
        )
    }

    fn candidate_as_draft(&self, candidate: &PlanningCandidate) -> Result<DraftPlan> {
        let entities = candidate
            .selection
            .iter()
            .map(|(path, revision)| {
                let document = self
                    .documents
                    .get(revision)
                    .cloned()
                    .ok_or_else(|| corrupt("candidate planning document is missing"))?;
                let scopes = candidate
                    .git_scopes_for(*path)
                    .ok_or_else(|| corrupt("candidate planning Git scopes are missing"))?;
                DraftEntity::scoped(*path, document, scopes.to_vec()).map_err(as_corrupt)
            })
            .collect::<Result<Vec<_>>>()?;
        let dependencies = candidate
            .dependencies
            .iter()
            .map(|edge| DraftDependency::new(edge.predecessor().path(), edge.dependent().path()))
            .collect::<Result<Vec<_>>>()?;
        let references = candidate
            .references
            .as_slice()
            .iter()
            .map(|reference| {
                DraftReference::new(
                    reference.name().clone(),
                    reference.target().revision().path(),
                    reference.target().clause().clone(),
                )
            })
            .collect();
        DraftPlan::new(
            self.project,
            entities,
            dependencies,
            references,
            Vec::new(),
            &self.limits,
        )
    }

    fn require_active(&self) -> Result<()> {
        if self.archived {
            Err(transition(
                "archived planning must be restored before editing",
            ))
        } else {
            Ok(())
        }
    }

    fn require_candidate(&self, reference: CandidateReference) -> Result<&PlanningCandidate> {
        let candidate = self
            .candidate
            .as_ref()
            .ok_or_else(|| transition("no published candidate exists"))?;
        if candidate.reference != reference {
            return Err(stale("candidate reference changed"));
        }
        Ok(candidate)
    }

    fn require_candidate_mut(
        &mut self,
        reference: CandidateReference,
    ) -> Result<&mut PlanningCandidate> {
        let candidate = self
            .candidate
            .as_mut()
            .ok_or_else(|| transition("no published candidate exists"))?;
        if candidate.reference != reference {
            return Err(stale("candidate reference changed"));
        }
        Ok(candidate)
    }

    fn draft_by_revision(&self, revision: DraftRevision) -> Option<&ProjectDraft> {
        self.draft
            .as_ref()
            .filter(|draft| draft.revision == revision)
            .or_else(|| {
                self.draft_history
                    .iter()
                    .find(|entry| entry.draft.revision == revision)
                    .map(|entry| &entry.draft)
            })
    }

    pub(crate) fn to_projection(&self) -> PlanningProjection {
        PlanningProjection::new(PlanningProjectionParts {
            project: self.project,
            accepted_revision: self.accepted_revision,
            accepted: self.accepted.clone(),
            accepted_dependencies: self.accepted_dependencies.clone(),
            accepted_references: self.accepted_references.clone(),
            lineage: self.lineage.clone(),
            documents: self.documents.clone(),
            draft: self.draft.clone(),
            draft_history: self.draft_history.clone(),
            candidate: self.candidate.clone(),
            candidate_history: self.history.clone(),
            locked_prefixes: BTreeSet::new(),
            archived: self.archived,
        })
    }

    pub(crate) fn from_projection(
        projection: PlanningProjection,
        limits: CoreLimits,
    ) -> Result<Self> {
        if !projection.locked_prefixes.is_empty() {
            return Err(corrupt(
                "planning projection cannot persist lifecycle-derived identity locks",
            ));
        }
        let last_project_revision = projection
            .candidate
            .as_ref()
            .map(PlanningCandidate::reference)
            .or_else(|| {
                projection
                    .candidate_history
                    .last()
                    .map(CandidateHistory::reference)
            })
            .map(CandidateReference::revision);
        let last_draft_revision = projection
            .draft
            .as_ref()
            .map(ProjectDraft::revision)
            .or_else(|| {
                projection
                    .draft_history
                    .last()
                    .map(|entry| entry.draft.revision)
            });
        let mut last_path_versions = BTreeMap::new();
        for revision in projection.documents.keys() {
            last_path_versions
                .entry(revision.path())
                .and_modify(|version: &mut PathVersion| {
                    *version = (*version).max(revision.version());
                })
                .or_insert(revision.version());
        }
        let planning = Self {
            project: projection.project,
            limits,
            accepted_revision: projection.accepted_revision,
            accepted: projection.accepted,
            accepted_dependencies: projection.accepted_dependencies,
            accepted_references: projection.accepted_references,
            lineage: projection.lineage,
            documents: projection.documents,
            last_project_revision,
            last_draft_revision,
            last_path_versions,
            draft: projection.draft,
            draft_history: projection.draft_history,
            candidate: projection.candidate,
            history: projection.candidate_history,
            locked_prefixes: BTreeSet::new(),
            archived: projection.archived,
            ever_published: last_project_revision.is_some(),
        };
        planning.validate_authoritative_state()?;
        Ok(planning)
    }

    fn validate_authoritative_state(&self) -> Result<()> {
        if self.ever_published != self.last_project_revision.is_some() {
            return Err(corrupt(
                "publication flag and last project revision disagree",
            ));
        }
        if self.archived && self.accepted_revision.is_none() {
            return Err(corrupt("only accepted published planning can be archived"));
        }
        if self.archived && (self.draft.is_some() || self.candidate.is_some()) {
            return Err(corrupt(
                "archived planning cannot retain a mutable draft or current candidate",
            ));
        }
        if self.accepted_revision.is_none()
            && (!self.accepted.is_empty()
                || !self.accepted_dependencies.is_empty()
                || !self.accepted_references.is_empty()
                || !self.lineage.is_empty())
        {
            return Err(corrupt(
                "unconfirmed planning cannot expose an accepted selection",
            ));
        }
        validate_resolved_snapshot(
            self.project,
            &self.accepted,
            &self.accepted_dependencies,
            &self.accepted_references,
            &self.lineage,
            &self.documents,
        )?;
        let mut drafts = BTreeMap::<DraftRevision, &ProjectDraft>::new();
        let mut prior_draft_revision = None;
        for entry in &self.draft_history {
            validate_draft_revision(
                &entry.draft,
                self.project,
                self.accepted_revision,
                &self.limits,
            )?;
            require_next_draft_revision(
                prior_draft_revision,
                entry.draft.revision,
                "draft history",
            )?;
            prior_draft_revision = Some(entry.draft.revision);
            if drafts.insert(entry.draft.revision, &entry.draft).is_some() {
                return Err(corrupt("draft history contains a duplicate revision"));
            }
        }
        if let Some(draft) = &self.draft {
            validate_draft_revision(draft, self.project, self.accepted_revision, &self.limits)?;
            require_next_draft_revision(prior_draft_revision, draft.revision, "current draft")?;
            prior_draft_revision = Some(draft.revision);
            if drafts.insert(draft.revision, draft).is_some() {
                return Err(corrupt("current draft duplicates retained history"));
            }
        }
        if self.last_draft_revision != prior_draft_revision {
            return Err(corrupt(
                "draft revision cursor does not match retained draft history",
            ));
        }
        if let Some(candidate) = &self.candidate {
            if candidate.reference.project() != self.project
                || candidate.basis != self.accepted_revision
                || Some(candidate.reference.revision()) != self.last_project_revision
            {
                return Err(corrupt("current candidate identity or basis is stale"));
            }
            validate_candidate(candidate, &self.documents, &self.limits)?;
        }
        for entry in &self.history {
            validate_candidate(entry.candidate(), &self.documents, &self.limits)?;
        }
        let mut expected_revision = 1u32;
        let mut confirmed_revision = None;
        let mut last_confirmed = None::<&PlanningCandidate>;
        let mut reachable_documents = BTreeSet::new();
        for (index, entry) in self.history.iter().enumerate() {
            let candidate = entry.candidate();
            if candidate.reference.revision().get() != expected_revision
                || candidate.basis != confirmed_revision
            {
                return Err(corrupt(
                    "candidate history is not generation-ordered from its accepted basis",
                ));
            }
            expected_revision = expected_revision
                .checked_add(1)
                .ok_or_else(|| corrupt("candidate revision range overflowed"))?;
            reachable_documents.extend(candidate.selection.values().copied());
            if let CandidateDisposition::Superseded(supersession) = entry.disposition {
                let by = supersession.by();
                let actual_successor = self
                    .history
                    .get(index + 1)
                    .map(CandidateHistory::reference)
                    .or_else(|| self.candidate.as_ref().map(PlanningCandidate::reference));
                if actual_successor != Some(by)
                    || by.project() != self.project
                    || candidate.reference.revision().checked_next() != Some(by.revision())
                {
                    return Err(corrupt(
                        "superseded candidate does not identify its exact successor",
                    ));
                }
            }
            if entry.disposition == CandidateDisposition::Confirmed {
                if candidate
                    .latest_review()
                    .map(PlanningReviewEvidence::verdict)
                    != Some(ReviewVerdict::Accepted)
                {
                    return Err(corrupt(
                        "confirmed candidate lacks current accepted review evidence",
                    ));
                }
                confirmed_revision = Some(candidate.reference.revision());
                last_confirmed = Some(candidate);
            }
        }
        if let Some(candidate) = &self.candidate {
            if candidate.reference.revision().get() != expected_revision
                || candidate.basis != confirmed_revision
            {
                return Err(corrupt(
                    "current candidate is not the next generation from accepted planning",
                ));
            }
            expected_revision = expected_revision
                .checked_add(1)
                .ok_or_else(|| corrupt("candidate revision range overflowed"))?;
            reachable_documents.extend(candidate.selection.values().copied());
        }
        for candidate in self
            .history
            .iter()
            .map(CandidateHistory::candidate)
            .chain(self.candidate.iter())
        {
            if !drafts.contains_key(&candidate.source_draft_revision) {
                return Err(corrupt("candidate source draft revision is not retained"));
            }
        }
        for entry in &self.draft_history {
            validate_draft_disposition(entry, &drafts, &self.history)?;
        }
        self.validate_candidate_replay(&drafts)?;
        let consumed_count = expected_revision - 1;
        if self.last_project_revision.map(ProjectRevision::get)
            != (consumed_count > 0).then_some(consumed_count)
            || confirmed_revision != self.accepted_revision
        {
            return Err(corrupt(
                "project revision cursors do not match reachable candidate history",
            ));
        }
        match (self.accepted_revision, last_confirmed) {
            (None, None) => {}
            (Some(_), Some(candidate))
                if candidate.selection == self.accepted
                    && candidate.dependencies == self.accepted_dependencies
                    && candidate.references == self.accepted_references
                    && candidate.lineage == self.lineage => {}
            _ => {
                return Err(corrupt(
                    "accepted selection does not match the latest confirmed candidate",
                ));
            }
        }
        for draft in drafts.values() {
            if let Some(base) = draft.base
                && !self.history.iter().any(|entry| {
                    entry.disposition == CandidateDisposition::Confirmed
                        && entry.reference().revision() == base
                })
            {
                return Err(corrupt("draft basis is not a confirmed project revision"));
            }
        }
        for (path, revision) in &self.accepted {
            if revision.path() != *path {
                return Err(corrupt("accepted selection key and revision path disagree"));
            }
        }
        let mut exact_path_maxima = BTreeMap::<PlanningPath, PathVersion>::new();
        for (revision, document) in &self.documents {
            if revision.path().project() != self.project {
                return Err(corrupt("immutable document crosses project boundaries"));
            }
            document.validate(&self.limits).map_err(as_corrupt)?;
            if !reachable_documents.contains(revision) {
                return Err(corrupt(
                    "immutable document is unreachable from candidate history",
                ));
            }
            exact_path_maxima
                .entry(revision.path())
                .and_modify(|version| *version = (*version).max(revision.version()))
                .or_insert(revision.version());
        }
        if reachable_documents.len() != self.documents.len()
            || exact_path_maxima != self.last_path_versions
        {
            return Err(corrupt(
                "path version cursors or immutable documents are not exactly reachable",
            ));
        }
        for path in &self.locked_prefixes {
            if path.project() != self.project {
                return Err(corrupt("locked prefix crosses project boundaries"));
            }
            let mut parent = path.parent();
            while let Some(parent_path) = parent {
                if !self.locked_prefixes.contains(&parent_path) {
                    return Err(corrupt("locked path is missing a locked semantic prefix"));
                }
                parent = parent_path.parent();
            }
        }
        Ok(())
    }

    fn validate_candidate_replay(
        &self,
        drafts: &BTreeMap<DraftRevision, &ProjectDraft>,
    ) -> Result<()> {
        let mut replay = Self {
            project: self.project,
            limits: self.limits.clone(),
            accepted_revision: None,
            accepted: BTreeMap::new(),
            accepted_dependencies: BTreeSet::new(),
            accepted_references: empty_references().map_err(as_corrupt)?,
            lineage: BTreeSet::new(),
            documents: BTreeMap::new(),
            last_project_revision: None,
            last_draft_revision: None,
            last_path_versions: BTreeMap::new(),
            draft: None,
            draft_history: Vec::new(),
            candidate: None,
            history: Vec::new(),
            locked_prefixes: BTreeSet::new(),
            archived: false,
            ever_published: false,
        };

        for entry in &self.history {
            let actual = entry.candidate();
            let source = drafts
                .get(&actual.source_draft_revision)
                .copied()
                .ok_or_else(|| corrupt("candidate source draft revision is not retained"))?;
            replay.draft = Some(source.clone());
            let expected = replay
                .prepare_candidate(
                    actual.source_draft_revision,
                    actual.basis,
                    actual.package.active_conflicts(),
                    actual.before_source_basis().clone(),
                    actual.source_basis().clone(),
                )
                .map_err(as_corrupt)?;
            if !same_frozen_candidate(&expected, actual) {
                return Err(corrupt(
                    "persisted candidate is not the canonical transition from its basis and source draft",
                ));
            }
            let expected = expected
                .with_reviews(actual.reviews.clone())
                .map_err(as_corrupt)?;
            replay.install_candidate(expected);
            let candidate = replay
                .candidate
                .take()
                .expect("candidate replay just installed a candidate");
            if entry.disposition == CandidateDisposition::Confirmed {
                replay.accepted_revision = Some(candidate.reference.revision());
                replay.accepted = candidate.selection.clone();
                replay.accepted_dependencies = candidate.dependencies.clone();
                replay.accepted_references = candidate.references.clone();
                replay.lineage = candidate.lineage.clone();
            }
            replay.history.push(CandidateHistory {
                candidate,
                disposition: entry.disposition,
            });
        }

        if let Some(actual) = &self.candidate {
            let source = drafts
                .get(&actual.source_draft_revision)
                .copied()
                .ok_or_else(|| corrupt("candidate source draft revision is not retained"))?;
            replay.draft = Some(source.clone());
            let expected = replay
                .prepare_candidate(
                    actual.source_draft_revision,
                    actual.basis,
                    actual.package.active_conflicts(),
                    actual.before_source_basis().clone(),
                    actual.source_basis().clone(),
                )
                .map_err(as_corrupt)?;
            if !same_frozen_candidate(&expected, actual) {
                return Err(corrupt(
                    "current candidate is not the canonical transition from its basis and source draft",
                ));
            }
            replay.install_candidate(
                expected
                    .with_reviews(actual.reviews.clone())
                    .map_err(as_corrupt)?,
            );
        }

        if replay.accepted_revision != self.accepted_revision
            || replay.accepted != self.accepted
            || replay.accepted_dependencies != self.accepted_dependencies
            || replay.accepted_references != self.accepted_references
            || replay.lineage != self.lineage
            || replay.documents != self.documents
            || replay.last_project_revision != self.last_project_revision
            || replay.last_path_versions != self.last_path_versions
        {
            return Err(corrupt(
                "normalized planning projection disagrees with canonical candidate replay",
            ));
        }
        Ok(())
    }
}

fn validate_derived_locked_prefixes(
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

fn same_frozen_candidate(left: &PlanningCandidate, right: &PlanningCandidate) -> bool {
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

const DRAFT_PLAN_TYPE: &str = "pisct.core.v1.draft_plan";
const DOCUMENT_TYPE: &str = "pisct.core.v1.planning_document";
const SECTION_TYPE: &str = "pisct.core.v1.document_section";
const FROZEN_CANDIDATE_TYPE: &str = "pisct.core.v1.frozen_planning_candidate";
const CANDIDATE_REFERENCE_TYPE: &str = "pisct.core.v1.candidate_reference";
const CANDIDATE_DELTA_TYPE: &str = "pisct.core.v1.candidate_delta";
const REVIEW_PACKAGE_TYPE: &str = "pisct.core.v1.planning_review_package";
const EXPANDED_REFERENCE_TYPE: &str = "pisct.core.v1.expanded_reference";
const DEPENDENCY_TYPE: &str = "pisct.core.v1.dependency";
const DRAFT_DEPENDENCY_TYPE: &str = "pisct.core.v1.draft_dependency";
const NAMED_REFERENCE_TYPE: &str = "pisct.core.v1.named_reference";
const DRAFT_REFERENCE_TYPE: &str = "pisct.core.v1.draft_reference";
const LINEAGE_TYPE: &str = "pisct.core.v1.lineage";
const DRAFT_LINEAGE_TYPE: &str = "pisct.core.v1.draft_lineage";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct DraftEntityWire {
    path: PlanningPath,
    document: PlanningDocument,
    git_scopes: Vec<GitScope>,
}

impl Serialize for DraftEntity {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        DraftEntityWire {
            path: self.path,
            document: self.document.clone(),
            git_scopes: self.git_scopes.to_vec(),
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for DraftEntity {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = DraftEntityWire::deserialize(deserializer)?;
        wire.document
            .validate(&CoreLimits::intrinsic_decode())
            .map_err(de::Error::custom)?;
        let original = wire.git_scopes.clone();
        let value =
            Self::scoped(wire.path, wire.document, wire.git_scopes).map_err(de::Error::custom)?;
        if value.git_scopes.as_ref() != original {
            return Err(de::Error::custom(
                "draft Git scopes must be canonically sorted",
            ));
        }
        Ok(value)
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct DraftDependencyWire {
    predecessor: PlanningPath,
    dependent: PlanningPath,
}

impl Serialize for DraftDependency {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        DraftDependencyWire {
            predecessor: self.predecessor,
            dependent: self.dependent,
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for DraftDependency {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = DraftDependencyWire::deserialize(deserializer)?;
        Self::new(wire.predecessor, wire.dependent).map_err(de::Error::custom)
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct DraftReferenceWire {
    name: ReferenceName,
    target: PlanningPath,
    clause: ClauseNumber,
}

impl Serialize for DraftReference {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        DraftReferenceWire {
            name: self.name.clone(),
            target: self.target,
            clause: self.clause.clone(),
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for DraftReference {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = DraftReferenceWire::deserialize(deserializer)?;
        Ok(Self::new(wire.name, wire.target, wire.clause))
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct DraftLineageWire {
    kind: LineageKind,
    source: PlanningPath,
    target: PlanningPath,
}

impl Serialize for DraftLineage {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        DraftLineageWire {
            kind: self.kind,
            source: self.source,
            target: self.target,
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for DraftLineage {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = DraftLineageWire::deserialize(deserializer)?;
        Self::new(wire.kind, wire.source, wire.target).map_err(de::Error::custom)
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct DraftPlanWire {
    project: ProjectPath,
    entities: Vec<DraftEntity>,
    dependencies: Vec<DraftDependency>,
    references: Vec<DraftReference>,
    lineage: Vec<DraftLineage>,
}

impl Serialize for DraftPlan {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        DraftPlanWire {
            project: self.project,
            entities: self
                .entities
                .iter()
                .map(|(path, document)| DraftEntity {
                    path: *path,
                    document: document.clone(),
                    git_scopes: self
                        .git_scopes
                        .get(path)
                        .expect("draft scopes exactly cover entities")
                        .clone(),
                })
                .collect(),
            dependencies: self.dependencies.iter().copied().collect(),
            references: self.references.to_vec(),
            lineage: self.lineage.iter().copied().collect(),
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for DraftPlan {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = DraftPlanWire::deserialize(deserializer)?;
        Self::new(
            wire.project,
            wire.entities,
            wire.dependencies,
            wire.references,
            wire.lineage,
            &CoreLimits::intrinsic_decode(),
        )
        .map_err(de::Error::custom)
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ProjectDraftWire {
    base: Option<ProjectRevision>,
    revision: DraftRevision,
    plan: DraftPlan,
}

impl Serialize for ProjectDraft {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        ProjectDraftWire {
            base: self.base,
            revision: self.revision,
            plan: self.plan.clone(),
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for ProjectDraft {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = ProjectDraftWire::deserialize(deserializer)?;
        Ok(Self {
            base: wire.base,
            revision: wire.revision,
            plan: wire.plan,
        })
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PlanningReviewEvidenceWire {
    candidate: CandidateReference,
    decision: ReviewDecision,
}

impl Serialize for PlanningReviewEvidence {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        PlanningReviewEvidenceWire {
            candidate: self.candidate,
            decision: self.decision.clone(),
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for PlanningReviewEvidence {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = PlanningReviewEvidenceWire::deserialize(deserializer)?;
        Self::new(wire.candidate, wire.decision).map_err(de::Error::custom)
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ConfirmationPreviewWire {
    candidate: CandidateReference,
    basis: Option<ProjectRevision>,
    affected: Box<[PlanningPath]>,
    blockers: Box<[LivePlanningOwner]>,
}

impl Serialize for ConfirmationPreview {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        ConfirmationPreviewWire {
            candidate: self.candidate,
            basis: self.basis,
            affected: self.affected.clone(),
            blockers: self.blockers.clone(),
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for ConfirmationPreview {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = ConfirmationPreviewWire::deserialize(deserializer)?;
        if wire.affected.windows(2).any(|pair| pair[0] >= pair[1])
            || wire
                .affected
                .iter()
                .any(|path| path.project() != wire.candidate.project())
            || wire.blockers.windows(2).any(|pair| pair[0] >= pair[1])
            || wire
                .blockers
                .iter()
                .any(|owner| owner.revision().path().project() != wire.candidate.project())
        {
            return Err(de::Error::custom(
                "confirmation preview must be canonical and project-local",
            ));
        }
        Ok(Self {
            candidate: wire.candidate,
            basis: wire.basis,
            affected: wire.affected,
            blockers: wire.blockers,
        })
    }
}

impl Serialize for PlanningReviewPackage {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_bytes(&encode_review_package(self).encode())
    }
}

impl<'de> Deserialize<'de> for PlanningReviewPackage {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let bytes = Vec::<u8>::deserialize(deserializer)?;
        let value = Value::decode(&bytes).map_err(de::Error::custom)?;
        let fields = expect_record(&value, REVIEW_PACKAGE_TYPE, 16).map_err(de::Error::custom)?;
        let candidate = decode_candidate_reference(&fields[0]).map_err(de::Error::custom)?;
        decode_review_package(&value, candidate.project(), &CoreLimits::intrinsic_decode())
            .map_err(de::Error::custom)
    }
}

fn text(value: impl Into<String>) -> Value {
    Value::Text(value.into())
}

fn record(type_name: &str, fields: Vec<Value>) -> Value {
    Value::Record {
        type_name: type_name.into(),
        fields,
    }
}

fn encode_optional(value: Option<Value>) -> Value {
    Value::Tuple(value.into_iter().collect())
}

fn decode_optional<T>(
    value: &Value,
    decode: impl FnOnce(&Value) -> Result<T>,
) -> Result<Option<T>> {
    match expect_tuple(value, "optional value")? {
        [] => Ok(None),
        [value] => decode(value).map(Some),
        _ => Err(corrupt("optional values must contain zero or one item")),
    }
}

fn expect_record<'value>(
    value: &'value Value,
    expected_type: &str,
    field_count: usize,
) -> Result<&'value [Value]> {
    let Value::Record { type_name, fields } = value else {
        return Err(corrupt(format!("expected {expected_type} record")));
    };
    if type_name != expected_type || fields.len() != field_count {
        return Err(corrupt(format!(
            "{expected_type} record has an unknown type or field shape"
        )));
    }
    Ok(fields)
}

fn expect_tuple<'value>(value: &'value Value, label: &str) -> Result<&'value [Value]> {
    let Value::Tuple(values) = value else {
        return Err(corrupt(format!("{label} must be a canonical tuple")));
    };
    Ok(values)
}

fn expect_text<'value>(value: &'value Value, label: &str) -> Result<&'value str> {
    let Value::Text(value) = value else {
        return Err(corrupt(format!("{label} must be text")));
    };
    Ok(value)
}

fn expect_u64(value: &Value, label: &str) -> Result<u64> {
    let Value::U64(value) = value else {
        return Err(corrupt(format!("{label} must be an unsigned integer")));
    };
    Ok(*value)
}

fn expect_u32(value: &Value, label: &str) -> Result<u32> {
    u32::try_from(expect_u64(value, label)?)
        .map_err(|_| corrupt(format!("{label} exceeds the unsigned 32-bit range")))
}

fn strict_heading(value: &Value, label: &str) -> Result<Heading> {
    let authored = expect_text(value, label)?;
    let result = Heading::new(authored).map_err(as_corrupt)?;
    if result.as_str() != authored {
        return Err(corrupt(format!("{label} is not canonically normalized")));
    }
    Ok(result)
}

fn strict_markdown(value: &Value, label: &str) -> Result<MarkdownBody> {
    let authored = expect_text(value, label)?;
    let result = MarkdownBody::new(authored).map_err(as_corrupt)?;
    if result.as_str() != authored {
        return Err(corrupt(format!("{label} is not canonically normalized")));
    }
    Ok(result)
}

fn strict_reference_name(value: &Value, label: &str) -> Result<ReferenceName> {
    let authored = expect_text(value, label)?;
    let result = ReferenceName::new(authored).map_err(as_corrupt)?;
    if result.as_str() != authored {
        return Err(corrupt(format!("{label} is not canonically normalized")));
    }
    Ok(result)
}

fn parse_project_path(value: &Value, label: &str) -> Result<ProjectPath> {
    expect_text(value, label)?
        .parse()
        .map_err(|error| corrupt(format!("invalid {label}: {error}")))
}

fn parse_planning_path(value: &Value, label: &str) -> Result<PlanningPath> {
    expect_text(value, label)?
        .parse()
        .map_err(|error| corrupt(format!("invalid {label}: {error}")))
}

fn parse_revision_path(value: &Value, label: &str) -> Result<RevisionPath> {
    expect_text(value, label)?
        .parse()
        .map_err(|error| corrupt(format!("invalid {label}: {error}")))
}

fn parse_locator(value: &Value, label: &str) -> Result<RevisionLocator> {
    expect_text(value, label)?
        .parse()
        .map_err(|error| corrupt(format!("invalid {label}: {error}")))
}

fn parse_clause(value: &Value, label: &str) -> Result<ClauseNumber> {
    expect_text(value, label)?
        .parse()
        .map_err(|error| corrupt(format!("invalid {label}: {error}")))
}

fn require_strict_order<T: Copy + Ord>(
    prior: &mut Option<T>,
    current: T,
    label: &str,
) -> Result<()> {
    if prior.is_some_and(|prior| prior >= current) {
        return Err(corrupt(format!(
            "{label} must be strictly sorted and unique"
        )));
    }
    *prior = Some(current);
    Ok(())
}

fn encode_optional_project_revision(revision: Option<ProjectRevision>) -> Value {
    encode_optional(revision.map(|revision| Value::U64(u64::from(revision.get()))))
}

fn decode_optional_project_revision(value: &Value) -> Result<Option<ProjectRevision>> {
    decode_optional(value, |value| {
        ProjectRevision::new(expect_u32(value, "project revision")?).map_err(as_corrupt)
    })
}

pub(crate) fn encode_document(document: &PlanningDocument) -> Value {
    record(
        DOCUMENT_TYPE,
        vec![
            text(document.title().as_str()),
            Value::Tuple(document.sections().iter().map(encode_section).collect()),
        ],
    )
}

fn encode_section(section: &crate::document::DocumentSection) -> Value {
    record(
        SECTION_TYPE,
        vec![
            text(section.heading().as_str()),
            text(section.body().as_str()),
            Value::Tuple(section.children().iter().map(encode_section).collect()),
        ],
    )
}

pub(crate) fn decode_document(value: &Value, limits: &CoreLimits) -> Result<PlanningDocument> {
    let fields = expect_record(value, DOCUMENT_TYPE, 2)?;
    let title = strict_heading(&fields[0], "document title")?;
    let sections = expect_tuple(&fields[1], "document sections")?
        .iter()
        .map(decode_section)
        .collect::<Result<Vec<_>>>()?;
    PlanningDocument::new(title, sections, limits).map_err(as_corrupt)
}

fn decode_section(value: &Value) -> Result<crate::document::DocumentSection> {
    let fields = expect_record(value, SECTION_TYPE, 3)?;
    let heading = strict_heading(&fields[0], "section heading")?;
    let body = strict_markdown(&fields[1], "section body")?;
    let children = expect_tuple(&fields[2], "section children")?
        .iter()
        .map(decode_section)
        .collect::<Result<Vec<_>>>()?;
    Ok(crate::document::DocumentSection::new(
        heading, body, children,
    ))
}

pub(crate) fn encode_draft_plan(plan: &DraftPlan) -> Value {
    record(
        DRAFT_PLAN_TYPE,
        vec![
            text(plan.project.to_string()),
            Value::Tuple(
                plan.entities
                    .iter()
                    .map(|(path, document)| {
                        Value::Tuple(vec![
                            text(path.to_string()),
                            encode_document(document),
                            encode_git_scopes(
                                plan.git_scopes
                                    .get(path)
                                    .expect("draft scopes exactly cover entities"),
                            ),
                        ])
                    })
                    .collect(),
            ),
            Value::Tuple(
                plan.dependencies
                    .iter()
                    .map(|dependency| {
                        record(
                            DRAFT_DEPENDENCY_TYPE,
                            vec![
                                text(dependency.predecessor.to_string()),
                                text(dependency.dependent.to_string()),
                            ],
                        )
                    })
                    .collect(),
            ),
            Value::Tuple(plan.references.iter().map(encode_draft_reference).collect()),
            Value::Tuple(
                plan.lineage
                    .iter()
                    .map(|lineage| {
                        record(
                            DRAFT_LINEAGE_TYPE,
                            vec![
                                encode_lineage_kind(lineage.kind),
                                text(lineage.source.to_string()),
                                text(lineage.target.to_string()),
                            ],
                        )
                    })
                    .collect(),
            ),
        ],
    )
}

pub(crate) fn decode_draft_plan(
    value: &Value,
    expected: ProjectPath,
    limits: &CoreLimits,
) -> Result<DraftPlan> {
    let fields = expect_record(value, DRAFT_PLAN_TYPE, 5)?;
    let project = parse_project_path(&fields[0], "draft project")?;
    if project != expected {
        return Err(corrupt("draft plan belongs to another project"));
    }
    let mut entities = Vec::new();
    let mut prior_path = None;
    for value in expect_tuple(&fields[1], "draft entities")? {
        let pair = expect_tuple(value, "draft entity")?;
        if pair.len() != 3 {
            return Err(corrupt("draft entity has an unknown field shape"));
        }
        let path = parse_planning_path(&pair[0], "draft entity path")?;
        require_strict_order(&mut prior_path, path, "draft entities")?;
        entities.push(
            DraftEntity::scoped(
                path,
                decode_document(&pair[1], limits)?,
                decode_git_scopes(&pair[2])?,
            )
            .map_err(as_corrupt)?,
        );
    }
    let mut dependencies = Vec::new();
    let mut prior_dependency = None;
    for value in expect_tuple(&fields[2], "draft dependencies")? {
        let fields = expect_record(value, DRAFT_DEPENDENCY_TYPE, 2)?;
        let dependency = DraftDependency::new(
            parse_planning_path(&fields[0], "dependency predecessor")?,
            parse_planning_path(&fields[1], "dependency dependent")?,
        )
        .map_err(as_corrupt)?;
        require_strict_order(&mut prior_dependency, dependency, "draft dependencies")?;
        dependencies.push(dependency);
    }
    let mut references = Vec::new();
    let mut prior_reference = None::<ReferenceName>;
    for value in expect_tuple(&fields[3], "draft references")? {
        let reference = decode_draft_reference(value)?;
        if prior_reference
            .as_ref()
            .is_some_and(|prior| prior >= reference.name())
        {
            return Err(corrupt(
                "draft references must be strictly name-sorted and unique",
            ));
        }
        prior_reference = Some(reference.name.clone());
        references.push(reference);
    }
    let mut lineage = Vec::new();
    let mut prior_lineage = None;
    for value in expect_tuple(&fields[4], "draft lineage")? {
        let fields = expect_record(value, DRAFT_LINEAGE_TYPE, 3)?;
        let edge = DraftLineage::new(
            decode_lineage_kind(&fields[0])?,
            parse_planning_path(&fields[1], "lineage source")?,
            parse_planning_path(&fields[2], "lineage target")?,
        )
        .map_err(as_corrupt)?;
        require_strict_order(&mut prior_lineage, edge, "draft lineage")?;
        lineage.push(edge);
    }
    DraftPlan::new(project, entities, dependencies, references, lineage, limits).map_err(as_corrupt)
}

fn encode_selection(selection: &BTreeMap<PlanningPath, RevisionPath>) -> Value {
    Value::Tuple(
        selection
            .iter()
            .map(|(path, revision)| {
                Value::Tuple(vec![text(path.to_string()), text(revision.to_string())])
            })
            .collect(),
    )
}

fn decode_selection(
    value: &Value,
    project: ProjectPath,
) -> Result<BTreeMap<PlanningPath, RevisionPath>> {
    let mut selection = BTreeMap::new();
    let mut prior = None;
    for value in expect_tuple(value, "planning selection")? {
        let pair = expect_tuple(value, "planning selection entry")?;
        if pair.len() != 2 {
            return Err(corrupt("planning selection entry has an unknown shape"));
        }
        let path = parse_planning_path(&pair[0], "selection path")?;
        let revision = parse_revision_path(&pair[1], "selection revision")?;
        require_strict_order(&mut prior, path, "planning selection")?;
        if path.project() != project || revision.path() != path {
            return Err(corrupt("planning selection key and revision disagree"));
        }
        if selection.insert(path, revision).is_some() {
            return Err(corrupt("planning selection contains a duplicate path"));
        }
    }
    Ok(selection)
}

pub(crate) fn encode_dependencies(dependencies: &BTreeSet<crate::model::Dependency>) -> Value {
    Value::Tuple(
        dependencies
            .iter()
            .map(|dependency| {
                record(
                    DEPENDENCY_TYPE,
                    vec![
                        text(dependency.predecessor().to_string()),
                        text(dependency.dependent().to_string()),
                    ],
                )
            })
            .collect(),
    )
}

pub(crate) fn decode_dependencies(value: &Value) -> Result<BTreeSet<crate::model::Dependency>> {
    let mut dependencies = BTreeSet::new();
    let mut prior = None;
    for value in expect_tuple(value, "dependencies")? {
        let fields = expect_record(value, DEPENDENCY_TYPE, 2)?;
        let dependency = crate::model::Dependency::new(
            parse_revision_path(&fields[0], "dependency predecessor")?,
            parse_revision_path(&fields[1], "dependency dependent")?,
        )
        .map_err(as_corrupt)?;
        require_strict_order(&mut prior, dependency, "dependencies")?;
        if !dependencies.insert(dependency) {
            return Err(corrupt("dependencies contain a duplicate"));
        }
    }
    Ok(dependencies)
}

pub(crate) fn encode_named_references(references: &NamedReferenceSet) -> Value {
    Value::Tuple(
        references
            .as_slice()
            .iter()
            .map(|reference| {
                record(
                    NAMED_REFERENCE_TYPE,
                    vec![
                        text(reference.name().as_str()),
                        text(reference.target().to_string()),
                    ],
                )
            })
            .collect(),
    )
}

pub(crate) fn decode_named_references(value: &Value) -> Result<NamedReferenceSet> {
    let mut references = Vec::new();
    for value in expect_tuple(value, "named references")? {
        let fields = expect_record(value, NAMED_REFERENCE_TYPE, 2)?;
        references.push(NamedReference::new(
            strict_reference_name(&fields[0], "reference name")?,
            parse_locator(&fields[1], "reference locator")?,
        ));
    }
    NamedReferenceSet::new(references).map_err(as_corrupt)
}

fn encode_draft_reference(reference: &DraftReference) -> Value {
    record(
        DRAFT_REFERENCE_TYPE,
        vec![
            text(reference.name.as_str()),
            text(reference.target.to_string()),
            text(reference.clause.to_string()),
        ],
    )
}

fn decode_draft_reference(value: &Value) -> Result<DraftReference> {
    let fields = expect_record(value, DRAFT_REFERENCE_TYPE, 3)?;
    Ok(DraftReference::new(
        strict_reference_name(&fields[0], "draft reference name")?,
        parse_planning_path(&fields[1], "draft reference target")?,
        parse_clause(&fields[2], "draft reference clause")?,
    ))
}

pub(crate) fn encode_lineage(lineage: &BTreeSet<Lineage>) -> Value {
    Value::Tuple(lineage.iter().map(encode_lineage_edge).collect())
}

fn encode_lineage_edge(lineage: &Lineage) -> Value {
    record(
        LINEAGE_TYPE,
        vec![
            encode_lineage_kind(lineage.kind()),
            text(lineage.source().to_string()),
            text(lineage.target().to_string()),
            Value::U64(u64::from(lineage.established_in().get())),
        ],
    )
}

pub(crate) fn decode_lineage(value: &Value) -> Result<BTreeSet<Lineage>> {
    let mut lineage = BTreeSet::new();
    let mut prior = None;
    for value in expect_tuple(value, "lineage")? {
        let edge = decode_lineage_edge(value)?;
        require_strict_order(&mut prior, edge, "lineage")?;
        if !lineage.insert(edge) {
            return Err(corrupt("lineage contains a duplicate edge"));
        }
    }
    validate_lineage_dag(&lineage).map_err(as_corrupt)?;
    Ok(lineage)
}

fn decode_lineage_edge(value: &Value) -> Result<Lineage> {
    let fields = expect_record(value, LINEAGE_TYPE, 4)?;
    Lineage::new(
        decode_lineage_kind(&fields[0])?,
        parse_revision_path(&fields[1], "lineage source")?,
        parse_revision_path(&fields[2], "lineage target")?,
        ProjectRevision::new(expect_u32(&fields[3], "lineage generation")?).map_err(as_corrupt)?,
    )
    .map_err(as_corrupt)
}

fn encode_lineage_kind(kind: LineageKind) -> Value {
    let variant = match kind {
        LineageKind::Supersedes => 0,
        LineageKind::Reopens => 1,
        LineageKind::Remediates => 2,
        LineageKind::SplitFrom => 3,
        LineageKind::MergedFrom => 4,
    };
    Value::Enum {
        type_name: "pisct.core.v1.lineage_kind".into(),
        variant,
    }
}

fn decode_lineage_kind(value: &Value) -> Result<LineageKind> {
    let Value::Enum { type_name, variant } = value else {
        return Err(corrupt("lineage kind must be a canonical enum"));
    };
    if type_name != "pisct.core.v1.lineage_kind" {
        return Err(corrupt("lineage kind has an unknown type"));
    }
    match variant {
        0 => Ok(LineageKind::Supersedes),
        1 => Ok(LineageKind::Reopens),
        2 => Ok(LineageKind::Remediates),
        3 => Ok(LineageKind::SplitFrom),
        4 => Ok(LineageKind::MergedFrom),
        _ => Err(corrupt("lineage kind has an unknown variant")),
    }
}

fn encode_candidate_reference(reference: CandidateReference) -> Value {
    record(
        CANDIDATE_REFERENCE_TYPE,
        vec![
            text(reference.project().to_string()),
            Value::U64(u64::from(reference.revision().get())),
        ],
    )
}

fn decode_candidate_reference(value: &Value) -> Result<CandidateReference> {
    let fields = expect_record(value, CANDIDATE_REFERENCE_TYPE, 2)?;
    Ok(CandidateReference::new(
        parse_project_path(&fields[0], "candidate project")?,
        ProjectRevision::new(expect_u32(&fields[1], "candidate revision")?).map_err(as_corrupt)?,
    ))
}

fn encode_candidate_delta(delta: &CandidateDelta) -> Value {
    record(
        CANDIDATE_DELTA_TYPE,
        vec![
            encode_revision_list(&delta.added),
            encode_revision_list(&delta.revised),
            encode_revision_list(&delta.removed),
            Value::Tuple(
                delta
                    .affected
                    .iter()
                    .map(|path| text(path.to_string()))
                    .collect(),
            ),
        ],
    )
}

fn decode_candidate_delta(value: &Value, project: ProjectPath) -> Result<CandidateDelta> {
    let fields = expect_record(value, CANDIDATE_DELTA_TYPE, 4)?;
    let added = decode_revision_list(&fields[0], project, "added revisions")?;
    let revised = decode_revision_list(&fields[1], project, "revised revisions")?;
    let removed = decode_revision_list(&fields[2], project, "removed revisions")?;
    let mut affected = Vec::new();
    let mut prior = None;
    for value in expect_tuple(&fields[3], "affected paths")? {
        let path = parse_planning_path(value, "affected path")?;
        require_strict_order(&mut prior, path, "affected paths")?;
        if path.project() != project {
            return Err(corrupt("affected path crosses project boundaries"));
        }
        affected.push(path);
    }
    let categories = added
        .iter()
        .chain(&revised)
        .chain(&removed)
        .map(|revision| revision.path())
        .collect::<Vec<_>>();
    if categories
        .iter()
        .enumerate()
        .any(|(index, path)| categories[index + 1..].contains(path))
    {
        return Err(corrupt(
            "candidate delta path appears in more than one change category",
        ));
    }
    Ok(CandidateDelta {
        added: added.into_boxed_slice(),
        revised: revised.into_boxed_slice(),
        removed: removed.into_boxed_slice(),
        affected: affected.into_boxed_slice(),
    })
}

fn encode_revision_list(revisions: &[RevisionPath]) -> Value {
    Value::Tuple(
        revisions
            .iter()
            .map(|revision| text(revision.to_string()))
            .collect(),
    )
}

fn decode_revision_list(
    value: &Value,
    project: ProjectPath,
    label: &str,
) -> Result<Vec<RevisionPath>> {
    let mut revisions = Vec::new();
    let mut prior = None;
    for value in expect_tuple(value, label)? {
        let revision = parse_revision_path(value, label)?;
        require_strict_order(&mut prior, revision, label)?;
        if revision.path().project() != project {
            return Err(corrupt(format!("{label} cross project boundaries")));
        }
        revisions.push(revision);
    }
    Ok(revisions)
}

fn encode_expanded_reference(reference: &ExpandedReference) -> Value {
    record(
        EXPANDED_REFERENCE_TYPE,
        vec![
            text(reference.name.as_str()),
            text(reference.target.to_string()),
            text(reference.heading.as_str()),
            text(reference.body.as_str()),
        ],
    )
}

fn decode_expanded_reference(value: &Value) -> Result<ExpandedReference> {
    let fields = expect_record(value, EXPANDED_REFERENCE_TYPE, 4)?;
    Ok(ExpandedReference {
        name: strict_reference_name(&fields[0], "expanded reference name")?,
        target: parse_locator(&fields[1], "expanded reference target")?,
        heading: strict_heading(&fields[2], "expanded reference heading")?,
        body: strict_markdown(&fields[3], "expanded reference body")?,
    })
}

fn encode_review_package(package: &PlanningReviewPackage) -> Value {
    record(
        REVIEW_PACKAGE_TYPE,
        vec![
            encode_candidate_reference(package.candidate),
            encode_optional_project_revision(package.basis),
            encode_candidate_delta(&package.delta),
            encode_package_documents(&package.before_documents),
            encode_package_documents(&package.documents),
            encode_package_git_scopes(&package.before_git_scopes),
            encode_package_git_scopes(&package.git_scopes),
            encode_dependencies(&package.before_dependencies.iter().copied().collect()),
            encode_dependencies(&package.dependencies.iter().copied().collect()),
            encode_lineage(&package.before_lineage.iter().copied().collect()),
            encode_lineage(&package.lineage.iter().copied().collect()),
            encode_expanded_references(&package.before_references),
            encode_expanded_references(&package.references),
            encode_source_basis(&package.before_source_basis),
            encode_source_basis(&package.source_basis),
            encode_live_owners(&package.active_conflicts),
        ],
    )
}

fn encode_live_owners(owners: &[LivePlanningOwner]) -> Value {
    Value::Tuple(
        owners
            .iter()
            .map(|owner| {
                let bytes = serde_json::to_vec(owner)
                    .expect("validated live-owner serialization is infallible");
                Value::Bytes(bytes)
            })
            .collect(),
    )
}

fn encode_git_scopes(scopes: &[GitScope]) -> Value {
    Value::Bytes(
        serde_json::to_vec(scopes).expect("validated Git-scope serialization is infallible"),
    )
}

fn decode_git_scopes(value: &Value) -> Result<Vec<GitScope>> {
    let Value::Bytes(bytes) = value else {
        return Err(corrupt("Git scopes are not canonical bytes"));
    };
    let scopes = serde_json::from_slice::<Vec<GitScope>>(bytes).map_err(|error| {
        CoreError::with_source(
            ErrorKind::CorruptState,
            Phase::Decode,
            "Git scopes are malformed",
            error,
        )
    })?;
    let normalized = normalize_scopes(scopes.clone()).map_err(as_corrupt)?;
    if normalized.as_ref() != scopes {
        return Err(corrupt("Git scopes are not canonically sorted"));
    }
    Ok(scopes)
}

fn encode_source_basis(basis: &SourceBasis) -> Value {
    Value::Bytes(
        serde_json::to_vec(basis).expect("validated source-basis serialization is infallible"),
    )
}

fn decode_source_basis(value: &Value) -> Result<SourceBasis> {
    let Value::Bytes(bytes) = value else {
        return Err(corrupt("source basis is not canonical bytes"));
    };
    serde_json::from_slice(bytes).map_err(|error| {
        CoreError::with_source(
            ErrorKind::CorruptState,
            Phase::Decode,
            "source basis is malformed",
            error,
        )
    })
}

fn encode_package_git_scopes(scopes: &[(RevisionPath, Box<[GitScope]>)]) -> Value {
    Value::Tuple(
        scopes
            .iter()
            .map(|(revision, scopes)| {
                Value::Tuple(vec![text(revision.to_string()), encode_git_scopes(scopes)])
            })
            .collect(),
    )
}

fn decode_package_git_scopes(
    value: &Value,
    project: ProjectPath,
) -> Result<Vec<(RevisionPath, Box<[GitScope]>)>> {
    let mut scopes = Vec::new();
    let mut prior = None;
    for value in expect_tuple(value, "planning-review Git scopes")? {
        let pair = expect_tuple(value, "planning-review Git-scope entry")?;
        if pair.len() != 2 {
            return Err(corrupt(
                "planning-review Git-scope entry has an unknown shape",
            ));
        }
        let revision = parse_revision_path(&pair[0], "planning-review Git-scope revision")?;
        require_strict_order(&mut prior, revision, "planning-review Git-scope revisions")?;
        if revision.path().project() != project {
            return Err(corrupt(
                "planning-review Git scopes cross project boundaries",
            ));
        }
        scopes.push((revision, decode_git_scopes(&pair[1])?.into_boxed_slice()));
    }
    Ok(scopes)
}

fn encode_candidate_git_scopes(scopes: &BTreeMap<PlanningPath, Box<[GitScope]>>) -> Value {
    Value::Tuple(
        scopes
            .iter()
            .map(|(path, scopes)| {
                Value::Tuple(vec![text(path.to_string()), encode_git_scopes(scopes)])
            })
            .collect(),
    )
}

fn decode_candidate_git_scopes(
    value: &Value,
    project: ProjectPath,
) -> Result<BTreeMap<PlanningPath, Box<[GitScope]>>> {
    let mut scopes = BTreeMap::new();
    let mut prior = None;
    for value in expect_tuple(value, "candidate Git scopes")? {
        let pair = expect_tuple(value, "candidate Git-scope entry")?;
        if pair.len() != 2 {
            return Err(corrupt("candidate Git-scope entry has an unknown shape"));
        }
        let path = parse_planning_path(&pair[0], "candidate Git-scope path")?;
        require_strict_order(&mut prior, path, "candidate Git-scope paths")?;
        if path.project() != project {
            return Err(corrupt("candidate Git scopes cross project boundaries"));
        }
        scopes.insert(path, decode_git_scopes(&pair[1])?.into_boxed_slice());
    }
    validate_project_scope_partition(scopes.values().flat_map(|values| values.iter()))
        .map_err(as_corrupt)?;
    Ok(scopes)
}

fn encode_package_documents(documents: &[(RevisionPath, PlanningDocument)]) -> Value {
    Value::Tuple(
        documents
            .iter()
            .map(|(revision, document)| {
                Value::Tuple(vec![text(revision.to_string()), encode_document(document)])
            })
            .collect(),
    )
}

fn encode_expanded_references(references: &[ExpandedReference]) -> Value {
    Value::Tuple(references.iter().map(encode_expanded_reference).collect())
}

fn decode_review_package(
    value: &Value,
    project: ProjectPath,
    limits: &CoreLimits,
) -> Result<PlanningReviewPackage> {
    let fields = expect_record(value, REVIEW_PACKAGE_TYPE, 16)?;
    let candidate = decode_candidate_reference(&fields[0])?;
    if candidate.project() != project {
        return Err(corrupt("review package crosses project boundaries"));
    }
    let basis = decode_optional_project_revision(&fields[1])?;
    let delta = decode_candidate_delta(&fields[2], project)?;
    let before_documents = decode_package_documents(&fields[3], project, limits)?;
    let documents = decode_package_documents(&fields[4], project, limits)?;
    let before_git_scopes = decode_package_git_scopes(&fields[5], project)?;
    let git_scopes = decode_package_git_scopes(&fields[6], project)?;
    let before_dependencies = decode_dependencies(&fields[7])?
        .into_iter()
        .collect::<Vec<_>>();
    let dependencies = decode_dependencies(&fields[8])?
        .into_iter()
        .collect::<Vec<_>>();
    let before_lineage = decode_lineage(&fields[9])?.into_iter().collect::<Vec<_>>();
    let lineage = decode_lineage(&fields[10])?.into_iter().collect::<Vec<_>>();
    let before_references = decode_expanded_references(&fields[11])?;
    let references = decode_expanded_references(&fields[12])?;
    let before_source_basis = decode_source_basis(&fields[13])?;
    let source_basis = decode_source_basis(&fields[14])?;
    let active_conflicts = decode_live_owners(&fields[15], project)?;
    let package = PlanningReviewPackage {
        candidate,
        basis,
        delta,
        before_documents: before_documents.into_boxed_slice(),
        documents: documents.into_boxed_slice(),
        before_git_scopes: before_git_scopes.into_boxed_slice(),
        git_scopes: git_scopes.into_boxed_slice(),
        before_dependencies: before_dependencies.into_boxed_slice(),
        dependencies: dependencies.into_boxed_slice(),
        before_lineage: before_lineage.into_boxed_slice(),
        lineage: lineage.into_boxed_slice(),
        before_references: before_references.into_boxed_slice(),
        references: references.into_boxed_slice(),
        before_source_basis,
        source_basis,
        active_conflicts: active_conflicts.into_boxed_slice(),
    };
    validate_review_package_context(&package)?;
    if review_package_bytes(&package) > limits.max_review_package_bytes() {
        return Err(corrupt(
            "persisted review package exceeds its storage limit",
        ));
    }
    Ok(package)
}

fn validate_review_package_context(package: &PlanningReviewPackage) -> Result<()> {
    let project = package.candidate().project();
    if package
        .basis()
        .is_some_and(|basis| basis >= package.candidate().revision())
        || !lineage_is_contextually_valid(
            package.before_lineage(),
            project,
            package.basis().map(ProjectRevision::get),
        )
        || !lineage_is_contextually_valid(
            package.lineage(),
            project,
            Some(package.candidate().revision().get()),
        )
        || package
            .before_lineage()
            .iter()
            .any(|edge| !package.lineage().contains(edge))
        || package.lineage().iter().any(|edge| {
            !package.before_lineage().contains(edge)
                && edge.established_in() != package.candidate().revision()
        })
    {
        return Err(corrupt(
            "planning review package lineage is noncanonical, future, cyclic, or temporally inconsistent",
        ));
    }

    let documents = package
        .before_documents()
        .iter()
        .chain(package.documents())
        .map(|(revision, _)| *revision)
        .collect::<BTreeSet<_>>();
    if package
        .before_dependencies()
        .iter()
        .chain(package.dependencies())
        .any(|edge| {
            !documents.contains(&edge.predecessor()) || !documents.contains(&edge.dependent())
        })
        || !revision_graph_is_acyclic(
            package
                .before_dependencies()
                .iter()
                .map(|edge| (edge.predecessor(), edge.dependent())),
        )
        || !revision_graph_is_acyclic(
            package
                .dependencies()
                .iter()
                .map(|edge| (edge.predecessor(), edge.dependent())),
        )
        || package
            .before_lineage()
            .iter()
            .chain(package.lineage())
            .any(|edge| !documents.contains(&edge.source()) || !documents.contains(&edge.target()))
    {
        return Err(corrupt(
            "planning review package relations require included immutable endpoint documents",
        ));
    }

    for (entries, basis, label) in [
        (
            package.before_git_scopes(),
            package.before_source_basis(),
            "prior",
        ),
        (package.git_scopes(), package.source_basis(), "candidate"),
    ] {
        let mut scopes = entries
            .iter()
            .flat_map(|(_, scopes)| scopes.iter().cloned())
            .collect::<Vec<_>>();
        scopes.sort();
        if !basis.scopes().eq(scopes.iter()) {
            return Err(corrupt(format!(
                "planning review package {label} source basis does not exactly cover its Git scopes"
            )));
        }
    }
    Ok(())
}

fn decode_live_owners(value: &Value, project: ProjectPath) -> Result<Vec<LivePlanningOwner>> {
    let mut owners = Vec::new();
    for value in expect_tuple(value, "planning-review active conflicts")? {
        let Value::Bytes(bytes) = value else {
            return Err(corrupt(
                "planning-review active conflict is not canonical bytes",
            ));
        };
        let owner = serde_json::from_slice::<LivePlanningOwner>(bytes).map_err(|error| {
            CoreError::with_source(
                ErrorKind::CorruptState,
                Phase::Decode,
                "planning-review active conflict is malformed",
                error,
            )
        })?;
        if owners.last().is_some_and(|prior| prior >= &owner) {
            return Err(corrupt(
                "planning-review active conflicts are not strictly sorted and unique",
            ));
        }
        owners.push(owner);
    }
    validate_live_owners(&owners, project).map_err(|error| {
        CoreError::with_source(
            ErrorKind::CorruptState,
            Phase::Decode,
            "planning-review active conflicts violate persisted invariants",
            error,
        )
    })?;
    Ok(owners)
}

fn decode_package_documents(
    value: &Value,
    project: ProjectPath,
    limits: &CoreLimits,
) -> Result<Vec<(RevisionPath, PlanningDocument)>> {
    let mut documents = Vec::new();
    let mut prior_revision = None;
    for value in expect_tuple(value, "review package documents")? {
        let pair = expect_tuple(value, "review package document")?;
        if pair.len() != 2 {
            return Err(corrupt("review package document has an unknown shape"));
        }
        let revision = parse_revision_path(&pair[0], "review package revision")?;
        require_strict_order(&mut prior_revision, revision, "review package documents")?;
        if revision.path().project() != project {
            return Err(corrupt(
                "review package document crosses project boundaries",
            ));
        }
        documents.push((revision, decode_document(&pair[1], limits)?));
    }
    Ok(documents)
}

fn decode_expanded_references(value: &Value) -> Result<Vec<ExpandedReference>> {
    let mut references = Vec::new();
    let mut prior_name = None::<ReferenceName>;
    for value in expect_tuple(value, "expanded references")? {
        let reference = decode_expanded_reference(value)?;
        if prior_name
            .as_ref()
            .is_some_and(|prior| prior >= reference.name())
        {
            return Err(corrupt(
                "expanded references must be strictly name-sorted and unique",
            ));
        }
        prior_name = Some(reference.name.clone());
        references.push(reference);
    }
    Ok(references)
}

pub(crate) fn encode_frozen_candidate(candidate: &PlanningCandidate) -> Value {
    record(
        FROZEN_CANDIDATE_TYPE,
        vec![
            encode_candidate_reference(candidate.reference),
            encode_optional_project_revision(candidate.basis),
            Value::U64(candidate.source_draft_revision.get()),
            encode_selection(&candidate.selection),
            encode_candidate_git_scopes(&candidate.git_scopes),
            encode_source_basis(&candidate.before_source_basis),
            encode_source_basis(&candidate.source_basis),
            encode_dependencies(&candidate.dependencies),
            encode_named_references(&candidate.references),
            encode_lineage(&candidate.lineage),
            encode_candidate_delta(&candidate.delta),
            encode_review_package(&candidate.package),
        ],
    )
}

pub(crate) fn decode_frozen_candidate(
    value: &Value,
    project: ProjectPath,
    documents: &BTreeMap<RevisionPath, PlanningDocument>,
    limits: &CoreLimits,
) -> Result<PlanningCandidate> {
    let fields = expect_record(value, FROZEN_CANDIDATE_TYPE, 12)?;
    let candidate = PlanningCandidate {
        reference: decode_candidate_reference(&fields[0])?,
        basis: decode_optional_project_revision(&fields[1])?,
        source_draft_revision: DraftRevision::new(expect_u64(
            &fields[2],
            "candidate source draft revision",
        )?)
        .map_err(as_corrupt)?,
        selection: decode_selection(&fields[3], project)?,
        git_scopes: decode_candidate_git_scopes(&fields[4], project)?,
        before_source_basis: decode_source_basis(&fields[5])?,
        source_basis: decode_source_basis(&fields[6])?,
        dependencies: decode_dependencies(&fields[7])?,
        references: decode_named_references(&fields[8])?,
        lineage: decode_lineage(&fields[9])?,
        delta: decode_candidate_delta(&fields[10], project)?,
        package: decode_review_package(&fields[11], project, limits)?,
        reviews: Vec::new(),
    };
    validate_candidate(&candidate, documents, limits)?;
    if encode_frozen_candidate(&candidate) != *value {
        return Err(corrupt("frozen candidate is not canonically encoded"));
    }
    Ok(candidate)
}

fn validate_resolved_snapshot(
    project: ProjectPath,
    selection: &BTreeMap<PlanningPath, RevisionPath>,
    dependencies: &BTreeSet<crate::model::Dependency>,
    references: &NamedReferenceSet,
    lineage: &BTreeSet<Lineage>,
    documents: &BTreeMap<RevisionPath, PlanningDocument>,
) -> Result<()> {
    if !selection.is_empty() && !selection.contains_key(&project.into()) {
        return Err(corrupt("resolved planning omits its project document"));
    }
    for (path, revision) in selection {
        if path.project() != project
            || revision.path() != *path
            || !documents.contains_key(revision)
        {
            return Err(corrupt(
                "resolved planning selection has a missing or mismatched document",
            ));
        }
        if let Some(parent) = path.parent()
            && !selection.contains_key(&parent)
        {
            return Err(corrupt("resolved planning path omits its selected parent"));
        }
    }
    let mut draft_dependencies = BTreeSet::new();
    for dependency in dependencies {
        if selection.get(&dependency.predecessor().path()) != Some(&dependency.predecessor())
            || selection.get(&dependency.dependent().path()) != Some(&dependency.dependent())
        {
            return Err(corrupt(
                "resolved dependency does not bind exact selected revisions",
            ));
        }
        draft_dependencies.insert(
            DraftDependency::new(
                dependency.predecessor().path(),
                dependency.dependent().path(),
            )
            .map_err(as_corrupt)?,
        );
    }
    validate_dependency_dag(&draft_dependencies).map_err(as_corrupt)?;
    for reference in references.as_slice() {
        let locator = reference.target();
        if selection.get(&locator.revision().path()) != Some(&locator.revision())
            || documents
                .get(&locator.revision())
                .and_then(|document| document.section(locator.clause()))
                .is_none()
        {
            return Err(corrupt(
                "resolved named reference does not bind a selected immutable clause",
            ));
        }
    }
    for edge in lineage {
        if edge.source().path().project() != project
            || edge.target().path().project() != project
            || !documents.contains_key(&edge.source())
            || !documents.contains_key(&edge.target())
        {
            return Err(corrupt(
                "lineage does not bind project-local immutable documents",
            ));
        }
    }
    validate_lineage_dag(lineage).map_err(as_corrupt)
}

fn validate_candidate(
    candidate: &PlanningCandidate,
    documents: &BTreeMap<RevisionPath, PlanningDocument>,
    limits: &CoreLimits,
) -> Result<()> {
    let project = candidate.reference.project();
    if candidate.selection.len() > limits.max_selected_entities_per_project() {
        return Err(corrupt("candidate selection exceeds its storage limit"));
    }
    validate_resolved_dependency_limits(&candidate.dependencies, limits)?;
    validate_resolved_snapshot(
        project,
        &candidate.selection,
        &candidate.dependencies,
        &candidate.references,
        &candidate.lineage,
        documents,
    )?;
    if candidate
        .git_scopes
        .keys()
        .copied()
        .collect::<BTreeSet<_>>()
        != candidate.selection.keys().copied().collect()
    {
        return Err(corrupt(
            "candidate Git-scope entries do not exactly cover its selection",
        ));
    }
    validate_project_scope_partition(candidate.git_scopes()).map_err(as_corrupt)?;
    let mut candidate_scopes = candidate.git_scopes().cloned().collect::<Vec<_>>();
    candidate_scopes.sort();
    if !candidate.source_basis.scopes().eq(candidate_scopes.iter()) {
        return Err(corrupt(
            "candidate source basis does not exactly cover its authored Git scopes",
        ));
    }
    if candidate
        .lineage
        .iter()
        .any(|edge| edge.established_in() > candidate.reference.revision())
    {
        return Err(corrupt("candidate contains future lineage evidence"));
    }
    if candidate.package.candidate != candidate.reference
        || candidate.package.basis != candidate.basis
        || candidate.package.delta != candidate.delta
    {
        return Err(corrupt("candidate and review package disagree"));
    }
    if candidate
        .package
        .dependencies
        .iter()
        .any(|edge| !candidate.dependencies.contains(edge))
        || candidate
            .package
            .lineage
            .iter()
            .any(|edge| !candidate.lineage.contains(edge))
    {
        return Err(corrupt(
            "review package contains relations outside the candidate",
        ));
    }
    if candidate.dependencies.iter().any(|edge| {
        (candidate
            .delta
            .affected
            .contains(&edge.predecessor().path())
            || candidate.delta.affected.contains(&edge.dependent().path()))
            && !candidate.package.dependencies.contains(edge)
    }) || candidate.lineage.iter().any(|edge| {
        (candidate.delta.affected.contains(&edge.source().path())
            || candidate.delta.affected.contains(&edge.target().path()))
            && !candidate.package.lineage.contains(edge)
    }) {
        return Err(corrupt(
            "review package omits an affected candidate relation",
        ));
    }
    for (revision, document) in candidate
        .package
        .before_documents()
        .iter()
        .chain(candidate.package.documents())
    {
        if documents.get(revision) != Some(document) {
            return Err(corrupt(
                "review package document differs from immutable history",
            ));
        }
    }
    let package_scope_revisions = candidate
        .package
        .git_scopes()
        .iter()
        .map(|(revision, scopes)| (*revision, scopes.as_ref()))
        .collect::<BTreeMap<_, _>>();
    let package_scopes = candidate
        .package
        .git_scopes()
        .iter()
        .flat_map(|(_, scopes)| scopes.iter().cloned())
        .collect::<Vec<_>>();
    if candidate
        .source_basis
        .subset(&package_scopes)
        .map_err(as_corrupt)?
        != candidate.package.source_basis
    {
        return Err(corrupt(
            "review package source basis does not exactly match its frozen Git scopes",
        ));
    }
    let package_before_scopes = candidate
        .package
        .before_git_scopes()
        .iter()
        .flat_map(|(_, scopes)| scopes.iter().cloned())
        .collect::<Vec<_>>();
    if candidate
        .before_source_basis
        .subset(&package_before_scopes)
        .map_err(as_corrupt)?
        != candidate.package.before_source_basis
    {
        return Err(corrupt(
            "review package prior source basis does not exactly match its frozen Git scopes",
        ));
    }
    if candidate.package.documents().iter().any(|(revision, _)| {
        candidate.git_scopes_for(revision.path()) != package_scope_revisions.get(revision).copied()
    }) || package_scope_revisions.len() != candidate.package.documents().len()
    {
        return Err(corrupt(
            "review package Git scopes do not exactly match candidate documents",
        ));
    }
    if candidate.package.references.len() != candidate.references.len() {
        return Err(corrupt(
            "review package does not fully expand named references",
        ));
    }
    for (expanded, named) in candidate
        .package
        .references
        .iter()
        .zip(candidate.references.as_slice())
    {
        let section = documents
            .get(&named.target().revision())
            .and_then(|document| document.section(named.target().clause()))
            .ok_or_else(|| corrupt("expanded reference target is unavailable"))?;
        if expanded.name() != named.name()
            || expanded.target() != named.target()
            || expanded.heading() != section.heading()
            || expanded.body() != section.body()
        {
            return Err(corrupt("expanded reference content is not exact"));
        }
    }
    for expanded in candidate.package.before_references() {
        let section = documents
            .get(&expanded.target().revision())
            .and_then(|document| document.section(expanded.target().clause()))
            .ok_or_else(|| corrupt("prior expanded reference target is unavailable"))?;
        if expanded.heading() != section.heading() || expanded.body() != section.body() {
            return Err(corrupt("prior expanded reference content is not exact"));
        }
    }
    validate_candidate_reviews(candidate)?;
    for revision in candidate.delta.added.iter().chain(&candidate.delta.revised) {
        if candidate.selection.get(&revision.path()) != Some(revision) {
            return Err(corrupt(
                "candidate delta addition or revision is not selected",
            ));
        }
    }
    if candidate
        .delta
        .removed
        .iter()
        .any(|revision| candidate.selection.contains_key(&revision.path()))
    {
        return Err(corrupt("candidate delta removal remains selected"));
    }
    Ok(())
}

fn validate_resolved_dependency_limits(
    dependencies: &BTreeSet<crate::model::Dependency>,
    limits: &CoreLimits,
) -> Result<()> {
    let mut per_dependent = BTreeMap::<PlanningPath, usize>::new();
    let mut per_local_graph = BTreeMap::<PlanningPath, usize>::new();
    for dependency in dependencies {
        let dependent = dependency.dependent().path();
        let dependent_count = per_dependent.entry(dependent).or_default();
        *dependent_count += 1;
        if *dependent_count > limits.max_dependencies_per_entity() {
            return Err(corrupt("candidate per-entity dependency limit is exceeded"));
        }
        let boundary = dependent
            .parent()
            .ok_or_else(|| corrupt("candidate dependency has no local graph boundary"))?;
        let graph_count = per_local_graph.entry(boundary).or_default();
        *graph_count += 1;
        if *graph_count > limits.max_sequence_edges() {
            return Err(corrupt(
                "candidate local dependency graph limit is exceeded",
            ));
        }
    }
    Ok(())
}

fn validate_candidate_reviews(candidate: &PlanningCandidate) -> Result<()> {
    let review_target = candidate
        .selection
        .get(&candidate.reference.project().into())
        .copied()
        .ok_or_else(|| corrupt("candidate has no project review target"))?;
    let mut prior_attempt = None;
    let mut accepted_seen = false;
    for review in &candidate.reviews {
        if review.candidate != candidate.reference
            || review.decision.attempt().revision() != review_target
        {
            return Err(corrupt(
                "planning review evidence targets another candidate",
            ));
        }
        if review
            .decision()
            .findings()
            .iter()
            .any(|finding| !candidate_has_review_subject(candidate, finding.subject()))
        {
            return Err(corrupt(
                "planning review finding subject is outside the frozen review package",
            ));
        }
        let attempt = review.decision.attempt().attempt();
        require_strict_order(&mut prior_attempt, attempt, "planning review attempts")?;
        if accepted_seen {
            return Err(corrupt(
                "planning review evidence follows an accepted verdict",
            ));
        }
        accepted_seen = review.verdict() == ReviewVerdict::Accepted;
    }
    Ok(())
}

fn candidate_has_review_subject(candidate: &PlanningCandidate, subject: RevisionPath) -> bool {
    candidate
        .package
        .before_documents()
        .iter()
        .chain(candidate.package.documents())
        .any(|(revision, _)| *revision == subject)
}

fn as_corrupt(error: impl std::error::Error + Send + Sync + 'static) -> CoreError {
    let message = error.to_string();
    CoreError::with_source(ErrorKind::CorruptState, Phase::Decode, message, error)
}

fn move_subtree(
    plan: &DraftPlan,
    source: PlanningPath,
    destination: PlanningPath,
    limits: &CoreLimits,
) -> Result<DraftPlan> {
    if !plan.entities.contains_key(&source) {
        return Err(not_found("source subtree does not exist"));
    }
    if plan.entities.contains_key(&destination) {
        return Err(conflict("destination path is already selected"));
    }
    if let Some(parent) = destination.parent()
        && !plan.entities.contains_key(&parent)
    {
        return Err(invalid("destination parent is not selected"));
    }

    let mut remapped = BTreeMap::new();
    for path in plan.entities.keys().copied() {
        let target = if path == source || path.is_descendant_of(source) {
            rebase_path(path, source, destination)?
        } else {
            path
        };
        if remapped.insert(path, target).is_some() {
            return Err(corrupt("duplicate draft path during subtree move"));
        }
    }
    let mut entities = plan
        .entities
        .iter()
        .map(|(path, document)| {
            DraftEntity::scoped(
                remapped[path],
                document.clone(),
                plan.git_scopes
                    .get(path)
                    .expect("draft scopes exactly cover entities")
                    .to_vec(),
            )
        })
        .collect::<Result<Vec<_>>>()?;
    entities.sort_by_key(DraftEntity::path);
    if entities
        .windows(2)
        .any(|pair| pair[0].path() == pair[1].path())
    {
        return Err(conflict("moved subtree collides with an existing path"));
    }
    let mut dependencies = plan
        .dependencies
        .iter()
        .map(|dependency| {
            DraftDependency::new(
                remapped[&dependency.predecessor],
                remapped[&dependency.dependent],
            )
        })
        .collect::<Result<Vec<_>>>()?;
    dependencies.sort();
    let mut references = plan
        .references
        .iter()
        .map(|reference| {
            DraftReference::new(
                reference.name.clone(),
                remapped[&reference.target],
                reference.clause.clone(),
            )
        })
        .collect::<Vec<_>>();
    references.sort_by(|left, right| left.name.cmp(&right.name));
    let mut lineage = plan
        .lineage
        .iter()
        .map(|edge| {
            DraftLineage::new(
                edge.kind,
                remapped.get(&edge.source).copied().unwrap_or(edge.source),
                remapped.get(&edge.target).copied().unwrap_or(edge.target),
            )
        })
        .collect::<Result<Vec<_>>>()?;
    lineage.sort();
    DraftPlan::new(
        plan.project,
        entities,
        dependencies,
        references,
        lineage,
        limits,
    )
}

fn rebase_path(
    path: PlanningPath,
    source: PlanningPath,
    destination: PlanningPath,
) -> Result<PlanningPath> {
    if path == source {
        return Ok(destination);
    }
    let source_text = source.to_string();
    let path_text = path.to_string();
    let suffix = path_text
        .strip_prefix(&source_text)
        .ok_or_else(|| corrupt("subtree descendant did not share its source prefix"))?;
    format!("{destination}{suffix}")
        .parse()
        .map_err(|error| invalid(format!("rebased path is invalid: {error}")))
}

fn resolve_dependencies(
    authored: &BTreeSet<DraftDependency>,
    selection: &BTreeMap<PlanningPath, RevisionPath>,
) -> Result<BTreeSet<crate::model::Dependency>> {
    authored
        .iter()
        .map(|dependency| {
            let predecessor = selection
                .get(&dependency.predecessor)
                .copied()
                .ok_or_else(|| corrupt("dependency predecessor was not selected"))?;
            let dependent = selection
                .get(&dependency.dependent)
                .copied()
                .ok_or_else(|| corrupt("dependency dependent was not selected"))?;
            crate::model::Dependency::new(predecessor, dependent)
        })
        .collect()
}

fn resolve_references(
    authored: &[DraftReference],
    selection: &BTreeMap<PlanningPath, RevisionPath>,
    documents: &BTreeMap<PlanningPath, PlanningDocument>,
) -> Result<NamedReferenceSet> {
    let mut resolved = Vec::with_capacity(authored.len());
    for reference in authored {
        let revision = selection
            .get(&reference.target)
            .copied()
            .ok_or_else(|| corrupt("reference target was not selected"))?;
        let document = documents
            .get(&reference.target)
            .ok_or_else(|| corrupt("reference target document is missing"))?;
        if document.section(&reference.clause).is_none() {
            return Err(invalid("reference target clause no longer exists"));
        }
        resolved.push(NamedReference::new(
            reference.name.clone(),
            RevisionLocator::new(revision, reference.clause.clone()),
        ));
    }
    NamedReferenceSet::new(resolved)
        .map_err(|error| document_error("invalid named references", error))
}

fn resolve_lineage(
    authored: &BTreeSet<DraftLineage>,
    accepted: &BTreeMap<PlanningPath, RevisionPath>,
    candidate: &BTreeMap<PlanningPath, RevisionPath>,
    existing: &BTreeSet<Lineage>,
    established_in: ProjectRevision,
) -> Result<BTreeSet<Lineage>> {
    let mut result = existing.clone();
    let explicitly_related = authored
        .iter()
        .filter(|edge| matches!(edge.kind, LineageKind::Supersedes | LineageKind::Reopens))
        .map(|edge| edge.target)
        .collect::<BTreeSet<_>>();

    for (path, prior) in accepted {
        let Some(next) = candidate.get(path) else {
            continue;
        };
        if prior != next && !explicitly_related.contains(path) {
            result.insert(Lineage::new(
                LineageKind::Supersedes,
                *prior,
                *next,
                established_in,
            )?);
        }
    }
    for edge in authored {
        let source = accepted
            .get(&edge.source)
            .copied()
            .ok_or_else(|| invalid("lineage source must be an accepted revision"))?;
        let target = candidate
            .get(&edge.target)
            .copied()
            .ok_or_else(|| invalid("lineage target must be selected by the candidate"))?;
        if source == target {
            return Err(invalid("lineage must bind distinct immutable revisions"));
        }
        result.insert(Lineage::new(edge.kind, source, target, established_in)?);
    }
    Ok(result)
}

fn validate_dependency_dag(edges: &BTreeSet<DraftDependency>) -> Result<()> {
    let adjacency = edges.iter().fold(
        BTreeMap::<PlanningPath, BTreeSet<PlanningPath>>::new(),
        |mut graph, edge| {
            graph
                .entry(edge.predecessor)
                .or_default()
                .insert(edge.dependent);
            graph.entry(edge.dependent).or_default();
            graph
        },
    );
    validate_acyclic(&adjacency, "planning dependency graph contains a cycle")
}

fn validate_lineage_dag(edges: &BTreeSet<Lineage>) -> Result<()> {
    let adjacency = edges.iter().fold(
        BTreeMap::<RevisionPath, BTreeSet<RevisionPath>>::new(),
        |mut graph, edge| {
            graph
                .entry(edge.source())
                .or_default()
                .insert(edge.target());
            graph.entry(edge.target()).or_default();
            graph
        },
    );
    validate_acyclic(&adjacency, "planning lineage graph contains a cycle")
}

fn validate_acyclic<T: Copy + Ord>(
    adjacency: &BTreeMap<T, BTreeSet<T>>,
    message: &'static str,
) -> Result<()> {
    let mut in_degree = adjacency
        .keys()
        .copied()
        .map(|node| (node, 0_usize))
        .collect::<BTreeMap<_, _>>();
    for successors in adjacency.values() {
        for successor in successors {
            let degree = in_degree.entry(*successor).or_default();
            *degree += 1;
        }
    }

    let mut ready = in_degree
        .iter()
        .filter_map(|(node, degree)| (*degree == 0).then_some(*node))
        .collect::<BTreeSet<_>>();
    let mut removed = 0_usize;
    while let Some(node) = ready.pop_first() {
        removed += 1;
        let Some(successors) = adjacency.get(&node) else {
            continue;
        };
        for successor in successors {
            let degree = in_degree.get_mut(successor).ok_or_else(|| {
                corrupt("acyclic graph target is missing from its in-degree index")
            })?;
            *degree = degree
                .checked_sub(1)
                .ok_or_else(|| corrupt("acyclic graph in-degree underflowed"))?;
            if *degree == 0 {
                ready.insert(*successor);
            }
        }
    }

    if removed != in_degree.len() {
        Err(invalid(message))
    } else {
        Ok(())
    }
}

fn derive_semantic_changes(
    current: &ProjectPlanning,
    draft: &DraftPlan,
) -> Result<BTreeSet<PlanningPath>> {
    let mut changed = BTreeSet::new();
    for (path, document) in &draft.entities {
        match current.accepted.get(path) {
            None => {
                changed.insert(*path);
            }
            Some(revision) if current.documents.get(revision) != Some(document) => {
                changed.insert(*path);
            }
            Some(_) if current.accepted_git_scopes_for(*path) != draft.git_scopes_for(*path) => {
                changed.insert(*path);
            }
            Some(_) => {}
        }
    }
    for path in current.accepted.keys() {
        if !draft.entities.contains_key(path) {
            changed.insert(*path);
        }
    }

    let old_dependencies = current
        .accepted_dependencies
        .iter()
        .map(|edge| DraftDependency::new(edge.predecessor().path(), edge.dependent().path()))
        .collect::<Result<BTreeSet<_>>>()?;
    for edge in old_dependencies.symmetric_difference(&draft.dependencies) {
        // A dependency is part of the dependent's semantics. Adding or
        // removing it must not mutate that meaning under the same path V.
        changed.insert(edge.dependent);
    }

    let old_references = current
        .accepted_references
        .as_slice()
        .iter()
        .map(|reference| {
            (
                reference.name().clone(),
                reference.target().revision().path(),
                reference.target().clause().clone(),
            )
        })
        .collect::<BTreeSet<_>>();
    let new_references = draft
        .references
        .iter()
        .map(|reference| {
            (
                reference.name.clone(),
                reference.target,
                reference.clause.clone(),
            )
        })
        .collect::<BTreeSet<_>>();
    if old_references != new_references {
        changed.insert(current.project.into());
    }
    for edge in &draft.lineage {
        // The target owns an authored lineage relation; the immutable source
        // retains its prior meaning.
        changed.insert(edge.target);
    }

    let all_dependencies = old_dependencies
        .union(&draft.dependencies)
        .copied()
        .collect::<BTreeSet<_>>();
    loop {
        let before = changed.len();
        for edge in &all_dependencies {
            if changed.contains(&edge.predecessor) {
                changed.insert(edge.dependent);
            }
        }
        if changed.len() == before {
            break;
        }
    }
    Ok(changed)
}

fn derive_affected(
    direct_changes: &BTreeSet<PlanningPath>,
    old_dependencies: &BTreeSet<crate::model::Dependency>,
    new_dependencies: &BTreeSet<crate::model::Dependency>,
    old_references: &NamedReferenceSet,
    new_references: &NamedReferenceSet,
    old_lineage: &BTreeSet<Lineage>,
    new_lineage: &BTreeSet<Lineage>,
) -> Vec<PlanningPath> {
    let mut affected = direct_changes.clone();
    for dependency in old_dependencies.symmetric_difference(new_dependencies) {
        affected.insert(dependency.predecessor().path());
        affected.insert(dependency.dependent().path());
    }
    for reference in old_references.as_slice() {
        match new_references.get(reference.name()) {
            Some(target)
                if target.revision().path() == reference.target().revision().path()
                    && target.clause() == reference.target().clause() => {}
            _ => {
                affected.insert(reference.target().revision().path());
            }
        }
    }
    for reference in new_references.as_slice() {
        match old_references.get(reference.name()) {
            Some(target)
                if target.revision().path() == reference.target().revision().path()
                    && target.clause() == reference.target().clause() => {}
            _ => {
                affected.insert(reference.target().revision().path());
            }
        }
    }
    for edge in old_lineage.symmetric_difference(new_lineage) {
        let target = edge.target().path();
        if edge.source().path() != target || direct_changes.contains(&target) {
            // A lineage relation changes the target's lifecycle meaning. Its
            // immutable source is review evidence, not a newly selected
            // lifecycle authority. `build_review_package` closes the affected
            // set over lineage endpoints separately, so the reviewer still
            // receives both sides without rebinding completed source work.
            affected.insert(target);
        }
    }
    loop {
        let before = affected.len();
        for edge in old_dependencies.union(new_dependencies) {
            if affected.contains(&edge.predecessor().path()) {
                affected.insert(edge.dependent().path());
            }
        }
        if affected.len() == before {
            break;
        }
    }
    affected.into_iter().collect()
}

/// Authored scopes form a project-wide partition. Rejecting overlap keeps one
/// deterministic semantic owner for every repository path; no broader scope
/// silently shadows a narrower declaration.
fn validate_project_scope_partition<'a>(scopes: impl Iterator<Item = &'a GitScope>) -> Result<()> {
    let scopes = scopes.collect::<Vec<_>>();
    for (index, scope) in scopes.iter().enumerate() {
        if scopes
            .iter()
            .skip(index + 1)
            .any(|other| scope.intersects(other))
        {
            return Err(invalid(
                "authored Git scopes must not overlap anywhere in one project selection",
            ));
        }
    }
    Ok(())
}

struct ReviewPackageInput<'a> {
    candidate: CandidateReference,
    basis: Option<ProjectRevision>,
    delta: &'a CandidateDelta,
    before_selection: &'a BTreeMap<PlanningPath, RevisionPath>,
    immutable_documents: &'a BTreeMap<RevisionPath, PlanningDocument>,
    selection: &'a BTreeMap<PlanningPath, RevisionPath>,
    authored_documents: &'a BTreeMap<PlanningPath, PlanningDocument>,
    before_git_scopes: &'a BTreeMap<PlanningPath, Box<[GitScope]>>,
    git_scopes: &'a BTreeMap<PlanningPath, Box<[GitScope]>>,
    before_dependencies: &'a BTreeSet<crate::model::Dependency>,
    dependencies: &'a BTreeSet<crate::model::Dependency>,
    before_lineage: &'a BTreeSet<Lineage>,
    lineage: &'a BTreeSet<Lineage>,
    before_references: &'a NamedReferenceSet,
    references: &'a NamedReferenceSet,
    live_owners: &'a [LivePlanningOwner],
    before_source_basis: SourceBasis,
    source_basis: SourceBasis,
    limits: &'a CoreLimits,
}

fn build_review_package(input: ReviewPackageInput<'_>) -> Result<PlanningReviewPackage> {
    let ReviewPackageInput {
        candidate,
        basis,
        delta,
        before_selection,
        immutable_documents,
        selection,
        authored_documents,
        before_git_scopes,
        git_scopes,
        before_dependencies,
        dependencies,
        before_lineage,
        lineage,
        before_references,
        references,
        live_owners,
        before_source_basis,
        source_basis,
        limits,
    } = input;
    validate_live_owners(live_owners, candidate.project())?;
    let mut included = delta.affected.iter().copied().collect::<BTreeSet<_>>();
    for reference in before_references
        .as_slice()
        .iter()
        .chain(references.as_slice())
    {
        included.insert(reference.target().revision().path());
    }
    loop {
        let before = included.len();
        let current = included.clone();
        for path in current {
            let mut parent = path.parent();
            while let Some(path) = parent {
                included.insert(path);
                parent = path.parent();
            }
        }
        for edge in before_dependencies.union(dependencies) {
            let predecessor = edge.predecessor().path();
            let dependent = edge.dependent().path();
            if included.contains(&predecessor) || included.contains(&dependent) {
                included.insert(predecessor);
                included.insert(dependent);
            }
        }
        for edge in before_lineage.union(lineage) {
            let source = edge.source().path();
            let target = edge.target().path();
            if included.contains(&source) || included.contains(&target) {
                included.insert(source);
                included.insert(target);
            }
        }
        if included.len() == before {
            break;
        }
    }

    let before_dependencies = before_dependencies
        .iter()
        .filter(|edge| {
            included.contains(&edge.predecessor().path())
                || included.contains(&edge.dependent().path())
        })
        .copied()
        .collect::<Vec<_>>();
    let dependencies = dependencies
        .iter()
        .filter(|edge| {
            included.contains(&edge.predecessor().path())
                || included.contains(&edge.dependent().path())
        })
        .copied()
        .collect::<Vec<_>>();
    let before_lineage = before_lineage
        .iter()
        .filter(|edge| {
            included.contains(&edge.source().path()) || included.contains(&edge.target().path())
        })
        .copied()
        .collect::<Vec<_>>();
    let lineage = lineage
        .iter()
        .filter(|edge| {
            included.contains(&edge.source().path()) || included.contains(&edge.target().path())
        })
        .copied()
        .collect::<Vec<_>>();
    let lineage_endpoints = before_lineage
        .iter()
        .chain(&lineage)
        .flat_map(|edge| [edge.source(), edge.target()])
        .collect::<BTreeSet<_>>();
    let review_before_scopes = included
        .iter()
        .filter_map(|path| before_git_scopes.get(path))
        .flat_map(|scopes| scopes.iter().cloned())
        .collect::<Vec<_>>();
    let review_scopes = included
        .iter()
        .filter_map(|path| git_scopes.get(path))
        .flat_map(|scopes| scopes.iter().cloned())
        .collect::<Vec<_>>();
    let mut package = PlanningReviewPackage {
        candidate,
        basis,
        delta: delta.clone(),
        before_documents: Box::new([]),
        documents: Box::new([]),
        before_git_scopes: Box::new([]),
        git_scopes: Box::new([]),
        before_dependencies: before_dependencies.into_boxed_slice(),
        dependencies: dependencies.into_boxed_slice(),
        before_lineage: before_lineage.into_boxed_slice(),
        lineage: lineage.into_boxed_slice(),
        before_references: Box::new([]),
        references: Box::new([]),
        before_source_basis: before_source_basis.subset(&review_before_scopes)?,
        source_basis: source_basis.subset(&review_scopes)?,
        active_conflicts: affected_blockers(delta.affected(), live_owners).into_boxed_slice(),
    };
    // An empty collection has the same canonical tag/count framing as a
    // populated collection. Each subsequently admitted entry therefore adds
    // exactly its canonical payload bytes to this complete metadata baseline.
    let mut budget = review_package_bytes(&package);
    ensure_review_package_budget(budget, limits)?;
    package.before_references =
        expand_immutable_references(before_references, immutable_documents, &mut budget, limits)?
            .into_boxed_slice();
    package.references =
        expand_authored_references(references, authored_documents, &mut budget, limits)?
            .into_boxed_slice();

    let mut before_documents = Vec::new();
    let mut documents = Vec::new();
    let mut frozen_before_scopes = Vec::new();
    let mut frozen_scopes = Vec::new();
    for path in &included {
        if let Some(revision) = before_selection.get(path) {
            let document = immutable_documents
                .get(revision)
                .ok_or_else(|| corrupt("accepted review document is missing"))?;
            admit_review_package_entry(
                &mut budget,
                &Value::Tuple(vec![text(revision.to_string()), encode_document(document)]),
                limits,
            )?;
            before_documents.push((*revision, document.clone()));
            let scopes = before_git_scopes
                .get(path)
                .ok_or_else(|| corrupt("accepted review Git scopes are missing"))?
                .clone();
            admit_review_package_entry(
                &mut budget,
                &Value::Tuple(vec![text(revision.to_string()), encode_git_scopes(&scopes)]),
                limits,
            )?;
            frozen_before_scopes.push((*revision, scopes));
        }
        if let Some(revision) = selection.get(path) {
            let document = authored_documents
                .get(path)
                .ok_or_else(|| corrupt("candidate review document is missing"))?;
            admit_review_package_entry(
                &mut budget,
                &Value::Tuple(vec![text(revision.to_string()), encode_document(document)]),
                limits,
            )?;
            documents.push((*revision, document.clone()));
            let scopes = git_scopes
                .get(path)
                .ok_or_else(|| corrupt("candidate review Git scopes are missing"))?
                .clone();
            admit_review_package_entry(
                &mut budget,
                &Value::Tuple(vec![text(revision.to_string()), encode_git_scopes(&scopes)]),
                limits,
            )?;
            frozen_scopes.push((*revision, scopes));
        }
    }

    let mut packaged_revisions = before_documents
        .iter()
        .chain(&documents)
        .map(|(revision, _)| *revision)
        .collect::<BTreeSet<_>>();
    for revision in lineage_endpoints {
        if packaged_revisions.insert(revision) {
            let document = immutable_documents
                .get(&revision)
                .ok_or_else(|| corrupt("lineage endpoint document is missing"))?;
            admit_review_package_entry(
                &mut budget,
                &Value::Tuple(vec![text(revision.to_string()), encode_document(document)]),
                limits,
            )?;
            before_documents.push((revision, document.clone()));
        }
    }
    before_documents.sort_by_key(|(revision, _)| *revision);

    package.before_documents = before_documents.into_boxed_slice();
    package.documents = documents.into_boxed_slice();
    package.before_git_scopes = frozen_before_scopes.into_boxed_slice();
    package.git_scopes = frozen_scopes.into_boxed_slice();
    validate_review_package_context(&package)?;
    if review_package_bytes(&package) != budget {
        return Err(corrupt(
            "planning review package budget disagrees with canonical encoding",
        ));
    }
    Ok(package)
}

fn expand_immutable_references(
    references: &NamedReferenceSet,
    documents: &BTreeMap<RevisionPath, PlanningDocument>,
    budget: &mut usize,
    limits: &CoreLimits,
) -> Result<Vec<ExpandedReference>> {
    let mut expanded = Vec::with_capacity(references.len());
    for reference in references.as_slice() {
        let section = documents
            .get(&reference.target().revision())
            .and_then(|document| document.section(reference.target().clause()))
            .ok_or_else(|| corrupt("accepted reference cannot be expanded"))?;
        let item = ExpandedReference {
            name: reference.name().clone(),
            target: reference.target().clone(),
            heading: section.heading().clone(),
            body: section.body().clone(),
        };
        admit_review_package_entry(budget, &encode_expanded_reference(&item), limits)?;
        expanded.push(item);
    }
    Ok(expanded)
}

fn expand_authored_references(
    references: &NamedReferenceSet,
    documents: &BTreeMap<PlanningPath, PlanningDocument>,
    budget: &mut usize,
    limits: &CoreLimits,
) -> Result<Vec<ExpandedReference>> {
    let mut expanded = Vec::with_capacity(references.len());
    for reference in references.as_slice() {
        let section = documents
            .get(&reference.target().revision().path())
            .and_then(|document| document.section(reference.target().clause()))
            .ok_or_else(|| corrupt("resolved reference cannot be expanded"))?;
        let item = ExpandedReference {
            name: reference.name().clone(),
            target: reference.target().clone(),
            heading: section.heading().clone(),
            body: section.body().clone(),
        };
        admit_review_package_entry(budget, &encode_expanded_reference(&item), limits)?;
        expanded.push(item);
    }
    Ok(expanded)
}

fn review_package_bytes(package: &PlanningReviewPackage) -> usize {
    encode_review_package(package).encode().len()
}

fn admit_review_package_entry(
    budget: &mut usize,
    entry: &Value,
    limits: &CoreLimits,
) -> Result<()> {
    let header_bytes = Value::Bool(false)
        .encode()
        .len()
        .checked_sub(2)
        .ok_or_else(|| corrupt("canonical value header is malformed"))?;
    let entry_bytes = entry
        .encode()
        .len()
        .checked_sub(header_bytes)
        .ok_or_else(|| corrupt("canonical value entry is malformed"))?;
    *budget = budget
        .checked_add(entry_bytes)
        .ok_or_else(|| resource_limit("planning review package byte count overflowed"))?;
    ensure_review_package_budget(*budget, limits)
}

fn ensure_review_package_budget(bytes: usize, limits: &CoreLimits) -> Result<()> {
    if bytes > limits.max_review_package_bytes() {
        Err(resource_limit(
            "planning review package byte limit exceeded",
        ))
    } else {
        Ok(())
    }
}

fn affected_blockers(
    affected: &[PlanningPath],
    live_owners: &[LivePlanningOwner],
) -> Vec<LivePlanningOwner> {
    live_owners
        .iter()
        .copied()
        .filter(|owner| {
            affected.iter().any(|affected| {
                let owned = owner.revision().path();
                owned == *affected
                    || affected.is_descendant_of(owned)
                    || owned.is_descendant_of(*affected)
            })
        })
        .collect()
}

fn validate_live_owners(owners: &[LivePlanningOwner], project: ProjectPath) -> Result<()> {
    if owners.windows(2).any(|pair| pair[0] >= pair[1]) {
        return Err(invalid("live owners must be strictly sorted and unique"));
    }
    if owners
        .iter()
        .any(|owner| owner.revision().path().project() != project)
    {
        return Err(invalid("live owner cannot cross project boundaries"));
    }
    Ok(())
}

fn allocate_path_version(
    path: PlanningPath,
    versions: &mut BTreeMap<PlanningPath, PathVersion>,
) -> Result<RevisionPath> {
    let version = match versions.get(&path).copied() {
        None => PathVersion::INITIAL,
        Some(current) => current
            .checked_next()
            .ok_or_else(|| resource_limit("path revision range exhausted"))?,
    };
    versions.insert(path, version);
    Ok(RevisionPath::new(path, version))
}

fn next_project_revision(current: Option<ProjectRevision>) -> Result<ProjectRevision> {
    match current {
        None => Ok(ProjectRevision::INITIAL),
        Some(current) => current
            .checked_next()
            .ok_or_else(|| resource_limit("project revision range exhausted")),
    }
}

fn next_draft_revision(current: DraftRevision) -> Result<DraftRevision> {
    current
        .checked_next()
        .ok_or_else(|| resource_limit("draft revision range exhausted"))
}

fn next_optional_draft_revision(current: Option<DraftRevision>) -> Result<DraftRevision> {
    match current {
        None => Ok(DraftRevision::INITIAL),
        Some(current) => next_draft_revision(current),
    }
}

fn require_next_draft_revision(
    prior: Option<DraftRevision>,
    current: DraftRevision,
    label: &str,
) -> Result<()> {
    let expected = match prior {
        None => DraftRevision::INITIAL,
        Some(prior) => prior
            .checked_next()
            .ok_or_else(|| corrupt("draft revision history overflowed"))?,
    };
    if current != expected {
        return Err(corrupt(format!(
            "{label} is not a contiguous project-wide draft revision"
        )));
    }
    Ok(())
}

fn validate_draft_revision(
    draft: &ProjectDraft,
    project: ProjectPath,
    accepted: Option<ProjectRevision>,
    limits: &CoreLimits,
) -> Result<()> {
    if draft.plan.project != project {
        return Err(corrupt("retained draft crosses project boundaries"));
    }
    if draft.base > accepted {
        return Err(corrupt("draft basis is newer than accepted planning"));
    }
    draft.plan.validate(limits).map_err(as_corrupt)
}

fn validate_draft_disposition(
    entry: &DraftHistory,
    drafts: &BTreeMap<DraftRevision, &ProjectDraft>,
    candidates: &[CandidateHistory],
) -> Result<()> {
    let prior = &entry.draft;
    let immediate_next = || {
        prior
            .revision
            .checked_next()
            .ok_or_else(|| corrupt("draft transition overflowed its revision range"))
    };
    match entry.disposition {
        DraftDisposition::Replaced(replacement) => {
            let next = replacement.next();
            if next != immediate_next()? {
                return Err(corrupt("replacement draft transition skips a revision"));
            }
            if !drafts.contains_key(&next) {
                return Err(corrupt("replacement draft outcome is missing"));
            }
        }
        DraftDisposition::Consumed(consumption) => {
            let candidate = consumption.candidate();
            if !candidates.iter().any(|entry| {
                entry.disposition == CandidateDisposition::Confirmed
                    && entry.reference() == candidate
                    && entry.candidate.source_draft_revision == prior.revision
            }) {
                return Err(corrupt(
                    "consumed draft does not identify its confirmed candidate",
                ));
            }
        }
        DraftDisposition::Abandoned => {}
    }
    Ok(())
}

fn symmetric_difference_len<T: Ord>(left: &BTreeSet<T>, right: &BTreeSet<T>) -> usize {
    left.symmetric_difference(right).count()
}

fn reference_difference_len(left: &NamedReferenceSet, right: &NamedReferenceSet) -> usize {
    let names = left
        .as_slice()
        .iter()
        .map(|reference| reference.name())
        .chain(right.as_slice().iter().map(|reference| reference.name()))
        .collect::<BTreeSet<_>>();
    names
        .into_iter()
        .filter(|name| left.get(name) != right.get(name))
        .count()
}

fn empty_references() -> Result<NamedReferenceSet> {
    NamedReferenceSet::new(Vec::new())
        .map_err(|error| document_error("invalid empty reference set", error))
}

fn invalid(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::InvalidInput, Phase::Planning, message)
}

fn conflict(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::Conflict, Phase::Planning, message)
}

fn stale(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::Stale, Phase::Planning, message)
}

fn transition(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::InvalidTransition, Phase::Planning, message)
}

fn resource_limit(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::ResourceLimit, Phase::Planning, message)
}

fn not_found(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::NotFound, Phase::Planning, message)
}

fn corrupt(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::CorruptState, Phase::Planning, message)
}

fn document_error(context: &str, error: DocumentError) -> CoreError {
    invalid(format!("{context}: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        GitSelector, SourceRevision,
        document::DocumentSection,
        model::{
            AttemptNumber, Finding, FindingKind, FindingNumber, FindingSeverity, FindingText,
            RoleKind,
        },
        path::{CyclePath, InitiativePath, PathCode, SequencePath, TaskPath},
    };
    use pisct_git::RepoPath;

    fn document(title: &str, body: &str) -> PlanningDocument {
        PlanningDocument::new(
            Heading::new(title).expect("title"),
            vec![DocumentSection::new(
                Heading::new("Purpose").expect("heading"),
                MarkdownBody::new(body).expect("body"),
                Vec::new(),
            )],
            &CoreLimits::default(),
        )
        .expect("document")
    }

    fn paths() -> (
        ProjectPath,
        PlanningPath,
        PlanningPath,
        PlanningPath,
        PlanningPath,
    ) {
        let project = ProjectPath::new(PathCode::new(1).expect("code"));
        let initiative = InitiativePath::new(project, PathCode::new(1).expect("code"));
        let sequence = SequencePath::new(initiative, PathCode::new(1).expect("code"));
        let cycle = CyclePath::new(sequence, PathCode::new(1).expect("code"));
        let task = TaskPath::new(cycle, PathCode::new(1).expect("code"));
        (
            project,
            initiative.into(),
            sequence.into(),
            cycle.into(),
            task.into(),
        )
    }

    fn plan(task_body: &str) -> DraftPlan {
        let (project, initiative, sequence, cycle, task) = paths();
        let project_path: PlanningPath = project.into();
        DraftPlan::new(
            project,
            vec![
                DraftEntity::new(project_path, document("Project", "Objectives")),
                DraftEntity::new(initiative, document("Initiative", "Outcome")),
                DraftEntity::new(sequence, document("Sequence", "Order")),
                DraftEntity::new(cycle, document("Cycle", "Boundary")),
                DraftEntity::new(task, document("Task", task_body)),
            ],
            Vec::new(),
            vec![DraftReference::new(
                ReferenceName::new("objective").expect("reference"),
                project_path,
                ClauseNumber::new([1]).expect("clause"),
            )],
            Vec::new(),
            &CoreLimits::default(),
        )
        .expect("plan")
    }

    fn plan_with_task_scope(selector: GitSelector) -> DraftPlan {
        plan_with_task_scope_and_body(selector, "One")
    }

    fn plan_with_task_scope_and_body(selector: GitSelector, task_body: &str) -> DraftPlan {
        let base = plan(task_body);
        let (_, _, _, _, task) = paths();
        let scope = GitScope::new(
            crate::RepositoryName::new("core").expect("repository"),
            selector,
        );
        let entities = base
            .entities()
            .map(|(path, document)| {
                if path == task {
                    DraftEntity::scoped(path, document.clone(), vec![scope.clone()])
                        .expect("scoped task")
                } else {
                    DraftEntity::new(path, document.clone())
                }
            })
            .collect::<Vec<_>>();
        DraftPlan::new(
            base.project(),
            entities,
            base.dependencies().collect(),
            base.references().to_vec(),
            base.lineage().collect(),
            &CoreLimits::default(),
        )
        .expect("scoped plan")
    }

    fn source_basis(scope: GitScope, revision: u64) -> SourceBasis {
        SourceBasis::new(vec![SourceRevision::new(
            scope,
            crate::RepositoryRevision::new(revision).expect("repository revision"),
        )])
        .expect("source basis")
    }

    fn sibling_plan(
        project_body: &str,
        first_task_body: &str,
        second_task_body: Option<&str>,
    ) -> DraftPlan {
        let (project, _, _, cycle, first_task) = paths();
        let cycle = match cycle {
            PlanningPath::Cycle(cycle) => cycle,
            _ => unreachable!(),
        };
        let second_task: PlanningPath =
            TaskPath::new(cycle, PathCode::new(2).expect("code")).into();
        let base = plan(first_task_body);
        let mut entities = base
            .entities()
            .map(|(path, value)| {
                let value = if path == PlanningPath::Project(project) {
                    document("Project", project_body)
                } else if path == first_task {
                    document("Task", first_task_body)
                } else {
                    value.clone()
                };
                DraftEntity::new(path, value)
            })
            .collect::<Vec<_>>();
        if let Some(body) = second_task_body {
            entities.push(DraftEntity::new(second_task, document("Second task", body)));
        }
        entities.sort_by_key(DraftEntity::path);
        DraftPlan::new(
            project,
            entities,
            base.dependencies().collect(),
            base.references().to_vec(),
            base.lineage().collect(),
            &CoreLimits::default(),
        )
        .expect("sibling plan")
    }

    fn plan_with_lineage(plan: DraftPlan, lineage: Vec<DraftLineage>) -> DraftPlan {
        let entities = plan
            .entities()
            .map(|(path, document)| {
                DraftEntity::scoped(
                    path,
                    document.clone(),
                    plan.git_scopes_for(path)
                        .expect("draft scopes cover every entity")
                        .to_vec(),
                )
                .expect("copied draft entity")
            })
            .collect();
        DraftPlan::new(
            plan.project(),
            entities,
            plan.dependencies().collect(),
            plan.references().to_vec(),
            lineage,
            &CoreLimits::default(),
        )
        .expect("plan with lineage")
    }

    fn publish_and_accept(planning: &mut ProjectPlanning) -> CandidateReference {
        let candidate = planning
            .publish(DraftRevision::INITIAL, None, &[])
            .expect("publish");
        planning
            .record_planning_review(accepted_review(planning, candidate, 1))
            .expect("review");
        let preview = planning
            .preview_confirmation(candidate, &[])
            .expect("preview");
        planning.confirm(&preview, &[]).expect("confirm");
        candidate
    }

    fn accepted_review(
        planning: &ProjectPlanning,
        candidate: CandidateReference,
        attempt: u32,
    ) -> PlanningReviewEvidence {
        let target = planning.candidate().expect("candidate").selection
            [&PlanningPath::Project(candidate.project())];
        let decision = ReviewDecision::new(
            RoleAttemptPath::new(
                target,
                RoleKind::Reviewer,
                AttemptNumber::new(attempt).expect("attempt"),
            ),
            ReviewVerdict::Accepted,
            Vec::<Finding>::new(),
            &CoreLimits::default(),
        )
        .expect("decision");
        PlanningReviewEvidence::new(candidate, decision).expect("evidence")
    }

    fn live_reviewer(revision: RevisionPath, attempt: u32) -> LivePlanningOwner {
        LivePlanningOwner::role(RoleAttemptPath::new(
            revision,
            RoleKind::Reviewer,
            AttemptNumber::new(attempt).expect("attempt"),
        ))
    }

    fn accepted_review_decision(target: RevisionPath) -> ReviewDecision {
        ReviewDecision::new(
            RoleAttemptPath::new(target, RoleKind::Reviewer, AttemptNumber::INITIAL),
            ReviewVerdict::Accepted,
            Vec::new(),
            &CoreLimits::default(),
        )
        .expect("review decision")
    }

    #[test]
    fn planning_review_constructor_rejects_another_candidate_revision() {
        let (project, ..) = paths();
        let candidate = CandidateReference::new(
            project,
            ProjectRevision::new(2).expect("candidate revision"),
        );
        let prior = RevisionPath::new(PlanningPath::Project(project), PathVersion::INITIAL);
        assert_eq!(
            PlanningReviewEvidence::new(candidate, accepted_review_decision(prior))
                .expect_err("prior project revision")
                .kind(),
            ErrorKind::InvalidInput
        );
    }

    #[test]
    fn planning_review_wire_rejects_another_candidate_revision() {
        let (project, ..) = paths();
        let candidate = CandidateReference::new(project, ProjectRevision::INITIAL);
        let target = RevisionPath::new(PlanningPath::Project(project), PathVersion::INITIAL);
        let evidence = PlanningReviewEvidence::new(candidate, accepted_review_decision(target))
            .expect("valid");
        let mut value = serde_json::to_value(evidence).expect("serialize");
        value["candidate"]["revision"] = serde_json::json!(2);
        assert!(serde_json::from_value::<PlanningReviewEvidence>(value).is_err());
    }

    #[test]
    fn review_acceptance_does_not_promote_until_separate_confirmation() {
        let (project, ..) = paths();
        let mut planning =
            ProjectPlanning::new(project, plan("Initial"), CoreLimits::default()).expect("state");
        let candidate = planning
            .publish(DraftRevision::INITIAL, None, &[])
            .expect("publish");
        planning
            .record_planning_review(accepted_review(&planning, candidate, 1))
            .expect("review");
        assert_eq!(planning.accepted_revision(), None);
        let preview = planning
            .preview_confirmation(candidate, &[])
            .expect("preview");
        assert!(preview.is_ready());
        assert_eq!(planning.confirm(&preview, &[]).expect("confirm").get(), 1);
    }

    #[test]
    fn abandoned_candidate_versions_remain_consumed() {
        let (project, ..) = paths();
        let mut planning =
            ProjectPlanning::new(project, plan("One"), CoreLimits::default()).expect("state");
        let first = planning
            .publish(DraftRevision::INITIAL, None, &[])
            .expect("first");
        planning.abandon_candidate(first).expect("abandon");
        let revision = planning
            .replace_draft(DraftRevision::INITIAL, plan("Two"))
            .expect("edit retained initial draft");
        let second = planning.publish(revision, None, &[]).expect("second");
        assert_eq!(second.revision().get(), 2);
        assert!(
            planning
                .candidate()
                .expect("candidate")
                .selection()
                .all(|(_, revision)| revision.version().get() == 2)
        );
    }

    #[test]
    fn only_affected_live_owners_block_confirmation() {
        let (project, initiative, _, _, task) = paths();
        let mut planning =
            ProjectPlanning::new(project, plan("One"), CoreLimits::default()).expect("state");
        publish_and_accept(&mut planning);
        let basis = planning.accepted_revision().expect("basis");
        let draft = planning.start_draft(Some(basis)).expect("draft");
        let draft = planning.replace_draft(draft, plan("Two")).expect("replace");
        let candidate = planning
            .publish(draft, Some(basis), &[])
            .expect("candidate");
        planning
            .record_planning_review(accepted_review(&planning, candidate, 1))
            .expect("review");
        let unrelated = planning.accepted[&initiative];
        let affected = planning.accepted[&task];
        let preview = planning
            .preview_confirmation(candidate, &[live_reviewer(unrelated, 1)])
            .expect("preview");
        // The initiative owns the changed task semantically and therefore is
        // an affected ancestor; use a sibling initiative to prove isolation.
        assert!(!preview.is_ready());
        let sibling = RevisionPath::new(
            PlanningPath::Initiative(InitiativePath::new(
                project,
                PathCode::new(9).expect("code"),
            )),
            PathVersion::INITIAL,
        );
        let ready = planning
            .preview_confirmation(candidate, &[live_reviewer(sibling, 1)])
            .expect("preview");
        assert!(ready.is_ready());
        let blocked = planning
            .preview_confirmation(candidate, &[live_reviewer(affected, 1)])
            .expect("preview");
        assert!(!blocked.is_ready());
    }

    #[test]
    fn aggregate_impact_blocks_a_live_descendant_owner() {
        let (_, _, _, cycle, task) = paths();
        let task_revision = RevisionPath::new(task, PathVersion::INITIAL);
        assert_eq!(
            affected_blockers(&[cycle], &[live_reviewer(task_revision, 1)]),
            vec![live_reviewer(task_revision, 1)]
        );
    }

    #[test]
    fn first_role_attempt_locks_every_prefix_against_movement() {
        let (project, initiative, _, _, task) = paths();
        let mut planning =
            ProjectPlanning::new(project, plan("One"), CoreLimits::default()).expect("state");
        publish_and_accept(&mut planning);
        let task_revision = planning.accepted[&task];
        planning
            .record_role_attempt(task_revision)
            .expect("attempt");
        let basis = planning.accepted_revision().expect("basis");
        let draft = planning.start_draft(Some(basis)).expect("draft");
        let destination = PlanningPath::Initiative(InitiativePath::new(
            project,
            PathCode::new(2).expect("code"),
        ));
        let error = planning
            .move_draft_subtree(draft, initiative, destination)
            .expect_err("issued subtree");
        assert_eq!(error.kind(), ErrorKind::InvalidTransition);
    }

    #[test]
    fn shared_locked_ancestors_do_not_freeze_unissued_children() {
        let (project, _, _, cycle, issued_task) = paths();
        let cycle = match cycle {
            PlanningPath::Cycle(cycle) => cycle,
            _ => unreachable!(),
        };
        let source: PlanningPath = TaskPath::new(cycle, PathCode::new(2).expect("code")).into();
        let destination: PlanningPath =
            TaskPath::new(cycle, PathCode::new(3).expect("code")).into();
        let mut planning =
            ProjectPlanning::new(project, plan("One"), CoreLimits::default()).expect("state");
        publish_and_accept(&mut planning);
        planning
            .record_role_attempt(planning.accepted[&issued_task])
            .expect("attempt");
        let basis = planning.accepted_revision().expect("basis");
        let draft = planning.start_draft(Some(basis)).expect("draft");
        let base = plan("One");
        let mut entities = base
            .entities()
            .map(|(path, document)| DraftEntity::new(path, document.clone()))
            .collect::<Vec<_>>();
        entities.push(DraftEntity::new(
            source,
            document("Unissued task", "Move me"),
        ));
        entities.sort_by_key(DraftEntity::path);
        let expanded = DraftPlan::new(
            project,
            entities,
            base.dependencies().collect(),
            base.references().to_vec(),
            base.lineage().collect(),
            &CoreLimits::default(),
        )
        .expect("expanded plan");
        let draft = planning
            .replace_draft(draft, expanded)
            .expect("expanded draft");

        planning
            .move_draft_subtree(draft, source, destination)
            .expect("move beneath shared locked ancestor");
    }

    #[test]
    fn unissued_subtree_moves_and_vacated_code_reuses_next_version() {
        let (project, initiative, ..) = paths();
        let mut planning =
            ProjectPlanning::new(project, plan("One"), CoreLimits::default()).expect("state");
        publish_and_accept(&mut planning);
        let original = planning.accepted[&initiative];
        let basis = planning.accepted_revision().expect("basis");
        let source_draft = planning.start_draft(Some(basis)).expect("draft");
        let destination = PlanningPath::Initiative(InitiativePath::new(
            project,
            PathCode::new(2).expect("code"),
        ));
        let draft = planning
            .move_draft_subtree(source_draft, initiative, destination)
            .expect("move");
        assert_eq!(
            planning.retry_move(source_draft, initiative, destination,),
            Some(draft)
        );
        let candidate = planning
            .publish(draft, Some(basis), &[])
            .expect("publish move");
        planning
            .record_planning_review(accepted_review(&planning, candidate, 1))
            .expect("review");
        let preview = planning
            .preview_confirmation(candidate, &[])
            .expect("preview");
        planning.confirm(&preview, &[]).expect("confirm");

        let moved_basis = planning.accepted_revision().expect("moved basis");
        let reuse_draft = planning
            .start_draft(Some(moved_basis))
            .expect("reuse draft");
        let current = planning.draft().expect("current draft").plan();
        let mut entities = current
            .entities()
            .map(|(path, document)| DraftEntity::new(path, document.clone()))
            .collect::<Vec<_>>();
        entities.push(DraftEntity::new(
            initiative,
            document("Replacement initiative", "Reused vacated code"),
        ));
        entities.sort_by_key(DraftEntity::path);
        let replacement = DraftPlan::new(
            project,
            entities,
            current.dependencies().collect(),
            current.references().to_vec(),
            current.lineage().collect(),
            &CoreLimits::default(),
        )
        .expect("replacement plan");
        let reuse_draft = planning
            .replace_draft(reuse_draft, replacement)
            .expect("replace reuse draft");
        let reuse_candidate = planning
            .publish(reuse_draft, Some(moved_basis), &[])
            .expect("publish reuse");
        let reused = planning.candidate().expect("reuse candidate").selection[&initiative];
        assert_eq!(reused.version().get(), 2);
        assert_ne!(reused, original);
        planning
            .record_planning_review(accepted_review(&planning, reuse_candidate, 1))
            .expect("reuse review");
        let preview = planning
            .preview_confirmation(reuse_candidate, &[])
            .expect("reuse preview");
        planning.confirm(&preview, &[]).expect("reuse confirm");

        // The immutable V01 remains resolvable while the vacated I01 code
        // resumes at its independently consumed V02 cursor.
        assert_eq!(planning.accepted[&initiative], reused);
        assert_eq!(planning.last_path_versions[&initiative].get(), 2);
        assert_eq!(planning.accepted[&destination].version().get(), 1);
        assert!(planning.document(original).is_some());
        assert!(planning.history().iter().any(|entry| {
            entry
                .candidate()
                .selection()
                .any(|(_, revision)| revision == original)
        }));

        let projection = planning.to_projection();
        let rebuilt = ProjectPlanning::from_projection(projection.clone(), CoreLimits::default())
            .expect("rebuild reused path");
        assert_eq!(rebuilt.to_projection(), projection);
        assert_eq!(rebuilt.accepted[&initiative], reused);
        assert!(rebuilt.document(original).is_some());
    }

    #[test]
    fn dependency_cycles_and_stale_guards_fail_closed() {
        let (project, initiative, sequence, cycle, _) = paths();
        let cycle_one = cycle;
        let cycle_two: PlanningPath = CyclePath::new(
            match sequence {
                PlanningPath::Sequence(value) => value,
                _ => unreachable!(),
            },
            PathCode::new(2).expect("code"),
        )
        .into();
        let error = DraftPlan::new(
            project,
            vec![
                DraftEntity::new(project.into(), document("Project", "Body")),
                DraftEntity::new(initiative, document("Initiative", "Body")),
                DraftEntity::new(sequence, document("Sequence", "Body")),
                DraftEntity::new(cycle_one, document("Cycle one", "Body")),
                DraftEntity::new(cycle_two, document("Cycle two", "Body")),
            ],
            vec![
                DraftDependency::new(cycle_one, cycle_two).expect("edge"),
                DraftDependency::new(cycle_two, cycle_one).expect("edge"),
            ],
            Vec::new(),
            Vec::new(),
            &CoreLimits::default(),
        )
        .expect_err("cycle");
        assert_eq!(error.kind(), ErrorKind::InvalidInput);

        let mut planning =
            ProjectPlanning::new(project, plan("One"), CoreLimits::default()).expect("state");
        let stale = DraftRevision::new(2).expect("revision");
        assert_eq!(
            planning
                .publish(stale, None, &[])
                .expect_err("stale")
                .kind(),
            ErrorKind::Stale
        );
    }

    #[test]
    fn acyclic_validation_handles_a_limit_sized_deep_chain_without_recursion() {
        let edge_count = CoreLimits::default().max_sequence_edges();
        let adjacency = (0..edge_count).fold(BTreeMap::new(), |mut graph, node| {
            graph
                .entry(node)
                .or_insert_with(BTreeSet::new)
                .insert(node + 1);
            graph.entry(node + 1).or_insert_with(BTreeSet::new);
            graph
        });

        validate_acyclic(&adjacency, "deep acyclic graph rejected")
            .expect("a chain at the configured edge bound is acyclic");
    }

    #[test]
    fn acyclic_validation_rejects_a_limit_sized_deep_cycle_without_recursion() {
        let edge_count = CoreLimits::default().max_sequence_edges();
        let mut adjacency = (0..edge_count - 1).fold(BTreeMap::new(), |mut graph, node| {
            graph
                .entry(node)
                .or_insert_with(BTreeSet::new)
                .insert(node + 1);
            graph.entry(node + 1).or_insert_with(BTreeSet::new);
            graph
        });
        adjacency.entry(edge_count - 1).or_default().insert(0);

        let error = validate_acyclic(&adjacency, "deep graph contains a cycle")
            .expect_err("a deep cycle at the configured edge bound must be rejected");
        assert_eq!(error.kind(), ErrorKind::InvalidInput);
        assert!(error.to_string().contains("deep graph contains a cycle"));
    }

    #[test]
    fn draft_only_projects_delete_while_published_projects_archive() {
        let (project, ..) = paths();
        let draft_only =
            ProjectPlanning::new(project, plan("One"), CoreLimits::default()).expect("state");
        let deletion = draft_only
            .semantic_delete(DraftRevision::INITIAL)
            .expect("delete");
        assert_eq!(deletion.project(), project);

        let mut published =
            ProjectPlanning::new(project, plan("One"), CoreLimits::default()).expect("state");
        publish_and_accept(&mut published);
        let revision = published.accepted_revision().expect("accepted");
        published.set_archived(revision, true).expect("archive");
        assert!(published.is_archived());
    }

    #[test]
    fn normalized_projection_rebuilds_exact_planning() {
        let (project, ..) = paths();
        let mut planning =
            ProjectPlanning::new(project, plan("One"), CoreLimits::default()).expect("state");
        publish_and_accept(&mut planning);
        let basis = planning.accepted_revision().expect("basis");
        let draft = planning.start_draft(Some(basis)).expect("draft");
        planning.replace_draft(draft, plan("Two")).expect("replace");

        let projection = planning.to_projection();
        let rebuilt = ProjectPlanning::from_projection(projection.clone(), CoreLimits::default())
            .expect("rebuild");
        assert_eq!(rebuilt, planning);
        assert_eq!(rebuilt.to_projection(), projection);
    }

    #[test]
    fn reconstruction_rejects_a_noncanonical_candidate_delta() {
        let (project, ..) = paths();
        let mut planning =
            ProjectPlanning::new(project, plan("One"), CoreLimits::default()).expect("state");
        planning
            .publish(DraftRevision::INITIAL, None, &[])
            .expect("candidate");
        let mut projection = planning.to_projection();
        let candidate = projection.candidate.as_mut().expect("candidate");
        candidate.delta.affected = Box::new([]);
        candidate.package.delta.affected = Box::new([]);

        assert_eq!(
            ProjectPlanning::from_projection(projection, CoreLimits::default())
                .expect_err("tampered candidate")
                .kind(),
            ErrorKind::CorruptState
        );
    }

    #[test]
    fn task_edit_retains_unchanged_ancestor_versions() {
        let (project, initiative, sequence, cycle, task) = paths();
        let mut planning =
            ProjectPlanning::new(project, plan("One"), CoreLimits::default()).expect("state");
        publish_and_accept(&mut planning);
        let basis = planning.accepted_revision().expect("basis");
        let draft = planning.start_draft(Some(basis)).expect("draft");
        let draft = planning.replace_draft(draft, plan("Two")).expect("replace");
        planning
            .publish(draft, Some(basis), &[])
            .expect("candidate");
        let candidate = planning.candidate().expect("candidate");

        assert_eq!(
            candidate.selection[&PlanningPath::Project(project)]
                .version()
                .get(),
            2
        );
        assert_eq!(candidate.selection[&task].version().get(), 2);
        for unchanged in [initiative, sequence, cycle] {
            assert_eq!(
                candidate.selection[&unchanged].version(),
                PathVersion::INITIAL
            );
        }
        assert_eq!(candidate.delta.affected(), &[task]);
        ProjectPlanning::from_projection(planning.to_projection(), CoreLimits::default())
            .expect("canonical reconstruction");
    }

    #[test]
    fn impact_generations_preserve_siblings_and_stale_overlapping_aggregates() {
        let (project, initiative, sequence, cycle, first_task) = paths();
        let cycle_path = match cycle {
            PlanningPath::Cycle(value) => value,
            _ => unreachable!(),
        };
        let second_task: PlanningPath =
            TaskPath::new(cycle_path, PathCode::new(2).expect("code")).into();
        let mut planning = ProjectPlanning::new(
            project,
            sibling_plan("Objectives", "One", Some("Sibling")),
            CoreLimits::default(),
        )
        .expect("state");
        publish_and_accept(&mut planning);
        let first = planning
            .accepted_impact_generations()
            .expect("initial impact");
        assert!(first.values().all(|generation| generation.get() == 1));

        let basis = planning.accepted_revision().expect("basis");
        let draft = planning.start_draft(Some(basis)).expect("draft");
        let draft = planning
            .replace_draft(
                draft,
                sibling_plan("Objectives", "Changed", Some("Sibling")),
            )
            .expect("replace");
        let candidate = planning.publish(draft, Some(basis), &[]).expect("publish");
        planning
            .record_planning_review(accepted_review(&planning, candidate, 1))
            .expect("review");
        let preview = planning
            .preview_confirmation(candidate, &[])
            .expect("preview");
        planning.confirm(&preview, &[]).expect("confirm");
        let impact = planning.accepted_impact_generations().expect("task impact");
        assert_eq!(impact[&second_task].get(), 1);
        for affected in [
            PlanningPath::Project(project),
            initiative,
            sequence,
            cycle,
            first_task,
        ] {
            assert_eq!(impact[&affected].get(), 2);
        }

        let basis = planning.accepted_revision().expect("basis");
        let draft = planning.start_draft(Some(basis)).expect("draft");
        let draft = planning
            .replace_draft(
                draft,
                sibling_plan("Changed objectives", "Changed", Some("Sibling")),
            )
            .expect("replace");
        let candidate = planning.publish(draft, Some(basis), &[]).expect("publish");
        planning
            .record_planning_review(accepted_review(&planning, candidate, 1))
            .expect("review");
        let preview = planning
            .preview_confirmation(candidate, &[])
            .expect("preview");
        planning.confirm(&preview, &[]).expect("confirm");
        assert!(
            planning
                .accepted_impact_generations()
                .expect("project impact")
                .values()
                .all(|generation| generation.get() == 3)
        );
    }

    #[test]
    fn lineage_source_is_review_evidence_without_rebinding_its_lifecycle_authority() {
        let (project, initiative, sequence, cycle, task) = paths();
        let initiative_two = InitiativePath::new(project, PathCode::new(2).expect("code"));
        let sequence_two = SequencePath::new(initiative_two, PathCode::new(1).expect("code"));
        let cycle_two = CyclePath::new(sequence_two, PathCode::new(1).expect("code"));
        let task_two = TaskPath::new(cycle_two, PathCode::new(1).expect("code"));

        let mut planning =
            ProjectPlanning::new(project, plan("One"), CoreLimits::default()).expect("state");
        publish_and_accept(&mut planning);

        let basis = planning.accepted_revision().expect("basis");
        let draft = planning.start_draft(Some(basis)).expect("draft");
        let current = planning.draft().expect("draft").plan();
        let mut entities = current
            .entities()
            .map(|(path, document)| DraftEntity::new(path, document.clone()))
            .collect::<Vec<_>>();
        entities.extend([
            DraftEntity::new(initiative_two.into(), document("Remediation", "Outcome")),
            DraftEntity::new(
                sequence_two.into(),
                document("Remediation sequence", "Order"),
            ),
            DraftEntity::new(cycle_two.into(), document("Remediation cycle", "Boundary")),
            DraftEntity::new(task_two.into(), document("Remediation task", "Work")),
        ]);
        entities.sort_by_key(DraftEntity::path);
        let replacement = DraftPlan::new(
            project,
            entities,
            current.dependencies().collect(),
            current.references().to_vec(),
            vec![
                DraftLineage::new(LineageKind::Remediates, initiative, initiative_two.into())
                    .expect("remediation lineage"),
            ],
            &CoreLimits::default(),
        )
        .expect("remediation plan");
        let draft = planning
            .replace_draft(draft, replacement)
            .expect("replace draft");
        let candidate = planning.publish(draft, Some(basis), &[]).expect("publish");
        let frozen = planning.candidate().expect("candidate");

        assert!(!frozen.delta().affected().contains(&initiative));
        assert!(frozen.delta().affected().contains(&initiative_two.into()));
        assert!(
            frozen
                .review_package()
                .before_documents()
                .iter()
                .any(|(revision, _)| revision.path() == initiative),
            "the immutable lineage source remains in the review package"
        );

        planning
            .record_planning_review(accepted_review(&planning, candidate, 1))
            .expect("review");
        let preview = planning
            .preview_confirmation(candidate, &[])
            .expect("preview");
        planning.confirm(&preview, &[]).expect("confirm");

        let impact = planning
            .accepted_impact_generations()
            .expect("impact generations");
        for unchanged in [initiative, sequence, cycle, task] {
            assert_eq!(impact[&unchanged], ProjectRevision::INITIAL);
        }
        for changed in [
            PlanningPath::Project(project),
            initiative_two.into(),
            sequence_two.into(),
            cycle_two.into(),
            task_two.into(),
        ] {
            assert_eq!(impact[&changed], candidate.revision());
        }
        assert_eq!(
            planning
                .accepted_planning_reviews()
                .expect("planning reviews")
                .keys()
                .copied()
                .collect::<Vec<_>>(),
            vec![ProjectRevision::INITIAL, candidate.revision()]
        );
    }

    #[test]
    fn reopen_merge_and_split_lineage_survive_publication_codec_and_rebuild() {
        let (project, _, _, cycle, first_task) = paths();
        let cycle = match cycle {
            PlanningPath::Cycle(cycle) => cycle,
            _ => unreachable!(),
        };
        let second_task: PlanningPath =
            TaskPath::new(cycle, PathCode::new(2).expect("code")).into();
        let third_task: PlanningPath = TaskPath::new(cycle, PathCode::new(3).expect("code")).into();
        let mut planning = ProjectPlanning::new(
            project,
            sibling_plan("Objectives", "Original source", Some("Merge target")),
            CoreLimits::default(),
        )
        .expect("state");
        publish_and_accept(&mut planning);

        let initial_source = planning.accepted[&first_task];
        let reopen_basis = planning.accepted_revision().expect("initial basis");
        let reopen_draft = planning
            .start_draft(Some(reopen_basis))
            .expect("reopen draft");
        let reopen_plan = plan_with_lineage(
            sibling_plan("Objectives", "Reopened source", Some("Merge target")),
            vec![
                DraftLineage::new(LineageKind::Reopens, first_task, first_task)
                    .expect("reopen lineage"),
            ],
        );
        let reopen_draft = planning
            .replace_draft(reopen_draft, reopen_plan)
            .expect("replace reopen draft");
        let reopen_candidate = planning
            .publish(reopen_draft, Some(reopen_basis), &[])
            .expect("publish reopen");
        assert_eq!(
            reopen_candidate.revision(),
            ProjectRevision::new(2).expect("second generation")
        );
        let reopened_source =
            planning.candidate().expect("reopen candidate").selection[&first_task];
        let expected_reopen = Lineage::new(
            LineageKind::Reopens,
            initial_source,
            reopened_source,
            reopen_candidate.revision(),
        )
        .expect("resolved reopen lineage");
        {
            let frozen = planning.candidate().expect("reopen candidate");
            assert_eq!(frozen.delta().affected(), &[first_task]);
            assert!(frozen.delta().revised().contains(&reopened_source));
            assert!(frozen.lineage().any(|edge| edge == expected_reopen));
            assert!(
                frozen
                    .review_package()
                    .before_documents()
                    .iter()
                    .any(|(revision, _)| *revision == initial_source)
            );
            let encoded = encode_frozen_candidate(frozen);
            let decoded = decode_frozen_candidate(
                &encoded,
                project,
                &planning.documents,
                &CoreLimits::default(),
            )
            .expect("reopen candidate codec");
            assert!(decoded.lineage().any(|edge| edge == expected_reopen));
        }
        planning
            .record_planning_review(accepted_review(&planning, reopen_candidate, 1))
            .expect("reopen review");
        let preview = planning
            .preview_confirmation(reopen_candidate, &[])
            .expect("reopen preview");
        planning.confirm(&preview, &[]).expect("reopen confirm");

        let merge_basis = planning.accepted_revision().expect("reopen basis");
        let merge_source = planning.accepted[&first_task];
        let prior_merge_target = planning.accepted[&second_task];
        let merge_draft = planning
            .start_draft(Some(merge_basis))
            .expect("merge draft");
        let merge_plan = plan_with_lineage(
            sibling_plan("Objectives", "Reopened source", Some("Merge target")),
            vec![
                DraftLineage::new(LineageKind::MergedFrom, first_task, second_task)
                    .expect("merge lineage"),
            ],
        );
        let merge_draft = planning
            .replace_draft(merge_draft, merge_plan)
            .expect("replace merge draft");
        let merge_candidate = planning
            .publish(merge_draft, Some(merge_basis), &[])
            .expect("publish merge");
        assert_eq!(
            merge_candidate.revision(),
            ProjectRevision::new(3).expect("third generation")
        );
        let merged_target = planning.candidate().expect("merge candidate").selection[&second_task];
        assert_ne!(merged_target, prior_merge_target);
        let expected_merge = Lineage::new(
            LineageKind::MergedFrom,
            merge_source,
            merged_target,
            merge_candidate.revision(),
        )
        .expect("resolved merge lineage");
        {
            let frozen = planning.candidate().expect("merge candidate");
            assert_eq!(frozen.delta().affected(), &[second_task]);
            assert!(!frozen.delta().affected().contains(&first_task));
            assert!(frozen.delta().revised().contains(&merged_target));
            assert!(frozen.lineage().any(|edge| edge == expected_reopen));
            assert!(frozen.lineage().any(|edge| edge == expected_merge));
            assert!(
                frozen
                    .review_package()
                    .before_documents()
                    .iter()
                    .any(|(revision, _)| *revision == merge_source)
            );
            assert!(
                frozen
                    .review_package()
                    .before_documents()
                    .iter()
                    .any(|(revision, _)| *revision == initial_source),
                "retained V01→V02 lineage requires the exact historical V01 document",
            );
            let packaged_documents = frozen
                .review_package()
                .before_documents()
                .iter()
                .chain(frozen.review_package().documents())
                .map(|(revision, _)| *revision)
                .collect::<BTreeSet<_>>();
            for edge in frozen
                .review_package()
                .before_lineage()
                .iter()
                .chain(frozen.review_package().lineage())
            {
                assert!(packaged_documents.contains(&edge.source()));
                assert!(packaged_documents.contains(&edge.target()));
            }

            let mut missing_endpoint = frozen.review_package().clone();
            missing_endpoint.before_documents = missing_endpoint
                .before_documents
                .iter()
                .filter(|(revision, _)| *revision != initial_source)
                .cloned()
                .collect::<Vec<_>>()
                .into_boxed_slice();
            let wire = serde_json::to_value(missing_endpoint).expect("missing-endpoint wire");
            assert!(serde_json::from_value::<PlanningReviewPackage>(wire).is_err());

            let future_generation = merge_candidate
                .revision()
                .checked_next()
                .expect("future generation");
            let mut future_lineage = frozen
                .review_package()
                .lineage()
                .iter()
                .map(|edge| {
                    if *edge == expected_merge {
                        Lineage::new(edge.kind(), edge.source(), edge.target(), future_generation)
                            .expect("future lineage")
                    } else {
                        *edge
                    }
                })
                .collect::<Vec<_>>();
            future_lineage.sort();
            let mut future_package = frozen.review_package().clone();
            future_package.lineage = future_lineage.into_boxed_slice();
            let wire = serde_json::to_value(future_package).expect("future-lineage wire");
            assert!(serde_json::from_value::<PlanningReviewPackage>(wire).is_err());

            let mut misdated_lineage = frozen
                .review_package()
                .lineage()
                .iter()
                .map(|edge| {
                    if *edge == expected_merge {
                        Lineage::new(edge.kind(), edge.source(), edge.target(), merge_basis)
                            .expect("misdated lineage")
                    } else {
                        *edge
                    }
                })
                .collect::<Vec<_>>();
            misdated_lineage.sort();
            let mut misdated_package = frozen.review_package().clone();
            misdated_package.lineage = misdated_lineage.into_boxed_slice();
            let wire = serde_json::to_value(misdated_package).expect("misdated-lineage wire");
            assert!(serde_json::from_value::<PlanningReviewPackage>(wire).is_err());
            let encoded = encode_frozen_candidate(frozen);
            let decoded = decode_frozen_candidate(
                &encoded,
                project,
                &planning.documents,
                &CoreLimits::default(),
            )
            .expect("merge candidate codec");
            assert!(decoded.lineage().any(|edge| edge == expected_reopen));
            assert!(decoded.lineage().any(|edge| edge == expected_merge));
        }
        planning
            .record_planning_review(accepted_review(&planning, merge_candidate, 1))
            .expect("merge review");
        let preview = planning
            .preview_confirmation(merge_candidate, &[])
            .expect("merge preview");
        planning.confirm(&preview, &[]).expect("merge confirm");

        let split_basis = planning.accepted_revision().expect("merge basis");
        let split_source = planning.accepted[&second_task];
        let split_draft = planning
            .start_draft(Some(split_basis))
            .expect("split draft");
        let current = planning.draft().expect("split draft").plan();
        let mut entities = current
            .entities()
            .map(|(path, document)| {
                DraftEntity::scoped(
                    path,
                    document.clone(),
                    current
                        .git_scopes_for(path)
                        .expect("draft scopes cover every entity")
                        .to_vec(),
                )
                .expect("copied split entity")
            })
            .collect::<Vec<_>>();
        entities.push(DraftEntity::new(
            third_task,
            document("Split task", "Independent follow-up"),
        ));
        entities.sort_by_key(DraftEntity::path);
        let split_plan = DraftPlan::new(
            project,
            entities,
            current.dependencies().collect(),
            current.references().to_vec(),
            vec![
                DraftLineage::new(LineageKind::SplitFrom, second_task, third_task)
                    .expect("split lineage"),
            ],
            &CoreLimits::default(),
        )
        .expect("split plan");
        let split_draft = planning
            .replace_draft(split_draft, split_plan)
            .expect("replace split draft");
        let split_candidate = planning
            .publish(split_draft, Some(split_basis), &[])
            .expect("publish split");
        assert_eq!(
            split_candidate.revision(),
            ProjectRevision::new(4).expect("fourth generation")
        );
        let split_target = planning.candidate().expect("split candidate").selection[&third_task];
        let expected_split = Lineage::new(
            LineageKind::SplitFrom,
            split_source,
            split_target,
            split_candidate.revision(),
        )
        .expect("resolved split lineage");
        {
            let frozen = planning.candidate().expect("split candidate");
            assert_eq!(frozen.delta().affected(), &[third_task]);
            assert!(frozen.delta().added().contains(&split_target));
            assert!(frozen.lineage().any(|edge| edge == expected_split));
            assert!(
                frozen
                    .review_package()
                    .before_documents()
                    .iter()
                    .any(|(revision, _)| *revision == split_source)
            );
            let encoded = encode_frozen_candidate(frozen);
            let decoded = decode_frozen_candidate(
                &encoded,
                project,
                &planning.documents,
                &CoreLimits::default(),
            )
            .expect("split candidate codec");
            assert!(decoded.lineage().any(|edge| edge == expected_split));
        }
        planning
            .record_planning_review(accepted_review(&planning, split_candidate, 1))
            .expect("split review");
        let preview = planning
            .preview_confirmation(split_candidate, &[])
            .expect("split preview");
        planning.confirm(&preview, &[]).expect("split confirm");

        let lineage = planning.lineage().collect::<BTreeSet<_>>();
        assert_eq!(
            decode_lineage(&encode_lineage(&lineage)).expect("lineage codec"),
            lineage
        );
        let projection = planning.to_projection();
        let rebuilt = ProjectPlanning::from_projection(projection.clone(), CoreLimits::default())
            .expect("lineage rebuild");
        assert_eq!(rebuilt.to_projection(), projection);
        assert!(rebuilt.lineage().any(|edge| edge == expected_reopen));
        assert!(rebuilt.lineage().any(|edge| edge == expected_merge));
        assert!(rebuilt.lineage().any(|edge| edge == expected_split));
        assert!(rebuilt.document(initial_source).is_some());
        assert!(rebuilt.document(prior_merge_target).is_some());
    }

    #[test]
    fn impact_generations_drop_removed_paths_and_reseed_reused_codes() {
        let (project, _, _, cycle, _) = paths();
        let cycle = match cycle {
            PlanningPath::Cycle(value) => value,
            _ => unreachable!(),
        };
        let second: PlanningPath = TaskPath::new(cycle, PathCode::new(2).expect("code")).into();
        let third: PlanningPath = TaskPath::new(cycle, PathCode::new(3).expect("code")).into();
        let mut planning = ProjectPlanning::new(
            project,
            sibling_plan("Objectives", "One", Some("Two")),
            CoreLimits::default(),
        )
        .expect("state");
        publish_and_accept(&mut planning);

        let basis = planning.accepted_revision().expect("basis");
        let draft = planning.start_draft(Some(basis)).expect("draft");
        let moved = planning
            .move_draft_subtree(draft, second, third)
            .expect("move");
        let candidate = planning.publish(moved, Some(basis), &[]).expect("publish");
        planning
            .record_planning_review(accepted_review(&planning, candidate, 1))
            .expect("review");
        let preview = planning
            .preview_confirmation(candidate, &[])
            .expect("preview");
        planning.confirm(&preview, &[]).expect("confirm");
        let moved_impact = planning
            .accepted_impact_generations()
            .expect("moved impact");
        assert!(!moved_impact.contains_key(&second));
        assert_eq!(moved_impact[&third].get(), 2);

        let basis = planning.accepted_revision().expect("basis");
        let draft = planning.start_draft(Some(basis)).expect("draft");
        let current = planning.draft().expect("draft").plan();
        let mut entities = current
            .entities()
            .map(|(path, value)| DraftEntity::new(path, value.clone()))
            .collect::<Vec<_>>();
        entities.push(DraftEntity::new(
            second,
            document("Reused task", "New meaning"),
        ));
        entities.sort_by_key(DraftEntity::path);
        let reused = DraftPlan::new(
            project,
            entities,
            current.dependencies().collect(),
            current.references().to_vec(),
            current.lineage().collect(),
            &CoreLimits::default(),
        )
        .expect("reused plan");
        let draft = planning.replace_draft(draft, reused).expect("replace");
        let candidate = planning.publish(draft, Some(basis), &[]).expect("publish");
        planning
            .record_planning_review(accepted_review(&planning, candidate, 1))
            .expect("review");
        let preview = planning
            .preview_confirmation(candidate, &[])
            .expect("preview");
        planning.confirm(&preview, &[]).expect("confirm");
        let reused_impact = planning
            .accepted_impact_generations()
            .expect("reused impact");
        assert_eq!(reused_impact[&second].get(), 3);
        ProjectPlanning::from_projection(planning.to_projection(), CoreLimits::default())
            .expect("canonical reconstruction");
    }

    #[test]
    fn review_findings_must_target_frozen_package_evidence() {
        let (project, _, _, _, task) = paths();
        let mut planning =
            ProjectPlanning::new(project, plan("One"), CoreLimits::default()).expect("state");
        let candidate = planning
            .publish(DraftRevision::INITIAL, None, &[])
            .expect("candidate");
        let review_target =
            planning.candidate().expect("candidate").selection[&PlanningPath::Project(project)];
        let missing = RevisionPath::new(task, PathVersion::new(99).expect("version"));
        let decision = ReviewDecision::new(
            RoleAttemptPath::new(review_target, RoleKind::Reviewer, AttemptNumber::INITIAL),
            ReviewVerdict::ChangesRequested,
            vec![Finding::new(
                FindingNumber::INITIAL,
                FindingKind::Planning,
                FindingSeverity::Blocking,
                missing,
                FindingText::new("Missing evidence").expect("finding text"),
            )],
            &CoreLimits::default(),
        )
        .expect("decision");
        let evidence = PlanningReviewEvidence::new(candidate, decision).expect("evidence");
        assert_eq!(
            planning
                .record_planning_review(evidence)
                .expect_err("unfrozen subject")
                .kind(),
            ErrorKind::InvalidInput
        );
    }

    #[test]
    fn frozen_candidate_codec_excludes_review_history() {
        let (project, ..) = paths();
        let mut planning =
            ProjectPlanning::new(project, plan("One"), CoreLimits::default()).expect("state");
        planning
            .publish(DraftRevision::INITIAL, None, &[])
            .expect("candidate");
        let candidate = planning.candidate().expect("current candidate");
        let value = encode_frozen_candidate(candidate);
        let decoded =
            decode_frozen_candidate(&value, project, &planning.documents, &CoreLimits::default())
                .expect("decode");
        assert_eq!(decoded, *candidate);
        assert!(decoded.reviews().is_empty());
    }

    #[test]
    fn natural_retry_predicates_require_exact_meaning() {
        let (project, ..) = paths();
        let initial = plan("One");
        let mut planning =
            ProjectPlanning::new(project, initial.clone(), CoreLimits::default()).expect("state");
        assert!(planning.retry_create(&initial));

        let replacement = plan("Two");
        let draft = planning
            .replace_draft(DraftRevision::INITIAL, replacement.clone())
            .expect("replace");
        assert_eq!(
            planning.retry_replace(DraftRevision::INITIAL, &replacement),
            Some(draft)
        );
        assert_eq!(
            planning.retry_replace(DraftRevision::INITIAL, &plan("Other")),
            None
        );

        let candidate = planning.publish(draft, None, &[]).expect("publish");
        assert_eq!(
            planning
                .retry_publish(draft, None, None)
                .map(PlanningCandidate::reference),
            Some(candidate)
        );
        let review = accepted_review(&planning, candidate, 1);
        planning
            .record_planning_review(review.clone())
            .expect("review");
        assert!(
            planning
                .candidate()
                .is_some_and(|candidate| candidate.reviews().contains(&review))
        );
        let preview = planning
            .preview_confirmation(candidate, &[])
            .expect("preview");
        planning.confirm(&preview, &[]).expect("confirm");
        assert_eq!(
            planning.retry_confirm(candidate),
            Some(candidate.revision())
        );
        assert_eq!(
            planning
                .retry_publish(draft, None, None)
                .map(PlanningCandidate::reference),
            Some(candidate)
        );
        assert!(
            planning
                .history()
                .iter()
                .any(|entry| entry.candidate().reviews().contains(&review))
        );

        let basis = planning.accepted_revision().expect("basis");
        let draft = planning.start_draft(Some(basis)).expect("start");
        assert_eq!(
            planning.retry_start(Some(basis)).expect("retry"),
            Some(draft)
        );
        planning.abandon_draft(draft).expect("abandon");
        assert!(planning.retry_abandon_draft(draft));
        planning.set_archived(basis, true).expect("archive");
        assert!(planning.retry_archive(basis, true));
    }

    #[test]
    fn abandoned_initial_work_can_start_a_new_monotonic_draft() {
        let (project, ..) = paths();
        let mut planning =
            ProjectPlanning::new(project, plan("One"), CoreLimits::default()).expect("state");
        let candidate = planning
            .publish(DraftRevision::INITIAL, None, &[])
            .expect("candidate");
        planning
            .abandon_draft(DraftRevision::INITIAL)
            .expect("abandon draft");
        planning
            .abandon_candidate(candidate)
            .expect("abandon candidate");
        assert!(planning.retry_abandon_candidate(candidate));

        let restarted = planning
            .start_draft(None)
            .expect("restart initial planning");
        assert_eq!(restarted.get(), 2);
        assert_eq!(planning.draft().expect("draft").plan(), &plan("One"));
        assert!(planning.retry_start(None).expect("retry").is_some());
    }

    #[test]
    fn concurrent_draft_requires_explicit_rebase_after_confirmation() {
        let (project, ..) = paths();
        let mut planning =
            ProjectPlanning::new(project, plan("One"), CoreLimits::default()).expect("state");
        let candidate = planning
            .publish(DraftRevision::INITIAL, None, &[])
            .expect("candidate");
        let concurrent = planning
            .replace_draft(DraftRevision::INITIAL, plan("Concurrent"))
            .expect("concurrent edit");
        planning
            .record_planning_review(accepted_review(&planning, candidate, 1))
            .expect("review");
        let preview = planning
            .preview_confirmation(candidate, &[])
            .expect("preview");
        let accepted = planning.confirm(&preview, &[]).expect("confirm");

        assert_eq!(
            planning
                .publish(concurrent, Some(accepted), &[])
                .expect_err("stale draft basis")
                .kind(),
            ErrorKind::Stale
        );
        let replacement = plan("Rebased");
        let rebased = planning
            .rebase_draft(concurrent, accepted, replacement.clone())
            .expect("rebase");
        assert_eq!(
            planning.retry_rebase(concurrent, accepted, &replacement),
            Some(rebased)
        );
    }

    #[test]
    fn canonical_attempt_paths_can_lock_planning_prefixes() {
        let (project, _, _, _, task) = paths();
        let revision = RevisionPath::new(task, PathVersion::INITIAL);
        let attempt =
            crate::path::RoleAttemptPath::new(revision, RoleKind::Worker, AttemptNumber::INITIAL);
        assert_eq!(attempt.to_string(), "P01/I01/S01/C01/T01/V01/W01");
        assert_eq!(project.to_string(), "P01");
    }

    #[test]
    fn lifecycle_derived_locks_are_transient_and_guard_identity_changes() {
        let (project, initiative, sequence, cycle, task) = paths();
        let planning =
            ProjectPlanning::new(project, plan("One"), CoreLimits::default()).expect("state");
        let locks = [
            PlanningPath::Project(project),
            initiative,
            sequence,
            cycle,
            task,
        ]
        .into_iter()
        .collect::<BTreeSet<_>>();
        let mut guarded = planning
            .clone()
            .with_derived_locked_prefixes(locks)
            .expect("derived locks");
        let destination = PlanningPath::Initiative(InitiativePath::new(
            project,
            PathCode::new(2).expect("code"),
        ));
        assert!(
            guarded
                .move_draft_subtree(DraftRevision::INITIAL, initiative, destination)
                .is_err()
        );
        assert!(guarded.semantic_delete(DraftRevision::INITIAL).is_err());

        let projection = planning
            .with_derived_locked_prefixes([PlanningPath::Project(project)].into_iter().collect())
            .expect("project lock")
            .to_projection();
        assert!(projection.locked_prefixes.is_empty());
    }

    #[test]
    fn candidate_freezes_scope_allocation_and_scope_changes_consume_path_versions() {
        let (project, _, _, _, task) = paths();
        let first_scope = GitScope::new(
            crate::RepositoryName::new("core").expect("repository"),
            GitSelector::Subtree(RepoPath::parse("src/task").expect("path")),
        );
        let first_basis = source_basis(first_scope.clone(), 1);
        let mut planning = ProjectPlanning::new(
            project,
            plan_with_task_scope(first_scope.selector().clone()),
            CoreLimits::default(),
        )
        .expect("planning");
        let first = planning
            .publish_with_source(
                DraftRevision::INITIAL,
                None,
                &[],
                SourceBasis::empty(),
                first_basis.clone(),
            )
            .expect("publish scoped candidate");
        let candidate = planning.candidate().expect("candidate");
        assert_eq!(
            candidate.git_scopes_for(task),
            Some(&[first_scope.clone()][..])
        );
        assert_eq!(candidate.source_basis(), &first_basis);
        let task_revision = candidate.selection[&task];
        assert!(
            candidate
                .review_package()
                .git_scopes()
                .iter()
                .any(|(revision, scopes)| *revision == task_revision
                    && scopes.as_ref() == [first_scope.clone()])
        );
        assert_eq!(candidate.review_package().source_basis(), &first_basis);
        let wire = serde_json::to_value(candidate.review_package()).expect("serialize package");
        assert_eq!(
            serde_json::from_value::<PlanningReviewPackage>(wire)
                .expect("strict package round trip"),
            *candidate.review_package()
        );

        planning
            .record_planning_review(accepted_review(&planning, first, 1))
            .expect("review");
        let preview = planning
            .preview_confirmation(first, &[])
            .expect("confirmation preview");
        let accepted = planning.confirm(&preview, &[]).expect("confirm");
        let draft = planning.start_draft(Some(accepted)).expect("draft");
        let second_scope = GitScope::new(
            crate::RepositoryName::new("core").expect("repository"),
            GitSelector::Exact(RepoPath::parse("src/task/lib.rs").expect("path")),
        );
        let replaced = planning
            .replace_draft(draft, plan_with_task_scope(second_scope.selector().clone()))
            .expect("replace scope");
        let second_basis = source_basis(second_scope, 2);
        planning
            .publish_with_source(
                replaced,
                Some(accepted),
                &[],
                first_basis.clone(),
                second_basis,
            )
            .expect("publish scope change");
        let changed = planning.candidate().expect("scope-change candidate");
        assert_eq!(changed.selection[&task].version().get(), 2);
        assert!(
            changed
                .delta()
                .revised()
                .contains(&changed.selection[&task])
        );
    }

    #[test]
    fn one_planning_snapshot_rejects_overlapping_scope_owners() {
        let (project, initiative, _, _, task) = paths();
        let base = plan("One");
        let repository = crate::RepositoryName::new("core").expect("repository");
        let entities = base
            .entities()
            .map(|(path, document)| {
                let scopes = if path == initiative {
                    vec![GitScope::new(
                        repository.clone(),
                        GitSelector::Subtree(RepoPath::parse("src").expect("path")),
                    )]
                } else if path == task {
                    vec![GitScope::new(
                        repository.clone(),
                        GitSelector::Exact(RepoPath::parse("src/lib.rs").expect("path")),
                    )]
                } else {
                    Vec::new()
                };
                DraftEntity::scoped(path, document.clone(), scopes).expect("entity")
            })
            .collect::<Vec<_>>();
        assert!(
            DraftPlan::new(
                project,
                entities,
                base.dependencies().collect(),
                base.references().to_vec(),
                base.lineage().collect(),
                &CoreLimits::default(),
            )
            .is_err()
        );
    }

    #[test]
    fn candidate_replay_retains_the_publication_time_repository_basis() {
        let (project, _, _, _, _) = paths();
        let scope = GitScope::new(
            crate::RepositoryName::new("core").expect("repository"),
            GitSelector::Subtree(RepoPath::parse("src/task").expect("path")),
        );
        let initial_source = source_basis(scope.clone(), 1);
        let mut planning = ProjectPlanning::new(
            project,
            plan_with_task_scope_and_body(scope.selector().clone(), "One"),
            CoreLimits::default(),
        )
        .expect("planning");
        let initial = planning
            .publish_with_source(
                DraftRevision::INITIAL,
                None,
                &[],
                SourceBasis::empty(),
                initial_source,
            )
            .expect("initial publication");
        planning
            .record_planning_review(accepted_review(&planning, initial, 1))
            .expect("review");
        let preview = planning
            .preview_confirmation(initial, &[])
            .expect("confirmation preview");
        let accepted = planning.confirm(&preview, &[]).expect("confirmation");

        let draft = planning.start_draft(Some(accepted)).expect("draft");
        let draft = planning
            .replace_draft(
                draft,
                plan_with_task_scope_and_body(scope.selector().clone(), "Two"),
            )
            .expect("replacement");
        let adopted_source = source_basis(scope, 2);
        planning
            .publish_with_source(
                draft,
                Some(accepted),
                &[],
                adopted_source.clone(),
                adopted_source.clone(),
            )
            .expect("publication after repository adoption");
        assert_eq!(
            planning
                .candidate()
                .expect("candidate")
                .before_source_basis(),
            &adopted_source
        );

        let candidate = planning.candidate().expect("candidate");
        let encoded = encode_frozen_candidate(candidate);
        let decoded = decode_frozen_candidate(
            &encoded,
            project,
            &planning.documents,
            &CoreLimits::default(),
        )
        .expect("frozen candidate codec preserves nonempty source bases");
        assert_eq!(decoded.before_source_basis(), &adopted_source);
        assert_eq!(decoded.source_basis(), &adopted_source);

        let mut projection = planning.to_projection();
        projection.candidate = Some(decoded);
        let expected = projection.clone();
        let rebuilt = ProjectPlanning::from_projection(projection.clone(), CoreLimits::default())
            .expect("candidate replay uses its frozen publication basis");
        assert_eq!(rebuilt.to_projection(), expected);

        let mut malformed_package = encode_review_package(candidate.review_package());
        let Value::Record { fields, .. } = &mut malformed_package else {
            panic!("review package has a record encoding");
        };
        fields[14] = encode_source_basis(&SourceBasis::empty());
        let malformed_json =
            serde_json::to_vec(&malformed_package.encode()).expect("serialize malformed bytes");
        let error = serde_json::from_slice::<PlanningReviewPackage>(&malformed_json)
            .expect_err("public package decode rejects incomplete source coverage");
        assert!(error.to_string().contains("does not exactly cover"));
    }

    #[test]
    fn publication_scope_coverage_is_independent_of_planning_path_order() {
        let (project, _, _, _, task) = paths();
        let base = plan("One");
        let project_scope = GitScope::new(
            crate::RepositoryName::new("zeta").expect("repository"),
            GitSelector::Exact(RepoPath::parse("project.toml").expect("path")),
        );
        let task_scope = GitScope::new(
            crate::RepositoryName::new("alpha").expect("repository"),
            GitSelector::Subtree(RepoPath::parse("src/task").expect("path")),
        );
        let entities = base
            .entities()
            .map(|(path, document)| {
                let scopes = if path == PlanningPath::Project(project) {
                    vec![project_scope.clone()]
                } else if path == task {
                    vec![task_scope.clone()]
                } else {
                    Vec::new()
                };
                DraftEntity::scoped(path, document.clone(), scopes).expect("entity")
            })
            .collect::<Vec<_>>();
        let plan = DraftPlan::new(
            project,
            entities,
            base.dependencies().collect(),
            base.references().to_vec(),
            base.lineage().collect(),
            &CoreLimits::default(),
        )
        .expect("scoped plan");
        let source = SourceBasis::new(vec![
            SourceRevision::new(project_scope, crate::RepositoryRevision::INITIAL),
            SourceRevision::new(task_scope, crate::RepositoryRevision::INITIAL),
        ])
        .expect("scope-sorted source basis");
        let mut planning =
            ProjectPlanning::new(project, plan, CoreLimits::default()).expect("planning");
        planning
            .publish_with_source(
                DraftRevision::INITIAL,
                None,
                &[],
                SourceBasis::empty(),
                source,
            )
            .expect("path order does not constrain source-basis order");
        ProjectPlanning::from_projection(planning.to_projection(), CoreLimits::default())
            .expect("canonical replay is independent of planning-path scope order");
    }
}
