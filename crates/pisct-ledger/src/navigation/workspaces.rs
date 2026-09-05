use super::*;

/// Exact name-set guard. Ledger content changes do not invalidate name-only pages.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(with = "WorkspaceNamesGuardWire"))]
pub struct WorkspaceNamesGuard {
    workspaces: Box<[WorkspaceName]>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
struct WorkspaceNamesGuardWire {
    #[cfg_attr(feature = "json-schema", schemars(length(max = 4096)))]
    workspaces: Box<[WorkspaceName]>,
}

impl WorkspaceNamesGuard {
    /// Operational navigation bound, not a persisted workspace allocation limit.
    pub const MAX_WORKSPACES: usize = 4096;

    pub fn new(workspaces: Box<[WorkspaceName]>) -> Result<Self> {
        if workspaces.len() > Self::MAX_WORKSPACES {
            return Err(LedgerError::message(
                ErrorKind::ResourceLimit,
                Phase::Normalize,
                "workspace name directory exceeds 4096 entries",
            ));
        }
        if workspaces.windows(2).any(|pair| pair[0] >= pair[1]) {
            return Err(invalid(
                "workspace name guard must be strictly sorted and unique",
            ));
        }
        Ok(Self { workspaces })
    }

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

/// Exact continuation after a name delivered from the guarded directory.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(with = "WorkspaceNamesCursorWire"))]
pub struct WorkspaceNamesCursor {
    guard: WorkspaceNamesGuard,
    after: WorkspaceName,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
struct WorkspaceNamesCursorWire {
    guard: WorkspaceNamesGuard,
    after: WorkspaceName,
}

impl WorkspaceNamesCursor {
    pub fn new(guard: WorkspaceNamesGuard, after: WorkspaceName) -> Result<Self> {
        if guard.workspaces().binary_search(&after).is_err() {
            return Err(invalid("workspace name cursor is absent from its guard"));
        }
        Ok(Self { guard, after })
    }

    pub const fn guard(&self) -> &WorkspaceNamesGuard {
        &self.guard
    }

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

/// Begin a workspace directory or continue its exact name-set snapshot.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "json-schema",
    schemars(with = "WorkspaceNamesNavigationQueryWire")
)]
pub struct WorkspaceNamesNavigationQuery {
    limit: NavigationPageSize,
    guard: Option<WorkspaceNamesGuard>,
    after: Option<WorkspaceNamesCursor>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
struct WorkspaceNamesNavigationQueryWire {
    #[serde(default)]
    limit: NavigationPageSize,
    #[serde(default)]
    guard: Option<WorkspaceNamesGuard>,
    #[serde(default)]
    after: Option<WorkspaceNamesCursor>,
}

impl WorkspaceNamesNavigationQuery {
    pub fn new() -> Self {
        Self::default()
    }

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
            return Err(invalid("workspace name cursor contradicts its guard"));
        }
        Ok(())
    }

    pub const fn limit(&self) -> NavigationPageSize {
        self.limit
    }

    pub fn guard(&self) -> Option<&WorkspaceNamesGuard> {
        self.guard
            .as_ref()
            .or_else(|| self.after.as_ref().map(WorkspaceNamesCursor::guard))
    }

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

/// Name-only page with an exact guard; never accepted as persisted authority.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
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

    pub const fn guard(&self) -> &WorkspaceNamesGuard {
        &self.guard
    }

    pub fn workspaces(&self) -> &[WorkspaceName] {
        &self.workspaces
    }

    pub const fn next(&self) -> Option<&WorkspaceNamesCursor> {
        self.next.as_ref()
    }
}
