use super::*;

/// Exact existence and epoch precondition for a project mutation.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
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
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
struct CreateProjectDraftWire {
    project: ProjectKey,
    guard: ProjectGuard,
    plan: DraftPlan,
}

#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(
    CreateProjectDraft,
    CreateProjectDraftWire,
    "CreateProjectDraft"
);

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
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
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
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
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

/// One atomic edit to a mutable project draft.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    deny_unknown_fields,
    tag = "edit",
    content = "value",
    rename_all = "snake_case"
)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub enum DraftEdit {
    CreateEntity(DraftEntity),
    ReplaceDocument(DraftDocumentReplacement),
    EditDocument(DraftDocumentEdits),
    RemoveSubtree(DraftSubtreeRemoval),
    MoveSubtree(DraftSubtreeMove),
    SetGitScopes(DraftGitScopes),
    AddDependency(DraftDependency),
    RemoveDependency(DraftDependency),
    AddReference(DraftReference),
    RemoveReference(ReferenceName),
    AddLineage(DraftLineage),
    RemoveLineage(DraftLineage),
}

impl DraftEdit {
    pub(crate) fn mutation_count(&self) -> usize {
        match self {
            Self::EditDocument(edit) => edit.edits.len(),
            _ => 1,
        }
    }

    pub(crate) fn belongs_to(&self, project: ProjectPath) -> bool {
        match self {
            Self::CreateEntity(entity) => entity.path().project() == project,
            Self::ReplaceDocument(edit) => edit.path.project() == project,
            Self::EditDocument(edit) => edit.path.project() == project,
            Self::RemoveSubtree(edit) => edit.root.project() == project,
            Self::MoveSubtree(edit) => {
                edit.source.project() == project && edit.destination.project() == project
            }
            Self::SetGitScopes(edit) => edit.path.project() == project,
            Self::AddDependency(edge) | Self::RemoveDependency(edge) => {
                edge.predecessor().project() == project && edge.dependent().project() == project
            }
            Self::AddReference(reference) => reference.target().project() == project,
            Self::RemoveReference(_) => true,
            Self::AddLineage(edge) | Self::RemoveLineage(edge) => {
                edge.source().project() == project && edge.target().project() == project
            }
        }
    }
}

/// Replaces one exact selected path's complete structured document.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct DraftDocumentReplacement {
    path: crate::PlanningPath,
    document: crate::PlanningDocument,
}

impl DraftDocumentReplacement {
    #[must_use]
    pub const fn new(path: crate::PlanningPath, document: crate::PlanningDocument) -> Self {
        Self { path, document }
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

/// Ordered clause edits applied to one exact selected path before validation.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct DraftDocumentEdits {
    path: crate::PlanningPath,
    edits: Box<[crate::SectionEdit]>,
}

impl DraftDocumentEdits {
    pub fn new(
        path: crate::PlanningPath,
        edits: impl Into<Box<[crate::SectionEdit]>>,
    ) -> crate::Result<Self> {
        let edits = edits.into();
        if edits.is_empty() {
            return Err(invalid("document edit list must not be empty"));
        }
        Ok(Self { path, edits })
    }

    #[must_use]
    pub const fn path(&self) -> crate::PlanningPath {
        self.path
    }

    #[must_use]
    pub fn edits(&self) -> &[crate::SectionEdit] {
        &self.edits
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
struct DraftDocumentEditsWire {
    path: crate::PlanningPath,
    edits: Box<[crate::SectionEdit]>,
}

#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(
    DraftDocumentEdits,
    DraftDocumentEditsWire,
    "DraftDocumentEdits"
);

impl<'de> Deserialize<'de> for DraftDocumentEdits {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = DraftDocumentEditsWire::deserialize(deserializer)?;
        Self::new(wire.path, wire.edits).map_err(serde::de::Error::custom)
    }
}

/// Removes one selected non-project path and every selected descendant.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct DraftSubtreeRemoval {
    root: crate::PlanningPath,
}

impl DraftSubtreeRemoval {
    pub fn new(root: crate::PlanningPath) -> crate::Result<Self> {
        if root.kind() == EntityKind::Project {
            return Err(invalid("a draft patch cannot remove the project root"));
        }
        Ok(Self { root })
    }

    #[must_use]
    pub const fn root(self) -> crate::PlanningPath {
        self.root
    }
}

