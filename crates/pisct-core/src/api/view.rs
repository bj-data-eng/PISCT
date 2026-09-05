use super::*;

/// One bounded lexical page of workspace names known to core authority.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct WorkspaceNamesPage {
    workspaces: Box<[WorkspaceName]>,
    next: Option<WorkspaceName>,
}

impl WorkspaceNamesPage {
    pub(crate) fn new(
        workspaces: impl Into<Box<[WorkspaceName]>>,
        next: Option<WorkspaceName>,
    ) -> crate::Result<Self> {
        let workspaces = workspaces.into();
        if workspaces.windows(2).any(|pair| pair[0] >= pair[1])
            || next
                .as_ref()
                .is_some_and(|cursor| workspaces.last() != Some(cursor))
        {
            return Err(invalid("workspace-name page is not canonical"));
        }
        Ok(Self { workspaces, next })
    }

    #[must_use]
    pub fn workspaces(&self) -> &[WorkspaceName] {
        &self.workspaces
    }

    #[must_use]
    pub const fn next(&self) -> Option<&WorkspaceName> {
        self.next.as_ref()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WorkspaceNamesPageWire {
    workspaces: Box<[WorkspaceName]>,
    next: Option<WorkspaceName>,
}

impl<'de> Deserialize<'de> for WorkspaceNamesPage {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = WorkspaceNamesPageWire::deserialize(deserializer)?;
        Self::new(wire.workspaces, wire.next).map_err(serde::de::Error::custom)
    }
}

/// One bounded canonical page of workspace-local projects.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct WorkspaceProjectsPage {
    workspace: WorkspaceName,
    projects: Box<[ProjectSnapshot]>,
    next: Option<ProjectPath>,
}

impl WorkspaceProjectsPage {
    pub(crate) fn new(
        workspace: WorkspaceName,
        projects: impl Into<Box<[ProjectSnapshot]>>,
        next: Option<ProjectPath>,
    ) -> crate::Result<Self> {
        let projects = projects.into();
        if projects
            .windows(2)
            .any(|pair| pair[0].project() >= pair[1].project())
            || projects
                .iter()
                .any(|project| project.project().workspace() != &workspace)
            || next.is_some_and(|cursor| {
                projects
                    .last()
                    .is_none_or(|last| last.project().project() != cursor)
            })
        {
            return Err(invalid("workspace project page is not canonical"));
        }
        Ok(Self {
            workspace,
            projects,
            next,
        })
    }

    #[must_use]
    pub const fn workspace(&self) -> &WorkspaceName {
        &self.workspace
    }
    #[must_use]
    pub fn projects(&self) -> &[ProjectSnapshot] {
        &self.projects
    }
    #[must_use]
    pub const fn next(&self) -> Option<ProjectPath> {
        self.next
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WorkspaceProjectsPageWire {
    workspace: WorkspaceName,
    projects: Box<[ProjectSnapshot]>,
    next: Option<ProjectPath>,
}

impl<'de> Deserialize<'de> for WorkspaceProjectsPage {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = WorkspaceProjectsPageWire::deserialize(deserializer)?;
        Self::new(wire.workspace, wire.projects, wire.next).map_err(serde::de::Error::custom)
    }
}

/// One path-only entry in a current planning outline.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct PlanningOutlineEntry {
    path: crate::PlanningPath,
    revision: Option<crate::RevisionPath>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PlanningOutlineEntryWire {
    path: crate::PlanningPath,
    revision: Option<crate::RevisionPath>,
}

impl<'de> Deserialize<'de> for PlanningOutlineEntry {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = PlanningOutlineEntryWire::deserialize(deserializer)?;
        match wire.revision {
            Some(revision) => Self::accepted(wire.path, revision),
            None => Ok(Self::draft(wire.path)),
        }
        .map_err(serde::de::Error::custom)
    }
}

impl PlanningOutlineEntry {
    pub(crate) fn draft(path: crate::PlanningPath) -> Self {
        Self {
            path,
            revision: None,
        }
    }
    pub(crate) fn accepted(
        path: crate::PlanningPath,
        revision: crate::RevisionPath,
    ) -> crate::Result<Self> {
        if revision.path() != path {
            return Err(invalid("outline revision does not belong to its path"));
        }
        Ok(Self {
            path,
            revision: Some(revision),
        })
    }
    #[must_use]
    pub const fn path(self) -> crate::PlanningPath {
        self.path
    }
    #[must_use]
    pub const fn revision(self) -> Option<crate::RevisionPath> {
        self.revision
    }
}

