//! Snapshot-consistent semantic impact and workspace ownership inspection.

use super::*;

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PlanningPurgeContextGuard {
    project: ProjectKey,
    target: PlanningPath,
    workspace: WorkspaceDirectoryGuard,
    purge: PlanningPurgeGuard,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
struct PlanningPurgeContextGuardWire {
    project: ProjectKey,
    target: PlanningPath,
    workspace: WorkspaceDirectoryGuard,
    purge: PlanningPurgeGuard,
}
impl PlanningPurgeContextGuard {
    pub(crate) fn new(
        project: ProjectKey,
        target: PlanningPath,
        workspace: WorkspaceDirectoryGuard,
        purge: PlanningPurgeGuard,
    ) -> Result<Self> {
        validate_project_path(&project, target)?;
        if workspace.workspace() != project.workspace()
            || workspace.workspace_epoch() != Some(purge.workspace_epoch())
            || !workspace.projects().iter().any(|value| {
                value.project() == project.project() && value.epoch() == purge.project_epoch()
            })
        {
            return Err(invalid_navigation(
                "purge snapshot guard has inconsistent workspace or project revisions",
            ));
        }
        Ok(Self {
            project,
            target,
            workspace,
            purge,
        })
    }
    #[must_use]
    pub const fn project(&self) -> &ProjectKey {
        &self.project
    }
    #[must_use]
    pub const fn target(&self) -> PlanningPath {
        self.target
    }
    #[must_use]
    pub const fn workspace(&self) -> &WorkspaceDirectoryGuard {
        &self.workspace
    }
    #[must_use]
    pub const fn purge(&self) -> PlanningPurgeGuard {
        self.purge
    }
}
impl<'de> Deserialize<'de> for PlanningPurgeContextGuard {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        let wire = PlanningPurgeContextGuardWire::deserialize(deserializer)?;
        Self::new(wire.project, wire.target, wire.workspace, wire.purge)
            .map_err(serde::de::Error::custom)
    }
}
#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(
    PlanningPurgeContextGuard,
    PlanningPurgeContextGuardWire,
    "PlanningPurgeContextGuard"
);

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PlanningPurgeContextCursor {
    guard: PlanningPurgeContextGuard,
    after: PlanningPurgeImpactItem,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
struct PlanningPurgeContextCursorWire {
    guard: PlanningPurgeContextGuard,
    after: PlanningPurgeImpactItem,
}
impl PlanningPurgeContextCursor {
    /// Constructs a typed position; the owner verifies it against the exact impact set.
    pub fn new(guard: PlanningPurgeContextGuard, after: PlanningPurgeImpactItem) -> Result<Self> {
        if after.project() != guard.project().project() {
            return Err(invalid_navigation(
                "purge cursor belongs to another project",
            ));
        }
        Ok(Self { guard, after })
    }
    #[must_use]
    pub const fn guard(&self) -> &PlanningPurgeContextGuard {
        &self.guard
    }
    #[must_use]
    pub const fn after(&self) -> &PlanningPurgeImpactItem {
        &self.after
    }
}
impl<'de> Deserialize<'de> for PlanningPurgeContextCursor {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        let wire = PlanningPurgeContextCursorWire::deserialize(deserializer)?;
        Self::new(wire.guard, wire.after).map_err(serde::de::Error::custom)
    }
}
#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(
    PlanningPurgeContextCursor,
    PlanningPurgeContextCursorWire,
    "PlanningPurgeContextCursor"
);

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PlanningPurgeContextQuery {
    project: ProjectKey,
    target: PlanningPath,
    limit: NavigationPageSize,
    guard: Option<PlanningPurgeContextGuard>,
    after: Option<PlanningPurgeContextCursor>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
struct PlanningPurgeContextQueryWire {
    project: ProjectKey,
    target: PlanningPath,
    #[serde(default)]
    limit: NavigationPageSize,
    #[serde(default)]
    guard: Option<PlanningPurgeContextGuard>,
    #[serde(default)]
    after: Option<PlanningPurgeContextCursor>,
}
impl PlanningPurgeContextQuery {
    pub fn new(project: ProjectKey, target: PlanningPath) -> Result<Self> {
        validate_project_path(&project, target)?;
        Ok(Self {
            project,
            target,
            limit: NavigationPageSize::default(),
            guard: None,
            after: None,
        })
    }
    #[must_use]
    pub fn with_limit(mut self, limit: NavigationPageSize) -> Self {
        self.limit = limit;
        self
    }
    pub fn with_guard(mut self, guard: PlanningPurgeContextGuard) -> Result<Self> {
        self.guard = Some(guard);
        self.validate()?;
        Ok(self)
    }
    pub fn continuing(mut self, after: PlanningPurgeContextCursor) -> Result<Self> {
        self.after = Some(after);
        self.validate()?;
        Ok(self)
    }
    fn validate(&self) -> Result<()> {
        for guard in self
            .guard
            .iter()
            .chain(self.after.iter().map(PlanningPurgeContextCursor::guard))
        {
            if guard.project() != &self.project || guard.target() != self.target {
                return Err(invalid_navigation(
                    "purge context guard belongs to another target",
                ));
            }
        }
        if matches!((&self.guard, &self.after), (Some(guard), Some(cursor)) if guard != cursor.guard())
        {
            return Err(invalid_navigation(
                "purge cursor contradicts its explicit snapshot guard",
            ));
        }
        Ok(())
    }
    #[must_use]
    pub const fn project(&self) -> &ProjectKey {
        &self.project
    }
    #[must_use]
    pub const fn target(&self) -> PlanningPath {
        self.target
    }
    #[must_use]
    pub const fn limit(&self) -> NavigationPageSize {
        self.limit
    }
    #[must_use]
    pub fn guard(&self) -> Option<&PlanningPurgeContextGuard> {
        self.guard
            .as_ref()
            .or_else(|| self.after.as_ref().map(PlanningPurgeContextCursor::guard))
    }
    #[must_use]
    pub const fn after(&self) -> Option<&PlanningPurgeContextCursor> {
        self.after.as_ref()
    }
}
impl<'de> Deserialize<'de> for PlanningPurgeContextQuery {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        let wire = PlanningPurgeContextQueryWire::deserialize(deserializer)?;
        let mut value = Self::new(wire.project, wire.target).map_err(serde::de::Error::custom)?;
        value.limit = wire.limit;
        value.guard = wire.guard;
        value.after = wire.after;
        value.validate().map_err(serde::de::Error::custom)?;
        Ok(value)
    }
}
#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(
    PlanningPurgeContextQuery,
    PlanningPurgeContextQueryWire,
    "PlanningPurgeContextQuery"
);

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct PlanningPurgeContextView {
    guard: PlanningPurgeContextGuard,
    impact: PlanningPurgePreview,
    owners: WorkspaceQuiescence,
    next: Option<PlanningPurgeContextCursor>,
}
impl PlanningPurgeContextView {
    pub(crate) const fn new(
        guard: PlanningPurgeContextGuard,
        impact: PlanningPurgePreview,
        owners: WorkspaceQuiescence,
        next: Option<PlanningPurgeContextCursor>,
    ) -> Self {
        Self {
            guard,
            impact,
            owners,
            next,
        }
    }
    #[must_use]
    pub const fn guard(&self) -> &PlanningPurgeContextGuard {
        &self.guard
    }
    #[must_use]
    pub const fn impact(&self) -> &PlanningPurgePreview {
        &self.impact
    }
    #[must_use]
    pub const fn owners(&self) -> &WorkspaceQuiescence {
        &self.owners
    }
    #[must_use]
    pub const fn next(&self) -> Option<&PlanningPurgeContextCursor> {
        self.next.as_ref()
    }
}
