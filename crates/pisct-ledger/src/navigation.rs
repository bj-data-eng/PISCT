//! Bounded navigation snapshots. These values never become persisted authority.

use serde::{Deserialize, Serialize};

mod workspaces;
pub use workspaces::{
    WorkspaceNamesCursor, WorkspaceNamesGuard, WorkspaceNamesNavigationPage,
    WorkspaceNamesNavigationQuery,
};

use crate::{
    DefectCode, DefectPath, DefectView, ErrorKind, LedgerCode, LedgerDefinition, LedgerError,
    LedgerPath, LedgerQuery, LedgerRevisionPath, LedgerTitle, LedgerView, LogicalRevision, Phase,
    ProgressCount, Result, WorkspaceGuard, WorkspaceName,
};

fn invalid(message: &'static str) -> LedgerError {
    LedgerError::message(ErrorKind::InvalidInput, Phase::Normalize, message)
}

/// Item bound for navigation, independent of persisted ledger limits.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(transparent)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub struct NavigationPageSize(
    #[cfg_attr(feature = "json-schema", schemars(range(min = 1, max = 128)))] u16,
);

impl NavigationPageSize {
    pub const MAX: u16 = 128;

    pub const fn new(value: u16) -> Option<Self> {
        if value == 0 || value > Self::MAX {
            None
        } else {
            Some(Self(value))
        }
    }

    pub const fn get(self) -> u16 {
        self.0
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
        Self::new(u16::deserialize(deserializer)?).ok_or_else(|| {
            serde::de::Error::custom("navigation page size must be between 1 and 128")
        })
    }
}

/// Exact directory continuation after one delivered ledger code.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub struct LedgerDirectoryCursor {
    guard: WorkspaceGuard,
    after: LedgerCode,
}

impl LedgerDirectoryCursor {
    pub const fn new(guard: WorkspaceGuard, after: LedgerCode) -> Self {
        Self { guard, after }
    }
    pub const fn guard(&self) -> &WorkspaceGuard {
        &self.guard
    }
    pub const fn after(&self) -> LedgerCode {
        self.after
    }
}