/// Bounded path-only view of one exact current planning selection.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct PlanningOutlinePage {
    project: ProjectKey,
    epoch: ProjectEpoch,
    source: PlanningOutlineSource,
    entries: Box<[PlanningOutlineEntry]>,
    next: Option<crate::PlanningPath>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PlanningOutlinePageWire {
    project: ProjectKey,
    epoch: ProjectEpoch,
    source: PlanningOutlineSource,
    entries: Vec<PlanningOutlineEntry>,
    next: Option<crate::PlanningPath>,
}

impl<'de> Deserialize<'de> for PlanningOutlinePage {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = PlanningOutlinePageWire::deserialize(deserializer)?;
        Self::new(
            wire.project,
            wire.epoch,
            wire.source,
            wire.entries,
            wire.next,
        )
        .map_err(serde::de::Error::custom)
    }
}

impl PlanningOutlinePage {
    pub(crate) fn new(
        project: ProjectKey,
        epoch: ProjectEpoch,
        source: PlanningOutlineSource,
        entries: Vec<PlanningOutlineEntry>,
        next: Option<crate::PlanningPath>,
    ) -> crate::Result<Self> {
        if entries.windows(2).any(|pair| pair[0].path >= pair[1].path)
            || entries
                .iter()
                .any(|entry| entry.path.project() != project.project())
            || entries.iter().any(|entry| match source {
                PlanningOutlineSource::Draft(_) => entry.revision.is_some(),
                PlanningOutlineSource::Accepted(_) => entry.revision.is_none(),
            })
            || next.is_some_and(|cursor| entries.last().is_none_or(|last| last.path != cursor))
        {
            return Err(invalid("planning outline page is not canonical"));
        }
        Ok(Self {
            project,
            epoch,
            source,
            entries: entries.into_boxed_slice(),
            next,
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
    pub const fn source(&self) -> PlanningOutlineSource {
        self.source
    }
    #[must_use]
    pub fn entries(&self) -> &[PlanningOutlineEntry] {
        &self.entries
    }
    #[must_use]
    pub const fn next(&self) -> Option<crate::PlanningPath> {
        self.next
    }
}

/// One exact complete document from a mutable draft.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct DraftDocument {
    project: ProjectKey,
    epoch: ProjectEpoch,
    draft: DraftRevision,
    path: crate::PlanningPath,
    document: crate::PlanningDocument,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DraftDocumentWire {
    project: ProjectKey,
    epoch: ProjectEpoch,
    draft: DraftRevision,
    path: crate::PlanningPath,
    document: crate::PlanningDocument,
}

impl<'de> Deserialize<'de> for DraftDocument {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = DraftDocumentWire::deserialize(deserializer)?;
        Self::new(
            wire.project,
            wire.epoch,
            wire.draft,
            wire.path,
            wire.document,
        )
        .map_err(serde::de::Error::custom)
    }
}

impl DraftDocument {
    pub(crate) fn new(
        project: ProjectKey,
        epoch: ProjectEpoch,
        draft: DraftRevision,
        path: crate::PlanningPath,
        document: crate::PlanningDocument,
    ) -> crate::Result<Self> {
        if path.project() != project.project() {
            return Err(invalid("draft document belongs to another project"));
        }
        Ok(Self {
            project,
            epoch,
            draft,
            path,
            document,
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
    pub const fn path(&self) -> crate::PlanningPath {
        self.path
    }
    #[must_use]
    pub const fn document(&self) -> &crate::PlanningDocument {
        &self.document
    }
}

/// One exact current clause from a mutable draft document.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct DraftClause {
    project: ProjectKey,
    epoch: ProjectEpoch,
    draft: DraftRevision,
    path: crate::PlanningPath,
    clause: crate::ClauseNumber,
    heading: crate::Heading,
    body: crate::MarkdownBody,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DraftClauseWire {
    project: ProjectKey,
    epoch: ProjectEpoch,
    draft: DraftRevision,
    path: crate::PlanningPath,
    clause: crate::ClauseNumber,
    heading: crate::Heading,
    body: crate::MarkdownBody,
}

impl<'de> Deserialize<'de> for DraftClause {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = DraftClauseWire::deserialize(deserializer)?;
        Self::new(
            wire.project,
            wire.epoch,
            wire.draft,
            wire.path,
            wire.clause,
            wire.heading,
            wire.body,
        )
        .map_err(serde::de::Error::custom)
    }
}

impl DraftClause {
    pub(crate) fn new(
        project: ProjectKey,
        epoch: ProjectEpoch,
        draft: DraftRevision,
        path: crate::PlanningPath,
        clause: crate::ClauseNumber,
        heading: crate::Heading,
        body: crate::MarkdownBody,
    ) -> crate::Result<Self> {
        if path.project() != project.project() {
            return Err(invalid("draft clause belongs to another project"));
        }
        Ok(Self {
            project,
            epoch,
            draft,
            path,
            clause,
            heading,
            body,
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
    pub const fn path(&self) -> crate::PlanningPath {
        self.path
    }
    #[must_use]
    pub const fn clause(&self) -> &crate::ClauseNumber {
        &self.clause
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

/// Current project state, live owners, and one bounded authority page.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectInspection {
    snapshot: ProjectSnapshot,
    authorities: Box<[crate::ActionAuthority]>,
    next: Option<ActionCursor>,
    live_executions: Box<[crate::ExecutionReference]>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectInspectionWire {
    snapshot: ProjectSnapshot,
    authorities: Vec<crate::ActionAuthority>,
    next: Option<ActionCursor>,
    live_executions: Vec<crate::ExecutionReference>,
}

impl<'de> Deserialize<'de> for ProjectInspection {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = ProjectInspectionWire::deserialize(deserializer)?;
        Self::new(
            wire.snapshot,
            wire.authorities,
            wire.next,
            wire.live_executions,
        )
        .map_err(serde::de::Error::custom)
    }
}

impl ProjectInspection {
    pub(crate) fn new(
        snapshot: ProjectSnapshot,
        authorities: Vec<crate::ActionAuthority>,
        next: Option<ActionCursor>,
        live_executions: Vec<crate::ExecutionReference>,
    ) -> crate::Result<Self> {
        if authorities
            .windows(2)
            .any(|pair| pair[0].canonical_sort_key() >= pair[1].canonical_sort_key())
            || authorities
                .iter()
                .any(|authority| authority.target().project() != snapshot.project().project())
            || live_executions.windows(2).any(|pair| pair[0] >= pair[1])
            || live_executions
                .iter()
                .any(|execution| execution.project() != snapshot.project())
            || next.is_some_and(|cursor| {
                authorities.last().is_none_or(|last| {
                    last.action() != cursor.action() || last.target() != cursor.target()
                })
            })
        {
            return Err(invalid("project inspection is not canonical"));
        }
        Ok(Self {
            snapshot,
            authorities: authorities.into_boxed_slice(),
            next,
            live_executions: live_executions.into_boxed_slice(),
        })
    }
    #[must_use]
    pub const fn snapshot(&self) -> &ProjectSnapshot {
        &self.snapshot
    }
    #[must_use]
    pub fn authorities(&self) -> &[crate::ActionAuthority] {
        &self.authorities
    }
    #[must_use]
    pub const fn next(&self) -> Option<ActionCursor> {
        self.next
    }
    #[must_use]
    pub fn live_executions(&self) -> &[crate::ExecutionReference] {
        &self.live_executions
    }
}

/// Current planning projection for one project.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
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
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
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
        Self::with_document_byte_limit(
            project,
            epoch,
            accepted,
            content,
            limits,
            limits.max_review_package_bytes(),
        )
    }

    /// The generation projection selects only a different aggregate read bound;
    /// every document, collection, graph, and reference invariant remains shared.
    pub(crate) fn with_document_byte_limit(
        project: ProjectKey,
        epoch: ProjectEpoch,
        accepted: ProjectRevision,
        content: AcceptedPlanningContent,
        limits: &crate::CoreLimits,
        document_byte_limit: usize,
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
        if document_bytes > document_byte_limit {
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

/// Provider-neutral summary of one persisted lifecycle execution.
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ExecutionInspection {
    reference: crate::ExecutionReference,
    action: crate::ActionKind,
    target: crate::ActionTarget,
    contract_revision: crate::CompletionContractRevision,
    capability: Option<crate::HostCapabilityId>,
    live: bool,
}

impl ExecutionInspection {
    pub(crate) const fn new(
        reference: crate::ExecutionReference,
        action: crate::ActionKind,
        target: crate::ActionTarget,
        contract_revision: crate::CompletionContractRevision,
        capability: Option<crate::HostCapabilityId>,
        live: bool,
    ) -> Self {
        Self {
            reference,
            action,
            target,
            contract_revision,
            capability,
            live,
        }
    }

    #[must_use]
    pub const fn reference(&self) -> &crate::ExecutionReference {
        &self.reference
    }

    #[must_use]
    pub const fn action(&self) -> crate::ActionKind {
        self.action
    }

    #[must_use]
    pub const fn target(&self) -> crate::ActionTarget {
        self.target
    }

    #[must_use]
    pub const fn contract_revision(&self) -> crate::CompletionContractRevision {
        self.contract_revision
    }

    #[must_use]
    pub const fn capability(&self) -> Option<crate::HostCapabilityId> {
        self.capability
    }

    #[must_use]
    pub const fn is_live(&self) -> bool {
        self.live
    }
}

/// Provider-neutral summary of one immutable lifecycle completion.
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CompletionInspection {
    reference: crate::CompletionReference,
    completed_at: crate::ProjectEpoch,
    accepted: bool,
}

impl CompletionInspection {
    pub(crate) const fn new(
        reference: crate::CompletionReference,
        completed_at: crate::ProjectEpoch,
        accepted: bool,
    ) -> Self {
        Self {
            reference,
            completed_at,
            accepted,
        }
    }

    #[must_use]
    pub const fn reference(&self) -> &crate::CompletionReference {
        &self.reference
    }

    #[must_use]
    pub const fn completed_at(&self) -> crate::ProjectEpoch {
        self.completed_at
    }

    #[must_use]
    pub const fn is_accepted(&self) -> bool {
        self.accepted
    }
}

/// Current normalized lifecycle records plus derived action authority.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct LifecycleSnapshot {
    project: ProjectKey,
    epoch: ProjectEpoch,
    basis: crate::LifecycleBasisState,
    authorities: Box<[crate::ActionAuthority]>,
    live_executions: Box<[crate::ExecutionReference]>,
}

impl LifecycleSnapshot {
    pub(crate) fn new(
        project: ProjectKey,
        epoch: ProjectEpoch,
        basis: crate::LifecycleBasisState,
        authorities: impl Into<Box<[crate::ActionAuthority]>>,
        live_executions: impl Into<Box<[crate::ExecutionReference]>>,
    ) -> crate::Result<Self> {
        let authorities = authorities.into();
        let live_executions = live_executions.into();
        if authorities
            .iter()
            .any(|authority| authority.target().project() != project.project())
            || authorities
                .windows(2)
                .any(|pair| pair[0].canonical_sort_key() >= pair[1].canonical_sort_key())
            || live_executions.windows(2).any(|pair| pair[0] >= pair[1])
            || live_executions
                .iter()
                .any(|execution| execution.project() != &project)
        {
            return Err(invalid(
                "lifecycle snapshot must be canonical and project-local",
            ));
        }
        Ok(Self {
            project,
            epoch,
            basis,
            authorities,
            live_executions,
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
    pub const fn basis(&self) -> &crate::LifecycleBasisState {
        &self.basis
    }

    #[must_use]
    pub fn authorities(&self) -> &[crate::ActionAuthority] {
        &self.authorities
    }

    #[must_use]
    pub fn live_executions(&self) -> &[crate::ExecutionReference] {
        &self.live_executions
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LifecycleSnapshotWire {
    project: ProjectKey,
    epoch: ProjectEpoch,
    basis: crate::LifecycleBasisState,
    authorities: Box<[crate::ActionAuthority]>,
    live_executions: Box<[crate::ExecutionReference]>,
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
            wire.basis,
            wire.authorities,
            wire.live_executions,
        )
        .map_err(serde::de::Error::custom)
    }
}
