use super::*;

const MAX_INSPECTION_PAGE: u16 = 256;

/// Positive bounded number of entries returned by one inspection query.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(transparent)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub struct InspectionPageSize(
    #[cfg_attr(feature = "json-schema", schemars(range(min = 1, max = 256)))] u16,
);

impl InspectionPageSize {
    pub fn new(value: u16) -> crate::Result<Self> {
        if value == 0 || value > MAX_INSPECTION_PAGE {
            return Err(invalid(format!(
                "inspection page size must be between 1 and {MAX_INSPECTION_PAGE}",
            )));
        }
        Ok(Self(value))
    }

    #[must_use]
    pub const fn get(self) -> usize {
        self.0 as usize
    }
}

impl<'de> Deserialize<'de> for InspectionPageSize {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        Self::new(u16::deserialize(deserializer)?).map_err(serde::de::Error::custom)
    }
}

/// Reads a bounded lexical page of workspace names known to core authority.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct WorkspaceNamesQuery {
    after: Option<WorkspaceName>,
    limit: InspectionPageSize,
}

impl WorkspaceNamesQuery {
    #[must_use]
    pub const fn new(after: Option<WorkspaceName>, limit: InspectionPageSize) -> Self {
        Self { after, limit }
    }

    #[must_use]
    pub const fn after(&self) -> Option<&WorkspaceName> {
        self.after.as_ref()
    }

    #[must_use]
    pub const fn limit(&self) -> InspectionPageSize {
        self.limit
    }
}

/// Reads a bounded canonical page of projects in one workspace.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct WorkspaceProjectsQuery {
    workspace: WorkspaceName,
    after: Option<ProjectPath>,
    limit: InspectionPageSize,
}

impl WorkspaceProjectsQuery {
    #[must_use]
    pub const fn new(
        workspace: WorkspaceName,
        after: Option<ProjectPath>,
        limit: InspectionPageSize,
    ) -> Self {
        Self {
            workspace,
            after,
            limit,
        }
    }

    #[must_use]
    pub const fn workspace(&self) -> &WorkspaceName {
        &self.workspace
    }

    #[must_use]
    pub const fn after(&self) -> Option<ProjectPath> {
        self.after
    }

    #[must_use]
    pub const fn limit(&self) -> InspectionPageSize {
        self.limit
    }
}

/// Exact current planning selection used by an outline query.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub enum PlanningOutlineSource {
    Draft(DraftRevision),
    Accepted(ProjectRevision),
}

/// Reads a bounded path-only planning outline without document bodies.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PlanningOutlineQuery {
    project: ProjectKey,
    epoch: ProjectEpoch,
    source: PlanningOutlineSource,
    after: Option<crate::PlanningPath>,
    limit: InspectionPageSize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
struct PlanningOutlineQueryWire {
    project: ProjectKey,
    epoch: ProjectEpoch,
    source: PlanningOutlineSource,
    after: Option<crate::PlanningPath>,
    limit: InspectionPageSize,
}

#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(
    PlanningOutlineQuery,
    PlanningOutlineQueryWire,
    "PlanningOutlineQuery"
);

impl<'de> Deserialize<'de> for PlanningOutlineQuery {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = PlanningOutlineQueryWire::deserialize(deserializer)?;
        Self::new(
            wire.project,
            wire.epoch,
            wire.source,
            wire.after,
            wire.limit,
        )
        .map_err(serde::de::Error::custom)
    }
}

