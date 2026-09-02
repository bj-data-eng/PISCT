use super::*;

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
