use super::*;

/// Element bound, independent from a transport's encoded-byte budget.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub struct NavigationPageSize(u16);

impl NavigationPageSize {
    pub fn new(value: u16) -> Result<Self> {
        if !(1..=128).contains(&value) {
            return Err(invalid_navigation(
                "navigation page size must be between 1 and 128",
            ));
        }
        Ok(Self(value))
    }
    #[must_use]
    pub const fn get(self) -> usize {
        self.0 as usize
    }
}

impl Default for NavigationPageSize {
    fn default() -> Self {
        Self(32)
    }
}

impl<'de> Deserialize<'de> for NavigationPageSize {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        Self::new(u16::deserialize(deserializer)?).map_err(serde::de::Error::custom)
    }
}

#[cfg(feature = "json-schema")]
impl schemars::JsonSchema for NavigationPageSize {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "NavigationPageSize".into()
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({"type":"integer","minimum":1,"maximum":128})
    }
}

/// Human-selected planning source. Current is accepted planning, never a draft.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(
    tag = "kind",
    content = "revision",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum PlanningSource {
    #[default]
    Current,
    Accepted,
    Draft,
    Candidate(CandidateReference),
}

/// Exact source selected by the owner in one snapshot.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(
    tag = "kind",
    content = "revision",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum ResolvedPlanningSource {
    Empty,
    Accepted(ProjectRevision),
    Draft(DraftRevision),
    Candidate(CandidateReference),
}

/// Independently paged status collections; no collection expands the full tree.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum StatusCollection {
    #[default]
    Actions,
    Children,
    LiveOwners,
    Relationships,
}

/// Typed continuation bound to its exact source, scope, collection and epoch.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct NavigationCursor {
    project: ProjectKey,
    epoch: ProjectEpoch,
    scope: PlanningPath,
    source: ResolvedPlanningSource,
    collection: StatusCollection,
    offset: u32,
}

#[derive(Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
struct NavigationCursorWire {
    project: ProjectKey,
    epoch: ProjectEpoch,
    scope: PlanningPath,
    source: ResolvedPlanningSource,
    collection: StatusCollection,
    offset: u32,
}

impl NavigationCursor {
    /// Constructs a continuation identity; the owner still checks its snapshot and position.
    pub fn new(
        project: ProjectKey,
        epoch: ProjectEpoch,
        scope: PlanningPath,
        source: ResolvedPlanningSource,
        collection: StatusCollection,
        offset: u32,
    ) -> Result<Self> {
        validate_project_path(&project, scope)?;
        if matches!(source, ResolvedPlanningSource::Candidate(candidate) if candidate.project() != project.project())
        {
            return Err(invalid_navigation(
                "navigation cursor source crosses project boundaries",
            ));
        }
        if offset == 0 {
            return Err(invalid_navigation("continuation offset must be positive"));
        }
        Ok(Self {
            project,
            epoch,
            scope,
            source,
            collection,
            offset,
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
    pub const fn scope(&self) -> PlanningPath {
        self.scope
    }
    #[must_use]
    pub const fn source(&self) -> ResolvedPlanningSource {
        self.source
    }
    #[must_use]
    pub const fn collection(&self) -> StatusCollection {
        self.collection
    }
    #[must_use]
    pub const fn offset(&self) -> u32 {
        self.offset
    }
}

impl<'de> Deserialize<'de> for NavigationCursor {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        let wire = NavigationCursorWire::deserialize(deserializer)?;
        Self::new(
            wire.project,
            wire.epoch,
            wire.scope,
            wire.source,
            wire.collection,
            wire.offset,
        )
        .map_err(serde::de::Error::custom)
    }
}
#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(
    NavigationCursor,
    NavigationCursorWire,
    "NavigationCursor"
);

/// Scoped first-read or guarded continuation request.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct StatusQuery {
    project: ProjectKey,
    scope: PlanningPath,
    source: PlanningSource,
    collection: StatusCollection,
    limit: NavigationPageSize,
    epoch: Option<ProjectEpoch>,
    after: Option<NavigationCursor>,
}

