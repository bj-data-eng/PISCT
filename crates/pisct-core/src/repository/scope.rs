use std::{fmt, num::NonZeroU64};

use pisct_git::{ChangeScope, PathSelector, RepoPath};
use serde::{Deserialize, Deserializer, Serialize, de};

use crate::{CoreError, ErrorKind, Phase, RepositoryKey, RepositoryName, Result};

macro_rules! positive_u64 {
    ($name:ident, $label:literal, $documentation:literal) => {
        #[doc = $documentation]
        #[derive(
            Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize,
        )]
        #[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
        #[cfg_attr(feature = "json-schema", schemars(transparent))]
        #[serde(transparent)]
        pub struct $name(pub(super) NonZeroU64);

        impl $name {
            /// The first revision in this monotonic identity space.
            pub const INITIAL: Self = Self(NonZeroU64::MIN);

            /// Constructs a positive monotonic revision.
            pub fn new(value: u64) -> Result<Self> {
                NonZeroU64::new(value).map_or_else(
                    || Err(invalid(concat!($label, " must be positive"))),
                    |value| Ok(Self(value)),
                )
            }

            /// Returns the positive integer representation.
            #[must_use]
            pub const fn get(self) -> u64 {
                self.0.get()
            }

            /// Advances without wrapping the revision space.
            #[must_use]
            pub const fn checked_next(self) -> Option<Self> {
                match self.get().checked_add(1) {
                    Some(value) => match NonZeroU64::new(value) {
                        Some(value) => Some(Self(value)),
                        None => None,
                    },
                    None => None,
                }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.get().fmt(formatter)
            }
        }
    };
}

positive_u64!(
    RepositoryRevision,
    "repository revision",
    "A monotonic logical revision of one workspace-scoped repository attachment."
);
positive_u64!(
    WorkspaceEpoch,
    "workspace epoch",
    "A monotonic workspace-wide persisted mutation epoch."
);

/// One authored repository selector. Paths are always relative to a worktree.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum GitSelector {
    EntireRepository,
    Exact(
        #[cfg_attr(
            feature = "json-schema",
            schemars(with = "crate::schema::RepoPathSchema")
        )]
        RepoPath,
    ),
    Subtree(
        #[cfg_attr(
            feature = "json-schema",
            schemars(with = "crate::schema::RepoPathSchema")
        )]
        RepoPath,
    ),
}

impl GitSelector {
    fn subsumes(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::EntireRepository, _) => true,
            (Self::Exact(left), Self::Exact(right)) => left == right,
            (Self::Subtree(parent), Self::Exact(path) | Self::Subtree(path)) => {
                parent == path || is_descendant(path, parent)
            }
            (Self::Exact(_), Self::EntireRepository | Self::Subtree(_))
            | (Self::Subtree(_), Self::EntireRepository) => false,
        }
    }

    fn intersects(&self, other: &Self) -> bool {
        self.subsumes(other) || other.subsumes(self)
    }

    fn contains_path(&self, path: &RepoPath) -> bool {
        match self {
            Self::EntireRepository => true,
            Self::Exact(selected) => selected == path,
            Self::Subtree(selected) => selected == path || is_descendant(path, selected),
        }
    }
}

/// One portable authored Git scope in a workspace-local named repository.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
#[serde(deny_unknown_fields)]
pub struct GitScope {
    repository: RepositoryName,
    selector: GitSelector,
}

impl GitScope {
    #[must_use]
    pub const fn new(repository: RepositoryName, selector: GitSelector) -> Self {
        Self {
            repository,
            selector,
        }
    }

    #[must_use]
    pub const fn repository(&self) -> &RepositoryName {
        &self.repository
    }

    #[must_use]
    pub const fn selector(&self) -> &GitSelector {
        &self.selector
    }

    #[must_use]
    pub fn subsumes(&self, other: &Self) -> bool {
        self.repository == other.repository && self.selector.subsumes(&other.selector)
    }

    #[must_use]
    pub fn intersects(&self, other: &Self) -> bool {
        self.repository == other.repository && self.selector.intersects(&other.selector)
    }

    #[must_use]
    pub fn contains_path(&self, repository: &RepositoryName, path: &RepoPath) -> bool {
        &self.repository == repository && self.selector.contains_path(path)
    }
}

/// One exact effective repository revision for an authored Git scope.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
#[serde(deny_unknown_fields)]
pub struct SourceRevision {
    scope: GitScope,
    repository_revision: RepositoryRevision,
}