impl PlanningOutlineQuery {
    pub fn new(
        project: ProjectKey,
        epoch: ProjectEpoch,
        source: PlanningOutlineSource,
        after: Option<crate::PlanningPath>,
        limit: InspectionPageSize,
    ) -> crate::Result<Self> {
        if after.is_some_and(|path| path.project() != project.project()) {
            return Err(invalid(
                "planning outline cursor belongs to another project",
            ));
        }
        Ok(Self {
            project,
            epoch,
            source,
            after,
            limit,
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
    pub const fn after(&self) -> Option<crate::PlanningPath> {
        self.after
    }
    #[must_use]
    pub const fn limit(&self) -> InspectionPageSize {
        self.limit
    }
}

/// Natural cursor for one derived action authority.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct ActionCursor {
    action: ActionKind,
    target: ActionTarget,
}

impl ActionCursor {
    #[must_use]
    pub const fn new(action: ActionKind, target: ActionTarget) -> Self {
        Self { action, target }
    }
    #[must_use]
    pub const fn action(self) -> ActionKind {
        self.action
    }
    #[must_use]
    pub const fn target(self) -> ActionTarget {
        self.target
    }
}

/// Reads current project state plus a bounded current authority page.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ProjectInspectionQuery {
    project: ProjectKey,
    epoch: ProjectEpoch,
    after: Option<ActionCursor>,
    limit: InspectionPageSize,
}

impl ProjectInspectionQuery {
    pub fn new(
        project: ProjectKey,
        epoch: ProjectEpoch,
        after: Option<ActionCursor>,
        limit: InspectionPageSize,
    ) -> crate::Result<Self> {
        if after.is_some_and(|cursor| cursor.target().project() != project.project()) {
            return Err(invalid("action cursor belongs to another project"));
        }
        Ok(Self {
            project,
            epoch,
            after,
            limit,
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
    pub const fn after(&self) -> Option<ActionCursor> {
        self.after
    }
    #[must_use]
    pub const fn limit(&self) -> InspectionPageSize {
        self.limit
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
struct ProjectInspectionQueryWire {
    project: ProjectKey,
    epoch: ProjectEpoch,
    after: Option<ActionCursor>,
    limit: InspectionPageSize,
}

#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(
    ProjectInspectionQuery,
    ProjectInspectionQueryWire,
    "ProjectInspectionQuery"
);

impl<'de> Deserialize<'de> for ProjectInspectionQuery {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = ProjectInspectionQueryWire::deserialize(deserializer)?;
        Self::new(wire.project, wire.epoch, wire.after, wire.limit)
            .map_err(serde::de::Error::custom)
    }
}

/// Reads one exact document from the current mutable draft.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct DraftDocumentQuery {
    project: ProjectKey,
    epoch: ProjectEpoch,
    draft: DraftRevision,
    path: crate::PlanningPath,
}

impl DraftDocumentQuery {
    pub fn new(
        project: ProjectKey,
        epoch: ProjectEpoch,
        draft: DraftRevision,
        path: crate::PlanningPath,
    ) -> crate::Result<Self> {
        if path.project() != project.project() {
            return Err(invalid("draft document belongs to another project"));
        }
        Ok(Self {
            project,
            epoch,
            draft,
            path,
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
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
struct DraftDocumentQueryWire {
    project: ProjectKey,
    epoch: ProjectEpoch,
    draft: DraftRevision,
    path: crate::PlanningPath,
}

#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(
    DraftDocumentQuery,
    DraftDocumentQueryWire,
    "DraftDocumentQuery"
);

impl<'de> Deserialize<'de> for DraftDocumentQuery {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = DraftDocumentQueryWire::deserialize(deserializer)?;
        Self::new(wire.project, wire.epoch, wire.draft, wire.path).map_err(serde::de::Error::custom)
    }
}

/// Reads one current clause without returning its complete draft document.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct DraftClauseQuery {
    document: DraftDocumentQuery,
    clause: crate::ClauseNumber,
}

impl DraftClauseQuery {
    #[must_use]
    pub const fn new(document: DraftDocumentQuery, clause: crate::ClauseNumber) -> Self {
        Self { document, clause }
    }
    #[must_use]
    pub const fn document(&self) -> &DraftDocumentQuery {
        &self.document
    }
    #[must_use]
    pub const fn clause(&self) -> &crate::ClauseNumber {
        &self.clause
    }
}

impl<'de> Deserialize<'de> for DraftClauseQuery {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Wire {
            document: DraftDocumentQuery,
            clause: crate::ClauseNumber,
        }
        let wire = Wire::deserialize(deserializer)?;
        Ok(Self::new(wire.document, wire.clause))
    }
}

/// Reads the current planning projection for one project.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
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
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
struct PlanningReviewPackageQueryWire {
    project: ProjectKey,
    epoch: ProjectEpoch,
    candidate: CandidateReference,
}

#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(
    PlanningReviewPackageQuery,
    PlanningReviewPackageQueryWire,
    "PlanningReviewPackageQuery"
);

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
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
struct ConfirmationPreviewQueryWire {
    project: ProjectKey,
    epoch: ProjectEpoch,
    candidate: CandidateReference,
}

#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(
    ConfirmationPreviewQuery,
    ConfirmationPreviewQueryWire,
    "ConfirmationPreviewQuery"
);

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
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
struct PublishedClauseQueryWire {
    project: ProjectKey,
    locator: crate::RevisionLocator,
}

#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(
    PublishedClauseQuery,
    PublishedClauseQueryWire,
    "PublishedClauseQuery"
);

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
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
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
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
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
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
struct RoleAttemptQueryWire {
    project: ProjectKey,
    attempt: RoleAttemptPath,
}

#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(
    RoleAttemptQuery,
    RoleAttemptQueryWire,
    "RoleAttemptQuery"
);

impl<'de> Deserialize<'de> for RoleAttemptQuery {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = RoleAttemptQueryWire::deserialize(deserializer)?;
        Self::new(wire.project, wire.attempt).map_err(serde::de::Error::custom)
    }
}

/// Reads one provider-neutral lifecycle execution by its exact natural identity.
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ExecutionQuery {
    reference: crate::ExecutionReference,
}

impl ExecutionQuery {
    #[must_use]
    pub const fn new(reference: crate::ExecutionReference) -> Self {
        Self { reference }
    }

    #[must_use]
    pub const fn reference(&self) -> &crate::ExecutionReference {
        &self.reference
    }
}

/// Reads one provider-neutral lifecycle completion by its exact natural identity.
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CompletionQuery {
    reference: crate::CompletionReference,
}

impl CompletionQuery {
    #[must_use]
    pub const fn new(reference: crate::CompletionReference) -> Self {
        Self { reference }
    }

    #[must_use]
    pub const fn reference(&self) -> &crate::CompletionReference {
        &self.reference
    }
}

/// Reads one exact immutable external-effect record.
#[cfg(test)]
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct EffectQuery {
    project: ProjectKey,
    checkout: EffectCheckout,
}

#[cfg(test)]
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

#[cfg(test)]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EffectQueryWire {
    project: ProjectKey,
    checkout: EffectCheckout,
}

#[cfg(test)]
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
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
struct FindingResolutionQueryWire {
    project: ProjectKey,
    finding: crate::FindingReference,
}

#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(
    FindingResolutionQuery,
    FindingResolutionQueryWire,
    "FindingResolutionQuery"
);

impl<'de> Deserialize<'de> for FindingResolutionQuery {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = FindingResolutionQueryWire::deserialize(deserializer)?;
        Self::new(wire.project, wire.finding).map_err(serde::de::Error::custom)
    }
}