#[derive(Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
struct StatusQueryWire {
    project: ProjectKey,
    #[serde(default)]
    scope: Option<PlanningPath>,
    #[serde(default)]
    source: PlanningSource,
    #[serde(default)]
    collection: StatusCollection,
    #[serde(default)]
    limit: NavigationPageSize,
    #[serde(default)]
    epoch: Option<ProjectEpoch>,
    #[serde(default)]
    after: Option<NavigationCursor>,
}

impl StatusQuery {
    pub fn new(project: ProjectKey, scope: Option<PlanningPath>) -> Result<Self> {
        let scope = scope.unwrap_or(PlanningPath::Project(project.project()));
        validate_project_path(&project, scope)?;
        Ok(Self {
            project,
            scope,
            source: PlanningSource::default(),
            collection: StatusCollection::default(),
            limit: NavigationPageSize::default(),
            epoch: None,
            after: None,
        })
    }
    pub fn with_source(mut self, source: PlanningSource) -> Result<Self> {
        if matches!(source, PlanningSource::Candidate(candidate) if candidate.project() != self.project.project())
        {
            return Err(invalid_navigation(
                "navigation source crosses project boundaries",
            ));
        }
        self.source = source;
        self.validate_cursor()?;
        Ok(self)
    }
    pub fn with_collection(mut self, collection: StatusCollection) -> Result<Self> {
        self.collection = collection;
        self.validate_cursor()?;
        Ok(self)
    }
    #[must_use]
    pub fn with_limit(mut self, limit: NavigationPageSize) -> Self {
        self.limit = limit;
        self
    }
    pub fn with_epoch(mut self, epoch: ProjectEpoch) -> Result<Self> {
        self.epoch = Some(epoch);
        self.validate_cursor()?;
        Ok(self)
    }
    pub fn continuing(mut self, after: NavigationCursor) -> Result<Self> {
        self.after = Some(after);
        self.validate_cursor()?;
        Ok(self)
    }
    fn validate_cursor(&self) -> Result<()> {
        if let Some(after) = &self.after {
            if self.epoch.is_some_and(|epoch| epoch != after.epoch()) {
                return Err(invalid_navigation(
                    "navigation epoch contradicts its cursor",
                ));
            }
            if after.project() != &self.project
                || after.scope() != self.scope
                || after.collection() != self.collection
            {
                return Err(invalid_navigation(
                    "navigation cursor belongs to a different request",
                ));
            }
            let compatible = match (self.source, after.source()) {
                (PlanningSource::Current, _) => true,
                (PlanningSource::Accepted, ResolvedPlanningSource::Accepted(_))
                | (PlanningSource::Draft, ResolvedPlanningSource::Draft(_)) => true,
                (PlanningSource::Candidate(left), ResolvedPlanningSource::Candidate(right)) => {
                    left == right
                }
                _ => false,
            };
            if !compatible {
                return Err(invalid_navigation(
                    "navigation cursor source contradicts request",
                ));
            }
        }
        Ok(())
    }
    #[must_use]
    pub const fn project(&self) -> &ProjectKey {
        &self.project
    }
    #[must_use]
    pub const fn scope(&self) -> PlanningPath {
        self.scope
    }
    #[must_use]
    pub const fn source(&self) -> PlanningSource {
        self.source
    }
    #[must_use]
    pub const fn collection(&self) -> StatusCollection {
        self.collection
    }
    #[must_use]
    pub const fn limit(&self) -> NavigationPageSize {
        self.limit
    }
    #[must_use]
    pub const fn epoch(&self) -> Option<ProjectEpoch> {
        self.epoch
    }
    #[must_use]
    pub const fn after(&self) -> Option<&NavigationCursor> {
        self.after.as_ref()
    }
}