/// Read an initial ledger directory, or continue its exact workspace snapshot.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(try_from = "LedgerDirectoryQueryWire")]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(with = "LedgerDirectoryQueryWire"))]
pub struct LedgerDirectoryQuery {
    workspace: WorkspaceName,
    continuation: Option<LedgerDirectoryCursor>,
    limit: NavigationPageSize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
struct LedgerDirectoryQueryWire {
    workspace: WorkspaceName,
    #[serde(default)]
    continuation: Option<LedgerDirectoryCursor>,
    #[serde(default)]
    limit: NavigationPageSize,
}

impl TryFrom<LedgerDirectoryQueryWire> for LedgerDirectoryQuery {
    type Error = LedgerError;
    fn try_from(wire: LedgerDirectoryQueryWire) -> Result<Self> {
        Self::new(wire.workspace, wire.continuation, wire.limit)
    }
}

impl LedgerDirectoryQuery {
    pub fn new(
        workspace: WorkspaceName,
        continuation: Option<LedgerDirectoryCursor>,
        limit: NavigationPageSize,
    ) -> Result<Self> {
        if continuation
            .as_ref()
            .is_some_and(|cursor| cursor.guard().workspace() != &workspace)
        {
            return Err(invalid(
                "directory continuation belongs to another workspace",
            ));
        }
        Ok(Self {
            workspace,
            continuation,
            limit,
        })
    }
    pub const fn workspace(&self) -> &WorkspaceName {
        &self.workspace
    }
    pub const fn continuation(&self) -> Option<&LedgerDirectoryCursor> {
        self.continuation.as_ref()
    }
    pub const fn limit(&self) -> NavigationPageSize {
        self.limit
    }
}

/// Table continuation bound to both workspace state and exact schema revision.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(try_from = "LedgerTableCursorWire")]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(with = "LedgerTableCursorWire"))]
pub struct LedgerTableCursor {
    guard: WorkspaceGuard,
    ledger: LedgerRevisionPath,
    after: DefectCode,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
struct LedgerTableCursorWire {
    guard: WorkspaceGuard,
    ledger: LedgerRevisionPath,
    after: DefectCode,
}

impl TryFrom<LedgerTableCursorWire> for LedgerTableCursor {
    type Error = LedgerError;
    fn try_from(wire: LedgerTableCursorWire) -> Result<Self> {
        Self::new(wire.guard, wire.ledger, wire.after)
    }
}

impl LedgerTableCursor {
    pub fn new(
        guard: WorkspaceGuard,
        ledger: LedgerRevisionPath,
        after: DefectCode,
    ) -> Result<Self> {
        if guard.workspace() != ledger.path().workspace() {
            return Err(invalid(
                "table continuation guard belongs to another workspace",
            ));
        }
        Ok(Self {
            guard,
            ledger,
            after,
        })
    }
    pub const fn guard(&self) -> &WorkspaceGuard {
        &self.guard
    }
    pub const fn ledger(&self) -> &LedgerRevisionPath {
        &self.ledger
    }
    pub const fn after(&self) -> DefectCode {
        self.after
    }
}

/// Atomically read a current schema and rows, or continue that exact snapshot.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(try_from = "LedgerTableQueryWire")]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(with = "LedgerTableQueryWire"))]
pub struct LedgerTableQuery {
    ledger: LedgerPath,
    continuation: Option<LedgerTableCursor>,
    limit: NavigationPageSize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
struct LedgerTableQueryWire {
    ledger: LedgerPath,
    #[serde(default)]
    continuation: Option<LedgerTableCursor>,
    #[serde(default)]
    limit: NavigationPageSize,
}

impl TryFrom<LedgerTableQueryWire> for LedgerTableQuery {
    type Error = LedgerError;
    fn try_from(wire: LedgerTableQueryWire) -> Result<Self> {
        Self::new(wire.ledger, wire.continuation, wire.limit)
    }
}

impl LedgerTableQuery {
    pub fn new(
        ledger: LedgerPath,
        continuation: Option<LedgerTableCursor>,
        limit: NavigationPageSize,
    ) -> Result<Self> {
        if continuation
            .as_ref()
            .is_some_and(|cursor| cursor.ledger().path() != &ledger)
        {
            return Err(invalid("table continuation belongs to another ledger"));
        }
        Ok(Self {
            ledger,
            continuation,
            limit,
        })
    }
    pub const fn ledger(&self) -> &LedgerPath {
        &self.ledger
    }
    pub const fn continuation(&self) -> Option<&LedgerTableCursor> {
        self.continuation.as_ref()
    }
    pub const fn limit(&self) -> NavigationPageSize {
        self.limit
    }
}

/// Read the current row when revision is absent, otherwise an immutable revision.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub struct DefectQuery {
    path: DefectPath,
    revision: Option<LogicalRevision>,
}

impl DefectQuery {
    pub const fn new(path: DefectPath, revision: Option<LogicalRevision>) -> Self {
        Self { path, revision }
    }
    pub const fn path(&self) -> &DefectPath {
        &self.path
    }
    pub const fn revision(&self) -> Option<LogicalRevision> {
        self.revision
    }
}

/// Bounded read-only navigation through the ledger owner's existing mailbox.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    tag = "query",
    content = "input",
    rename_all = "snake_case",
    deny_unknown_fields
)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub enum NavigationQuery {
    Workspaces(WorkspaceNamesNavigationQuery),
    Directory(LedgerDirectoryQuery),
    Status(LedgerPath),
    Definition(LedgerQuery),
    Defect(DefectQuery),
    Table(LedgerTableQuery),
}

/// Compact current ledger identity and title, without history or schema payload.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub struct LedgerSummary {
    ledger: LedgerRevisionPath,
    title: LedgerTitle,
    rows: usize,
}

impl LedgerSummary {
    pub(crate) const fn new(ledger: LedgerRevisionPath, title: LedgerTitle, rows: usize) -> Self {
        Self {
            ledger,
            title,
            rows,
        }
    }
    pub const fn ledger(&self) -> &LedgerRevisionPath {
        &self.ledger
    }
    pub const fn title(&self) -> &LedgerTitle {
        &self.title
    }
    pub const fn rows(&self) -> usize {
        self.rows
    }
}