impl<'de> Deserialize<'de> for DraftSubtreeRemoval {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Wire {
            root: crate::PlanningPath,
        }
        Self::new(Wire::deserialize(deserializer)?.root).map_err(serde::de::Error::custom)
    }
}

/// Moves one wholly unissued subtree to a compatible unused path.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct DraftSubtreeMove {
    source: crate::PlanningPath,
    destination: crate::PlanningPath,
}

impl DraftSubtreeMove {
    pub fn new(
        source: crate::PlanningPath,
        destination: crate::PlanningPath,
    ) -> crate::Result<Self> {
        if source.kind() == EntityKind::Project
            || source.kind() != destination.kind()
            || source.project() != destination.project()
        {
            return Err(invalid(
                "draft subtree move requires compatible non-project paths",
            ));
        }
        Ok(Self {
            source,
            destination,
        })
    }

    #[must_use]
    pub const fn source(self) -> crate::PlanningPath {
        self.source
    }

    #[must_use]
    pub const fn destination(self) -> crate::PlanningPath {
        self.destination
    }
}

impl<'de> Deserialize<'de> for DraftSubtreeMove {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Wire {
            source: crate::PlanningPath,
            destination: crate::PlanningPath,
        }
        let wire = Wire::deserialize(deserializer)?;
        Self::new(wire.source, wire.destination).map_err(serde::de::Error::custom)
    }
}

/// Replaces the complete canonical Git-scope set for one selected path.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct DraftGitScopes {
    path: crate::PlanningPath,
    scopes: Box<[crate::GitScope]>,
}

impl DraftGitScopes {
    #[must_use]
    pub fn new(path: crate::PlanningPath, scopes: impl Into<Box<[crate::GitScope]>>) -> Self {
        Self {
            path,
            scopes: scopes.into(),
        }
    }

    #[must_use]
    pub const fn path(&self) -> crate::PlanningPath {
        self.path
    }

    #[must_use]
    pub fn scopes(&self) -> &[crate::GitScope] {
        &self.scopes
    }
}

/// Applies a bounded edit set to one exact mutable draft in one transition.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PatchDraft {
    project: ProjectKey,
    epoch: ProjectEpoch,
    draft: DraftRevision,
    edits: Box<[DraftEdit]>,
}

impl PatchDraft {
    pub fn new(
        project: ProjectKey,
        epoch: ProjectEpoch,
        draft: DraftRevision,
        edits: impl Into<Box<[DraftEdit]>>,
    ) -> crate::Result<Self> {
        let edits = edits.into();
        if edits.is_empty() {
            return Err(invalid("draft patch must contain at least one edit"));
        }
        if edits.iter().any(|edit| !edit.belongs_to(project.project())) {
            return Err(invalid("draft patch cannot cross project boundaries"));
        }
        Ok(Self {
            project,
            epoch,
            draft,
            edits,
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
    pub fn edits(&self) -> &[DraftEdit] {
        &self.edits
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
struct PatchDraftWire {
    project: ProjectKey,
    epoch: ProjectEpoch,
    draft: DraftRevision,
    edits: Box<[DraftEdit]>,
}

#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(PatchDraft, PatchDraftWire, "PatchDraft");

impl<'de> Deserialize<'de> for PatchDraft {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = PatchDraftWire::deserialize(deserializer)?;
        Self::new(wire.project, wire.epoch, wire.draft, wire.edits)
            .map_err(serde::de::Error::custom)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
struct RebaseDraftWire {
    project: ProjectKey,
    epoch: ProjectEpoch,
    draft: DraftRevision,
    accepted: ProjectRevision,
    plan: DraftPlan,
}

#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(RebaseDraft, RebaseDraftWire, "RebaseDraft");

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
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
struct PublishDraftWire {
    project: ProjectKey,
    epoch: ProjectEpoch,
    draft: DraftRevision,
    accepted: Option<ProjectRevision>,
    supersedes: Option<CandidateReference>,
}

#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(PublishDraft, PublishDraftWire, "PublishDraft");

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
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
struct ConfirmCandidateWire {
    project: ProjectKey,
    epoch: ProjectEpoch,
    candidate: CandidateReference,
}

#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(
    ConfirmCandidate,
    ConfirmCandidateWire,
    "ConfirmCandidate"
);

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
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
struct AbandonCandidateWire {
    project: ProjectKey,
    epoch: ProjectEpoch,
    candidate: CandidateReference,
}

#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(
    AbandonCandidate,
    AbandonCandidateWire,
    "AbandonCandidate"
);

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
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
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