impl<'de> Deserialize<'de> for StatusQuery {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        let wire = StatusQueryWire::deserialize(deserializer)?;
        let mut query = Self::new(wire.project, wire.scope)
            .and_then(|q| q.with_source(wire.source))
            .and_then(|q| q.with_collection(wire.collection))
            .map(|q| q.with_limit(wire.limit))
            .map_err(serde::de::Error::custom)?;
        if let Some(epoch) = wire.epoch {
            query = query.with_epoch(epoch).map_err(serde::de::Error::custom)?;
        }
        match wire.after {
            Some(cursor) => query.continuing(cursor).map_err(serde::de::Error::custom),
            None => Ok(query),
        }
    }
}
#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(StatusQuery, StatusQueryWire, "StatusQuery");

/// Whole published documents remain addressable without locating a clause first.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(
    tag = "kind",
    content = "path",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum DocumentSelection {
    Accepted(PlanningPath),
    Draft(PlanningPath),
    Published(RevisionPath),
}
impl DocumentSelection {
    #[must_use]
    pub const fn path(self) -> PlanningPath {
        match self {
            Self::Accepted(path) | Self::Draft(path) => path,
            Self::Published(revision) => revision.path(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct DocumentReadQuery {
    project: ProjectKey,
    selection: DocumentSelection,
    clause: Option<ClauseNumber>,
    epoch: Option<ProjectEpoch>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
struct DocumentReadQueryWire {
    project: ProjectKey,
    selection: DocumentSelection,
    #[serde(default)]
    clause: Option<ClauseNumber>,
    #[serde(default)]
    epoch: Option<ProjectEpoch>,
}
impl DocumentReadQuery {
    pub fn new(
        project: ProjectKey,
        selection: DocumentSelection,
        clause: Option<ClauseNumber>,
    ) -> Result<Self> {
        validate_project_path(&project, selection.path())?;
        Ok(Self {
            project,
            selection,
            clause,
            epoch: None,
        })
    }
    #[must_use]
    pub fn with_epoch(mut self, epoch: ProjectEpoch) -> Self {
        self.epoch = Some(epoch);
        self
    }
    #[must_use]
    pub const fn project(&self) -> &ProjectKey {
        &self.project
    }
    #[must_use]
    pub const fn selection(&self) -> DocumentSelection {
        self.selection
    }
    #[must_use]
    pub const fn clause(&self) -> Option<&ClauseNumber> {
        self.clause.as_ref()
    }
    #[must_use]
    pub const fn epoch(&self) -> Option<ProjectEpoch> {
        self.epoch
    }
}
impl<'de> Deserialize<'de> for DocumentReadQuery {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        let wire = DocumentReadQueryWire::deserialize(deserializer)?;
        let mut value = Self::new(wire.project, wire.selection, wire.clause)
            .map_err(serde::de::Error::custom)?;
        value.epoch = wire.epoch;
        Ok(value)
    }
}
#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(
    DocumentReadQuery,
    DocumentReadQueryWire,
    "DocumentReadQuery"
);

/// First read may omit both guards; an exact repeat can retain either guard.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct CandidatePackageQuery {
    project: ProjectKey,
    candidate: Option<CandidateReference>,
    epoch: Option<ProjectEpoch>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
struct CandidatePackageQueryWire {
    project: ProjectKey,
    #[serde(default)]
    candidate: Option<CandidateReference>,
    #[serde(default)]
    epoch: Option<ProjectEpoch>,
}
impl CandidatePackageQuery {
    #[must_use]
    pub const fn new(project: ProjectKey) -> Self {
        Self {
            project,
            candidate: None,
            epoch: None,
        }
    }
    pub fn with_candidate(mut self, candidate: CandidateReference) -> Result<Self> {
        if candidate.project() != self.project.project() {
            return Err(invalid_navigation(
                "candidate read crosses project boundaries",
            ));
        }
        self.candidate = Some(candidate);
        Ok(self)
    }
    #[must_use]
    pub fn with_epoch(mut self, epoch: ProjectEpoch) -> Self {
        self.epoch = Some(epoch);
        self
    }
    #[must_use]
    pub const fn project(&self) -> &ProjectKey {
        &self.project
    }
    #[must_use]
    pub const fn candidate(&self) -> Option<CandidateReference> {
        self.candidate
    }
    #[must_use]
    pub const fn epoch(&self) -> Option<ProjectEpoch> {
        self.epoch
    }
}
impl<'de> Deserialize<'de> for CandidatePackageQuery {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        let wire = CandidatePackageQueryWire::deserialize(deserializer)?;
        let mut value = Self::new(wire.project);
        if let Some(candidate) = wire.candidate {
            value = value
                .with_candidate(candidate)
                .map_err(serde::de::Error::custom)?;
        }
        value.epoch = wire.epoch;
        Ok(value)
    }
}
#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(
    CandidatePackageQuery,
    CandidatePackageQueryWire,
    "CandidatePackageQuery"
);

/// Exact role handoff address; project identity is derived from the attempt.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct RoleContextQuery {
    workspace: WorkspaceName,
    attempt: RoleAttemptPath,
    #[serde(default)]
    epoch: Option<ProjectEpoch>,
}
impl RoleContextQuery {
    #[must_use]
    pub const fn new(workspace: WorkspaceName, attempt: RoleAttemptPath) -> Self {
        Self {
            workspace,
            attempt,
            epoch: None,
        }
    }
    #[must_use]
    pub fn with_epoch(mut self, epoch: ProjectEpoch) -> Self {
        self.epoch = Some(epoch);
        self
    }
    #[must_use]
    pub fn project(&self) -> ProjectKey {
        ProjectKey::new(
            self.workspace.clone(),
            self.attempt.revision().path().project(),
        )
    }
    #[must_use]
    pub const fn workspace(&self) -> &WorkspaceName {
        &self.workspace
    }
    #[must_use]
    pub const fn attempt(&self) -> RoleAttemptPath {
        self.attempt
    }
    #[must_use]
    pub const fn epoch(&self) -> Option<ProjectEpoch> {
        self.epoch
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ExecutionContextQuery {
    reference: ExecutionReference,
    #[serde(default)]
    epoch: Option<ProjectEpoch>,
}
impl ExecutionContextQuery {
    #[must_use]
    pub const fn new(reference: ExecutionReference) -> Self {
        Self {
            reference,
            epoch: None,
        }
    }
    #[must_use]
    pub fn with_epoch(mut self, epoch: ProjectEpoch) -> Self {
        self.epoch = Some(epoch);
        self
    }
    #[must_use]
    pub const fn reference(&self) -> &ExecutionReference {
        &self.reference
    }
    #[must_use]
    pub const fn epoch(&self) -> Option<ProjectEpoch> {
        self.epoch
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ConfirmationContextQuery {
    project: ProjectKey,
    candidate: CandidateReference,
    epoch: Option<ProjectEpoch>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
struct ConfirmationContextQueryWire {
    project: ProjectKey,
    candidate: CandidateReference,
    #[serde(default)]
    epoch: Option<ProjectEpoch>,
}
impl ConfirmationContextQuery {
    pub fn new(project: ProjectKey, candidate: CandidateReference) -> Result<Self> {
        if project.project() != candidate.project() {
            return Err(invalid_navigation(
                "confirmation preview crosses project boundaries",
            ));
        }
        Ok(Self {
            project,
            candidate,
            epoch: None,
        })
    }
    #[must_use]
    pub fn with_epoch(mut self, epoch: ProjectEpoch) -> Self {
        self.epoch = Some(epoch);
        self
    }
    #[must_use]
    pub const fn project(&self) -> &ProjectKey {
        &self.project
    }
    #[must_use]
    pub const fn candidate(&self) -> CandidateReference {
        self.candidate
    }
    #[must_use]
    pub const fn epoch(&self) -> Option<ProjectEpoch> {
        self.epoch
    }
}
impl<'de> Deserialize<'de> for ConfirmationContextQuery {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        let wire = ConfirmationContextQueryWire::deserialize(deserializer)?;
        let mut value =
            Self::new(wire.project, wire.candidate).map_err(serde::de::Error::custom)?;
        value.epoch = wire.epoch;
        Ok(value)
    }
}
#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(
    ConfirmationContextQuery,
    ConfirmationContextQueryWire,
    "ConfirmationContextQuery"
);