impl SourceRevision {
    #[must_use]
    pub const fn new(scope: GitScope, repository_revision: RepositoryRevision) -> Self {
        Self {
            scope,
            repository_revision,
        }
    }

    #[must_use]
    pub const fn scope(&self) -> &GitScope {
        &self.scope
    }

    #[must_use]
    pub const fn repository_revision(&self) -> RepositoryRevision {
        self.repository_revision
    }
}

/// Canonical source authority for a complete set of authored Git scopes.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct SourceBasis {
    revisions: Box<[SourceRevision]>,
}

impl SourceBasis {
    /// Constructs a canonical source basis. Ordering is normalized and exact
    /// duplicate scopes are rejected. Overlapping scopes remain explicit:
    /// separate before/current planning snapshots may legitimately replace a
    /// broad scope with a narrower one without silently losing either fact.
    pub fn new(mut revisions: Vec<SourceRevision>) -> Result<Self> {
        revisions.sort_by(|left, right| left.scope.cmp(&right.scope));
        validate_source_revisions(&revisions)?;
        Ok(Self {
            revisions: revisions.into_boxed_slice(),
        })
    }

    #[must_use]
    pub fn empty() -> Self {
        Self {
            revisions: Box::new([]),
        }
    }

    #[must_use]
    pub fn revisions(&self) -> &[SourceRevision] {
        &self.revisions
    }

    #[must_use]
    pub fn scopes(&self) -> impl ExactSizeIterator<Item = &GitScope> {
        self.revisions.iter().map(SourceRevision::scope)
    }

    #[must_use]
    pub fn revision_for(&self, scope: &GitScope) -> Option<RepositoryRevision> {
        self.revisions
            .binary_search_by(|candidate| candidate.scope().cmp(scope))
            .ok()
            .map(|index| self.revisions[index].repository_revision())
    }

    /// Returns true when this authority contains every exact scope revision in
    /// `required`. Unrelated repositories and paths do not affect currentness.
    #[must_use]
    pub fn covers(&self, required: &Self) -> bool {
        required.revisions.iter().all(|required| {
            self.revision_for(required.scope()) == Some(required.repository_revision())
        })
    }

    #[must_use]
    pub fn contains_scopes(&self, required: &Self) -> bool {
        required
            .scopes()
            .all(|scope| self.revision_for(scope).is_some())
    }

    #[must_use]
    pub fn has_same_scopes(&self, other: &Self) -> bool {
        self.scopes().eq(other.scopes())
    }

    /// Selects an exact canonical subset. Missing scopes fail closed.
    pub fn subset(&self, scopes: &[GitScope]) -> Result<Self> {
        let mut scopes = scopes.to_vec();
        scopes.sort();
        if scopes.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(invalid("source-basis subset scopes must be unique"));
        }
        let revisions = scopes
            .iter()
            .map(|scope| {
                self.revision_for(scope)
                    .map(|revision| SourceRevision::new(scope.clone(), revision))
                    .ok_or_else(|| stale("source authority is missing an authored Git scope"))
            })
            .collect::<Result<Vec<_>>>()?;
        Self::new(revisions)
    }

    /// Applies one adopted repository impact to the scopes represented by this
    /// basis. This is a pure derivation helper; repository history remains the
    /// authoritative source of the new revision.
    pub fn with_impact(
        &self,
        repository: &RepositoryName,
        impact: &RepositoryImpact,
        revision: RepositoryRevision,
    ) -> Result<Self> {
        let mut values = self.revisions.to_vec();
        for value in &mut values {
            if impact.intersects(value.scope()) && value.scope().repository() == repository {
                value.repository_revision = revision;
            }
        }
        Self::new(values)
    }

    /// Replaces exact scope revisions from a validated partial observation.
    /// Every update must already exist in this complete basis.
    pub fn replacing(&self, updates: &Self) -> Result<Self> {
        let mut values = self.revisions.to_vec();
        for update in updates.revisions() {
            let index = values
                .binary_search_by(|candidate| candidate.scope().cmp(update.scope()))
                .map_err(|_| stale("source update references an unowned Git scope"))?;
            values[index] = update.clone();
        }
        Self::new(values)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceBasisWire {
    revisions: Vec<SourceRevision>,
}

impl<'de> Deserialize<'de> for SourceBasis {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = SourceBasisWire::deserialize(deserializer)?;
        let value = Self::new(wire.revisions.clone()).map_err(de::Error::custom)?;
        if value.revisions.as_ref() != wire.revisions {
            return Err(de::Error::custom(
                "source revisions must be strictly scope-sorted and canonical",
            ));
        }
        Ok(value)
    }
}

