//! Explicit directory revisions, not opaque snapshot tokens or persisted state.

use super::*;

const MAX_DIRECTORY_PROJECTS: usize = 4_096;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct DirectoryProjectRevision {
    project: ProjectPath,
    epoch: ProjectEpoch,
}
impl DirectoryProjectRevision {
    #[must_use]
    pub const fn new(project: ProjectPath, epoch: ProjectEpoch) -> Self {
        Self { project, epoch }
    }
    #[must_use]
    pub const fn project(&self) -> ProjectPath {
        self.project
    }
    #[must_use]
    pub const fn epoch(&self) -> ProjectEpoch {
        self.epoch
    }
}

/// Exact lexical project revision list, plus the workspace repository epoch.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct WorkspaceDirectoryGuard {
    workspace: WorkspaceName,
    workspace_epoch: Option<WorkspaceEpoch>,
    projects: Box<[DirectoryProjectRevision]>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
struct WorkspaceDirectoryGuardWire {
    workspace: WorkspaceName,
    workspace_epoch: Option<WorkspaceEpoch>,
    #[cfg_attr(feature = "json-schema", schemars(length(max = 4096)))]
    projects: Box<[DirectoryProjectRevision]>,
}
impl WorkspaceDirectoryGuard {
    pub(crate) fn new(
        workspace: WorkspaceName,
        workspace_epoch: Option<WorkspaceEpoch>,
        projects: Box<[DirectoryProjectRevision]>,
    ) -> Result<Self> {
        if projects.len() > MAX_DIRECTORY_PROJECTS {
            return Err(CoreError::message(
                ErrorKind::ResourceLimit,
                Phase::Normalize,
                "workspace directory exceeds 4096 project revisions",
            ));
        }
        if projects
            .windows(2)
            .any(|pair| pair[0].project() >= pair[1].project())
        {
            return Err(invalid_navigation(
                "directory project revisions must be strictly sorted and unique",
            ));
        }
        Ok(Self {
            workspace,
            workspace_epoch,
            projects,
        })
    }
    #[must_use]
    pub const fn workspace(&self) -> &WorkspaceName {
        &self.workspace
    }
    #[must_use]
    pub const fn workspace_epoch(&self) -> Option<WorkspaceEpoch> {
        self.workspace_epoch
    }
    #[must_use]
    pub fn projects(&self) -> &[DirectoryProjectRevision] {
        &self.projects
    }
}
impl<'de> Deserialize<'de> for WorkspaceDirectoryGuard {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        let wire = WorkspaceDirectoryGuardWire::deserialize(deserializer)?;
        Self::new(wire.workspace, wire.workspace_epoch, wire.projects)
            .map_err(serde::de::Error::custom)
    }
}
#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(
    WorkspaceDirectoryGuard,
    WorkspaceDirectoryGuardWire,
    "WorkspaceDirectoryGuard"
);

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct WorkspaceDirectoryCursor {
    guard: WorkspaceDirectoryGuard,
    after: ProjectPath,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
struct WorkspaceDirectoryCursorWire {
    guard: WorkspaceDirectoryGuard,
    after: ProjectPath,
}
impl WorkspaceDirectoryCursor {
    /// Constructs a position in an exact directory guard without granting mutation authority.
    pub fn new(guard: WorkspaceDirectoryGuard, after: ProjectPath) -> Result<Self> {
        if !guard
            .projects()
            .iter()
            .any(|project| project.project() == after)
        {
            return Err(invalid_navigation(
                "directory cursor path is absent from its guard",
            ));
        }
        Ok(Self { guard, after })
    }
    #[must_use]
    pub const fn guard(&self) -> &WorkspaceDirectoryGuard {
        &self.guard
    }
    #[must_use]
    pub const fn after(&self) -> ProjectPath {
        self.after
    }
}
impl<'de> Deserialize<'de> for WorkspaceDirectoryCursor {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        let wire = WorkspaceDirectoryCursorWire::deserialize(deserializer)?;
        Self::new(wire.guard, wire.after).map_err(serde::de::Error::custom)
    }
}
#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(
    WorkspaceDirectoryCursor,
    WorkspaceDirectoryCursorWire,
    "WorkspaceDirectoryCursor"
);

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct WorkspaceDirectoryQuery {
    workspace: WorkspaceName,
    limit: NavigationPageSize,
    guard: Option<WorkspaceDirectoryGuard>,
    after: Option<WorkspaceDirectoryCursor>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
struct WorkspaceDirectoryQueryWire {
    workspace: WorkspaceName,
    #[serde(default)]
    limit: NavigationPageSize,
    #[serde(default)]
    guard: Option<WorkspaceDirectoryGuard>,
    #[serde(default)]
    after: Option<WorkspaceDirectoryCursor>,
}
impl WorkspaceDirectoryQuery {
    #[must_use]
    pub fn new(workspace: WorkspaceName) -> Self {
        Self {
            workspace,
            limit: NavigationPageSize::default(),
            guard: None,
            after: None,
        }
    }
    #[must_use]
    pub fn with_limit(mut self, limit: NavigationPageSize) -> Self {
        self.limit = limit;
        self
    }
    pub fn with_guard(mut self, guard: WorkspaceDirectoryGuard) -> Result<Self> {
        self.guard = Some(guard);
        self.validate()?;
        Ok(self)
    }
    pub fn continuing(mut self, after: WorkspaceDirectoryCursor) -> Result<Self> {
        self.after = Some(after);
        self.validate()?;
        Ok(self)
    }
    fn validate(&self) -> Result<()> {
        if self
            .guard
            .as_ref()
            .is_some_and(|guard| guard.workspace() != &self.workspace)
            || self
                .after
                .as_ref()
                .is_some_and(|cursor| cursor.guard().workspace() != &self.workspace)
            || matches!((&self.guard, &self.after), (Some(guard), Some(cursor)) if guard != cursor.guard())
        {
            return Err(invalid_navigation(
                "directory guard or cursor contradicts the workspace request",
            ));
        }
        Ok(())
    }
    #[must_use]
    pub const fn workspace(&self) -> &WorkspaceName {
        &self.workspace
    }
    #[must_use]
    pub const fn limit(&self) -> NavigationPageSize {
        self.limit
    }
    #[must_use]
    pub fn guard(&self) -> Option<&WorkspaceDirectoryGuard> {
        self.guard
            .as_ref()
            .or_else(|| self.after.as_ref().map(WorkspaceDirectoryCursor::guard))
    }
    #[must_use]
    pub const fn after(&self) -> Option<&WorkspaceDirectoryCursor> {
        self.after.as_ref()
    }
}
impl<'de> Deserialize<'de> for WorkspaceDirectoryQuery {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        let wire = WorkspaceDirectoryQueryWire::deserialize(deserializer)?;
        let value = Self {
            workspace: wire.workspace,
            limit: wire.limit,
            guard: wire.guard,
            after: wire.after,
        };
        value.validate().map_err(serde::de::Error::custom)?;
        Ok(value)
    }
}
#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(
    WorkspaceDirectoryQuery,
    WorkspaceDirectoryQueryWire,
    "WorkspaceDirectoryQuery"
);
