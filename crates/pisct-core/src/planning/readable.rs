//! Human-readable projections, never fed to the authoritative storage codec.

use super::*;

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct ReviewDocumentView {
    revision: RevisionPath,
    document: PlanningDocument,
}
impl ReviewDocumentView {
    #[must_use]
    pub const fn revision(&self) -> RevisionPath {
        self.revision
    }
    #[must_use]
    pub const fn document(&self) -> &PlanningDocument {
        &self.document
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct ReviewScopesView {
    revision: RevisionPath,
    scopes: Box<[GitScope]>,
}
impl ReviewScopesView {
    #[must_use]
    pub const fn revision(&self) -> RevisionPath {
        self.revision
    }
    #[must_use]
    pub fn scopes(&self) -> &[GitScope] {
        &self.scopes
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct CandidateDeltaView {
    added: Box<[RevisionPath]>,
    revised: Box<[RevisionPath]>,
    removed: Box<[RevisionPath]>,
    affected: Box<[PlanningPath]>,
}
impl CandidateDeltaView {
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

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct ExpandedReferenceView {
    name: ReferenceName,
    target: RevisionLocator,
    heading: Heading,
    body: MarkdownBody,
}
impl From<&ExpandedReference> for ExpandedReferenceView {
    fn from(value: &ExpandedReference) -> Self {
        Self {
            name: value.name().clone(),
            target: value.target().clone(),
            heading: value.heading().clone(),
            body: value.body().clone(),
        }
    }
}
impl ExpandedReferenceView {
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

/// Complete, structured review evidence; no integer-array storage encoding.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct PlanningReviewPackageView {
    candidate: CandidateReference,
    basis: Option<ProjectRevision>,
    delta: CandidateDeltaView,
    before_documents: Box<[ReviewDocumentView]>,
    documents: Box<[ReviewDocumentView]>,
    before_git_scopes: Box<[ReviewScopesView]>,
    git_scopes: Box<[ReviewScopesView]>,
    before_dependencies: Box<[crate::Dependency]>,
    dependencies: Box<[crate::Dependency]>,
    before_lineage: Box<[Lineage]>,
    lineage: Box<[Lineage]>,
    before_references: Box<[ExpandedReferenceView]>,
    references: Box<[ExpandedReferenceView]>,
    before_source_basis: SourceBasis,
    source_basis: SourceBasis,
    active_conflicts: Box<[LivePlanningOwner]>,
}
impl From<&PlanningReviewPackage> for PlanningReviewPackageView {
    fn from(value: &PlanningReviewPackage) -> Self {
        let documents = |entries: &[(RevisionPath, PlanningDocument)]| {
            entries
                .iter()
                .map(|(revision, document)| ReviewDocumentView {
                    revision: *revision,
                    document: document.clone(),
                })
                .collect()
        };
        let scopes = |entries: &[(RevisionPath, Box<[GitScope]>)]| {
            entries
                .iter()
                .map(|(revision, scopes)| ReviewScopesView {
                    revision: *revision,
                    scopes: scopes.clone(),
                })
                .collect()
        };
        Self {
            candidate: value.candidate(),
            basis: value.basis(),
            delta: CandidateDeltaView {
                added: value.delta().added().into(),
                revised: value.delta().revised().into(),
                removed: value.delta().removed().into(),
                affected: value.delta().affected().into(),
            },
            before_documents: documents(value.before_documents()),
            documents: documents(value.documents()),
            before_git_scopes: scopes(value.before_git_scopes()),
            git_scopes: scopes(value.git_scopes()),
            before_dependencies: value.before_dependencies().into(),
            dependencies: value.dependencies().into(),
            before_lineage: value.before_lineage().into(),
            lineage: value.lineage().into(),
            before_references: value.before_references().iter().map(Into::into).collect(),
            references: value.references().iter().map(Into::into).collect(),
            before_source_basis: value.before_source_basis().clone(),
            source_basis: value.source_basis().clone(),
            active_conflicts: value.active_conflicts().into(),
        }
    }
}
impl PlanningReviewPackageView {
    #[must_use]
    pub const fn candidate(&self) -> CandidateReference {
        self.candidate
    }
    #[must_use]
    pub const fn basis(&self) -> Option<ProjectRevision> {
        self.basis
    }
    #[must_use]
    pub const fn delta(&self) -> &CandidateDeltaView {
        &self.delta
    }
    #[must_use]
    pub fn before_documents(&self) -> &[ReviewDocumentView] {
        &self.before_documents
    }
    #[must_use]
    pub fn documents(&self) -> &[ReviewDocumentView] {
        &self.documents
    }
    #[must_use]
    pub fn before_git_scopes(&self) -> &[ReviewScopesView] {
        &self.before_git_scopes
    }
    #[must_use]
    pub fn git_scopes(&self) -> &[ReviewScopesView] {
        &self.git_scopes
    }
    #[must_use]
    pub fn before_dependencies(&self) -> &[crate::Dependency] {
        &self.before_dependencies
    }
    #[must_use]
    pub fn dependencies(&self) -> &[crate::Dependency] {
        &self.dependencies
    }
    #[must_use]
    pub fn before_lineage(&self) -> &[Lineage] {
        &self.before_lineage
    }
    #[must_use]
    pub fn lineage(&self) -> &[Lineage] {
        &self.lineage
    }
    #[must_use]
    pub fn before_references(&self) -> &[ExpandedReferenceView] {
        &self.before_references
    }
    #[must_use]
    pub fn references(&self) -> &[ExpandedReferenceView] {
        &self.references
    }
    #[must_use]
    pub const fn before_source_basis(&self) -> &SourceBasis {
        &self.before_source_basis
    }
    #[must_use]
    pub const fn source_basis(&self) -> &SourceBasis {
        &self.source_basis
    }
    #[must_use]
    pub fn active_conflicts(&self) -> &[LivePlanningOwner] {
        &self.active_conflicts
    }
}