/// Exact repository paths changed by one adopted logical revision.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct RepositoryPaths {
    #[cfg_attr(
        feature = "json-schema",
        schemars(with = "Vec<crate::schema::RepoPathSchema>", length(min = 1))
    )]
    paths: Box<[RepoPath]>,
}

impl RepositoryPaths {
    pub fn new(paths: Vec<RepoPath>) -> Result<Self> {
        if paths.is_empty() || paths.windows(2).any(|pair| pair[0] >= pair[1]) {
            return Err(invalid(
                "repository impact paths must be nonempty, strictly sorted, and unique",
            ));
        }
        Ok(Self {
            paths: paths.into_boxed_slice(),
        })
    }

    #[must_use]
    pub fn paths(&self) -> &[RepoPath] {
        &self.paths
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RepositoryPathsWire {
    paths: Vec<RepoPath>,
}

impl<'de> Deserialize<'de> for RepositoryPaths {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = RepositoryPathsWire::deserialize(deserializer)?;
        Self::new(wire.paths).map_err(de::Error::custom)
    }
}

/// Logical impact of adopting or reattaching one repository observation.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub enum RepositoryImpact {
    None,
    Paths(RepositoryPaths),
    EntireRepository,
}

impl RepositoryImpact {
    #[must_use]
    pub fn intersects(&self, scope: &GitScope) -> bool {
        match self {
            Self::None => false,
            Self::EntireRepository => true,
            Self::Paths(paths) => paths
                .paths()
                .iter()
                .any(|path| scope.selector.contains_path(path)),
        }
    }
}

pub(crate) fn normalize_scopes(mut scopes: Vec<GitScope>) -> Result<Box<[GitScope]>> {
    scopes.sort();
    if scopes.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(invalid("Git scopes must be unique"));
    }
    for (index, scope) in scopes.iter().enumerate() {
        if scopes
            .iter()
            .enumerate()
            .any(|(other_index, other)| index != other_index && other.subsumes(scope))
        {
            return Err(invalid(
                "Git scopes cannot contain redundant exact or descendant authority",
            ));
        }
    }
    Ok(scopes.into_boxed_slice())
}

pub(crate) fn change_scope(scopes: &[GitScope]) -> Result<ChangeScope> {
    if scopes.is_empty() {
        return Err(invalid("an operational Git scope cannot be empty"));
    }
    if scopes
        .iter()
        .any(|scope| matches!(scope.selector(), GitSelector::EntireRepository))
    {
        return Ok(ChangeScope::entire_repository());
    }
    let selectors = scopes.iter().map(|scope| match scope.selector() {
        GitSelector::EntireRepository => unreachable!("handled above"),
        GitSelector::Exact(path) => PathSelector::exact(path.clone()),
        GitSelector::Subtree(path) => PathSelector::subtree(path.clone()),
    });
    ChangeScope::paths(selectors).map_err(invalid)
}

fn validate_source_revisions(revisions: &[SourceRevision]) -> Result<()> {
    if revisions
        .windows(2)
        .any(|pair| pair[0].scope() >= pair[1].scope())
    {
        return Err(invalid(
            "source revisions must have strictly sorted, unique scopes",
        ));
    }
    Ok(())
}

pub(super) fn validate_operational_scopes(
    repository: &RepositoryKey,
    scopes: Vec<GitScope>,
    physical: &ChangeScope,
) -> Result<Box<[GitScope]>> {
    let scopes = normalize_scopes(scopes)?;
    if scopes
        .iter()
        .any(|scope| scope.repository() != repository.repository())
    {
        return Err(invalid(
            "operational Git scopes belong to a different repository key",
        ));
    }
    if &change_scope(&scopes)? != physical {
        return Err(invalid(
            "physical span scope differs from its logical authored Git scopes",
        ));
    }
    Ok(scopes)
}

fn is_descendant(path: &RepoPath, ancestor: &RepoPath) -> bool {
    path.as_str()
        .strip_prefix(ancestor.as_str())
        .is_some_and(|suffix| suffix.starts_with('/'))
}

fn invalid(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::InvalidInput, Phase::Repository, message)
}

fn stale(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::Stale, Phase::Repository, message)
}