/// Exact directory page and the guard required by a subsequent mutation.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub struct LedgerDirectory {
    guard: WorkspaceGuard,
    ledgers: Vec<LedgerSummary>,
    next: Option<LedgerDirectoryCursor>,
}

impl LedgerDirectory {
    pub(crate) const fn new(
        guard: WorkspaceGuard,
        ledgers: Vec<LedgerSummary>,
        next: Option<LedgerDirectoryCursor>,
    ) -> Self {
        Self {
            guard,
            ledgers,
            next,
        }
    }
    pub const fn guard(&self) -> &WorkspaceGuard {
        &self.guard
    }
    pub fn ledgers(&self) -> &[LedgerSummary] {
        &self.ledgers
    }
    pub const fn next(&self) -> Option<&LedgerDirectoryCursor> {
        self.next.as_ref()
    }
}

/// Exact current definition reference and derived progress from one snapshot.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(bound(deserialize = "crate::received::Phase<RECEIVED>: crate::received::Receivable"))]
#[cfg_attr(feature = "json-schema", schemars(rename = "LedgerStatus"))]
pub struct LedgerStatus<const RECEIVED: bool = false> {
    guard: WorkspaceGuard,
    ledger: LedgerRevisionPath,
    rows: usize,
    progress: Vec<ProgressCount>,
}

impl LedgerStatus {
    pub(crate) const fn new(
        guard: WorkspaceGuard,
        ledger: LedgerRevisionPath,
        rows: usize,
        progress: Vec<ProgressCount>,
    ) -> Self {
        Self {
            guard,
            ledger,
            rows,
            progress,
        }
    }
}

impl<const RECEIVED: bool> LedgerStatus<RECEIVED> {
    pub const fn guard(&self) -> &WorkspaceGuard {
        &self.guard
    }
    pub const fn ledger(&self) -> &LedgerRevisionPath {
        &self.ledger
    }
    pub const fn rows(&self) -> usize {
        self.rows
    }
    pub fn progress(&self) -> &[ProgressCount] {
        &self.progress
    }
}

/// Current definition and one complete row page resolved in the same actor turn.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub struct LedgerTable {
    guard: WorkspaceGuard,
    ledger: LedgerRevisionPath,
    definition: LedgerDefinition,
    rows: Vec<DefectView>,
    next: Option<LedgerTableCursor>,
    progress: Vec<ProgressCount>,
}

impl LedgerTable {
    pub(crate) const fn new(
        guard: WorkspaceGuard,
        ledger: LedgerRevisionPath,
        definition: LedgerDefinition,
        rows: Vec<DefectView>,
        next: Option<LedgerTableCursor>,
        progress: Vec<ProgressCount>,
    ) -> Self {
        Self {
            guard,
            ledger,
            definition,
            rows,
            next,
            progress,
        }
    }
    pub const fn guard(&self) -> &WorkspaceGuard {
        &self.guard
    }
    pub const fn ledger(&self) -> &LedgerRevisionPath {
        &self.ledger
    }
    pub const fn definition(&self) -> &LedgerDefinition {
        &self.definition
    }
    pub fn rows(&self) -> &[DefectView] {
        &self.rows
    }
    pub const fn next(&self) -> Option<&LedgerTableCursor> {
        self.next.as_ref()
    }
    pub fn progress(&self) -> &[ProgressCount] {
        &self.progress
    }
}

/// Output-only navigation views; never accepted as caller-authored authority.
///
/// ```compile_fail
/// let _: pisct_ledger::NavigationResult = serde_json::from_str("{}").unwrap();
/// ```
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(
    tag = "result",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub enum NavigationResult {
    Workspaces(Box<WorkspaceNamesNavigationPage>),
    Directory(LedgerDirectory),
    Status(LedgerStatus),
    Definition(LedgerView),
    Defect(DefectView),
    Table(LedgerTable),
}
