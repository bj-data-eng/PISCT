use super::*;

/// Exact name-set guard; content changes do not invalidate name-only pages.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct WorkspaceNamesGuard {
    workspaces: Box<[WorkspaceName]>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
struct WorkspaceNamesGuardWire {
    #[cfg_attr(feature = "json-schema", schemars(length(max = 4096)))]
    workspaces: Box<[WorkspaceName]>,
}
impl WorkspaceNamesGuard {
    pub(crate) fn new(workspaces: Box<[WorkspaceName]>) -> Result<Self> {
        if workspaces.len() > 4096 {
            return Err(CoreError::message(
                ErrorKind::ResourceLimit,
                Phase::Normalize,
                "workspace name directory exceeds 4096 entries",
            ));
        }
        if workspaces.windows(2).any(|pair| pair[0] >= pair[1]) {
            return Err(invalid_navigation(
                "workspace name guard must be strictly sorted and unique",
            ));
        }
        Ok(Self { workspaces })
    }
    #[must_use]
    pub fn workspaces(&self) -> &[WorkspaceName] {
        &self.workspaces
    }
}
impl<'de> Deserialize<'de> for WorkspaceNamesGuard {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        Self::new(WorkspaceNamesGuardWire::deserialize(deserializer)?.workspaces)
            .map_err(serde::de::Error::custom)
    }
}
#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(
    WorkspaceNamesGuard,
    WorkspaceNamesGuardWire,
    "WorkspaceNamesGuard"
);

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct WorkspaceNamesCursor {
    guard: WorkspaceNamesGuard,
    after: WorkspaceName,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
struct WorkspaceNamesCursorWire {
    guard: WorkspaceNamesGuard,
    after: WorkspaceName,
}
impl WorkspaceNamesCursor {
    /// Constructs a position in the exact observed name set.
    pub fn new(guard: WorkspaceNamesGuard, after: WorkspaceName) -> Result<Self> {
        if !guard.workspaces().contains(&after) {
            return Err(invalid_navigation(
                "workspace name cursor is absent from its guard",
            ));
        }
        Ok(Self { guard, after })
    }
    #[must_use]
    pub const fn guard(&self) -> &WorkspaceNamesGuard {
        &self.guard
    }
    #[must_use]
    pub const fn after(&self) -> &WorkspaceName {
        &self.after
    }
}
impl<'de> Deserialize<'de> for WorkspaceNamesCursor {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        let wire = WorkspaceNamesCursorWire::deserialize(deserializer)?;
        Self::new(wire.guard, wire.after).map_err(serde::de::Error::custom)
    }
}
#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(
    WorkspaceNamesCursor,
    WorkspaceNamesCursorWire,
    "WorkspaceNamesCursor"
);

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
pub struct WorkspaceNamesNavigationQuery {
    limit: NavigationPageSize,
    guard: Option<WorkspaceNamesGuard>,
    after: Option<WorkspaceNamesCursor>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
struct WorkspaceNamesNavigationQueryWire {
    #[serde(default)]
    limit: NavigationPageSize,
    #[serde(default)]
    guard: Option<WorkspaceNamesGuard>,
    #[serde(default)]
    after: Option<WorkspaceNamesCursor>,
}
impl WorkspaceNamesNavigationQuery {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
    #[must_use]
    pub fn with_limit(mut self, limit: NavigationPageSize) -> Self {
        self.limit = limit;
        self
    }
    pub fn with_guard(mut self, guard: WorkspaceNamesGuard) -> Result<Self> {
        self.guard = Some(guard);
        self.validate()?;
        Ok(self)
    }
    pub fn continuing(mut self, after: WorkspaceNamesCursor) -> Result<Self> {
        self.after = Some(after);
        self.validate()?;
        Ok(self)
    }
    fn validate(&self) -> Result<()> {
        if matches!((&self.guard, &self.after), (Some(guard), Some(cursor)) if guard != cursor.guard())
        {
            return Err(invalid_navigation(
                "workspace-name cursor contradicts its guard",
            ));
        }
        Ok(())
    }
    #[must_use]
    pub const fn limit(&self) -> NavigationPageSize {
        self.limit
    }
    #[must_use]
    pub fn guard(&self) -> Option<&WorkspaceNamesGuard> {
        self.guard
            .as_ref()
            .or_else(|| self.after.as_ref().map(WorkspaceNamesCursor::guard))
    }
    #[must_use]
    pub const fn after(&self) -> Option<&WorkspaceNamesCursor> {
        self.after.as_ref()
    }
}
impl<'de> Deserialize<'de> for WorkspaceNamesNavigationQuery {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        let wire = WorkspaceNamesNavigationQueryWire::deserialize(deserializer)?;
        let value = Self {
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
    WorkspaceNamesNavigationQuery,
    WorkspaceNamesNavigationQueryWire,
    "WorkspaceNamesNavigationQuery"
);

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct WorkspaceNamesNavigationPage {
    guard: WorkspaceNamesGuard,
    workspaces: Box<[WorkspaceName]>,
    next: Option<WorkspaceNamesCursor>,
}
impl WorkspaceNamesNavigationPage {
    pub(crate) const fn new(
        guard: WorkspaceNamesGuard,
        workspaces: Box<[WorkspaceName]>,
        next: Option<WorkspaceNamesCursor>,
    ) -> Self {
        Self {
            guard,
            workspaces,
            next,
        }
    }
    #[must_use]
    pub const fn guard(&self) -> &WorkspaceNamesGuard {
        &self.guard
    }
    #[must_use]
    pub fn workspaces(&self) -> &[WorkspaceName] {
        &self.workspaces
    }
    #[must_use]
    pub const fn next(&self) -> Option<&WorkspaceNamesCursor> {
        self.next.as_ref()
    }
}
