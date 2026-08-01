use std::{
    collections::{BTreeMap, BTreeSet, btree_map::Entry},
    path::{Component, Path, PathBuf},
};

use serde::Deserialize;
use serde_json::{Map, Value};

use super::{
    coverage_registry::{ToolId, validate_scenario_key},
    lifecycle_oracle::ImportFixtureAuthority,
    scenario_capture::{BarrierResultId, ReadbackResultId, fixture_capture_ids},
};

pub(crate) const MAX_REPOSITORIES: usize = 32;
pub(crate) const MAX_CLIENTS: usize = 64;
pub(crate) const MAX_STEPS: usize = 1024;
pub(crate) const MAX_CAPTURES_AND_ASSERTIONS: usize = 4096;
const MAX_ID_BYTES: usize = 64;
const MAX_CAPTURE_ID_BYTES: usize = 192;
const MAX_SUMMARY_BYTES: usize = 1024;
const MAX_LITERAL_CONTENT_BYTES: usize = 64 * 1024;
const MAX_MESSAGE_BYTES: usize = 4096;
const MAX_PATH_BYTES: usize = 4096;

#[derive(Debug, Clone)]
pub(crate) struct ValidatedScenario {
    source: PathBuf,
    document: ScenarioDocument,
    import_authorities: BTreeMap<String, ImportFixtureAuthority>,
}

impl ValidatedScenario {
    pub(crate) fn source(&self) -> &Path {
        &self.source
    }

    pub(crate) fn document(&self) -> &ScenarioDocument {
        &self.document
    }

    pub(crate) fn import_authority(&self, repository: &str) -> Option<&ImportFixtureAuthority> {
        self.import_authorities.get(repository)
    }

    #[cfg(test)]
    pub(crate) fn document_mut_for_test(&mut self) -> &mut ScenarioDocument {
        &mut self.document
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ScenarioDocument {
    schema: u64,
    id: String,
    summary: String,
    tier: Tier,
    platform: Platform,
    database_fixture: DatabaseFixture,
    #[serde(default)]
    lifecycle_oracle: Option<LifecycleOracleFixtureAuthority>,
    coverage: Vec<Coverage>,
    repositories: Vec<Repository>,
    clients: Vec<Client>,
    steps: Vec<Step>,
}

impl ScenarioDocument {
    pub(crate) fn id(&self) -> &str {
        &self.id
    }

    pub(crate) fn tier(&self) -> Tier {
        self.tier
    }

    pub(crate) fn platform(&self) -> Platform {
        self.platform
    }

    pub(crate) fn coverage(&self) -> &[Coverage] {
        &self.coverage
    }

    pub(crate) fn database_fixture(&self) -> DatabaseFixture {
        self.database_fixture
    }

    pub(crate) const fn lifecycle_oracle(&self) -> Option<LifecycleOracleFixtureAuthority> {
        self.lifecycle_oracle
    }

    pub(crate) fn repositories(&self) -> &[Repository] {
        &self.repositories
    }

    pub(crate) fn clients(&self) -> &[Client] {
        &self.clients
    }

    pub(crate) fn steps(&self) -> &[Step] {
        &self.steps
    }

    #[cfg(test)]
    pub(crate) fn steps_mut_for_test(&mut self) -> &mut [Step] {
        &mut self.steps
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum LifecycleOracleFixtureAuthority {
    Canonical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Tier {
    Fast,
    Comprehensive,
    Stress,
}

impl Tier {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Fast => "fast",
            Self::Comprehensive => "comprehensive",
            Self::Stress => "stress",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Platform {
    Any,
    Unix,
    NonUnix,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum DatabaseFixture {
    FamilyAbsent,
    ExactV5,
    FamilyUnavailable,
    FamilyUnsafe,
    OrphanWal,
    OrphanShm,
    OrphanBothSidecars,
    ZeroLength,
    Malformed,
    EmptySchema,
    MissingIdentity,
    IdentityV4,
    IdentityUnknown,
    StructureMismatch,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Repository {
    id: String,
    fixture: String,
    #[serde(default)]
    linked_worktrees: Vec<String>,
}

impl Repository {
    pub(crate) fn id(&self) -> &str {
        &self.id
    }

    pub(crate) fn fixture(&self) -> &str {
        &self.fixture
    }

    pub(crate) fn linked_worktrees(&self) -> &[String] {
        &self.linked_worktrees
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Client {
    id: String,
    repository: String,
    worktree: WorktreeSelector,
    metadata: WorkspaceMetadataMode,
}

impl Client {
    pub(crate) fn id(&self) -> &str {
        &self.id
    }

    pub(crate) fn repository(&self) -> &str {
        &self.repository
    }

    pub(crate) fn worktree(&self) -> &WorktreeSelector {
        &self.worktree
    }

    pub(crate) fn metadata(&self) -> WorkspaceMetadataMode {
        self.metadata
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum WorktreeSelector {
    Primary,
    Named { id: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum WorkspaceMetadataMode {
    Canonical,
    MissingTurn,
    MissingWorkspaces,
    EmptyWorkspaces,
    AmbiguousWorkspaces,
    MalformedDetails,
    RelativePath,
    MissingWorktree,
    OverLimitPath,
    ControlPath,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Coverage {
    Tool {
        tool: String,
    },
    Resource {
        uri: String,
    },
    RequestVariant {
        tool: String,
        variant: String,
    },
    LifecycleStage {
        stage: String,
    },
    AssignmentState {
        state: String,
    },
    SubmissionOutcome {
        outcome: String,
    },
    PathKind {
        path_kind: String,
    },
    ErrorCode {
        code: String,
    },
    Invariant {
        id: String,
    },
    Transition {
        edge: TransitionEdge,
        from: String,
        to: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TransitionEdge {
    Positive,
    Negative,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Step {
    McpCall {
        id: String,
        client: String,
        tool: String,
        arguments: Map<String, Value>,
        expected: ExpectedResult,
        assertions: Vec<Assertion>,
        captures: Vec<Capture>,
        state_effect: StateEffect,
    },
    GitCommit {
        id: String,
        repository: String,
        changes: Vec<FileChange>,
        author_time: i64,
        committer_time: i64,
        message: String,
        capture: String,
    },
    GitDirty {
        id: String,
        repository: String,
        changes: Vec<FileChange>,
    },
    GitClean {
        id: String,
        repository: String,
        paths: Vec<String>,
    },
    ServerRestart {
        id: String,
    },
    LeaderKill {
        id: String,
    },
    Parallel {
        id: String,
        group: String,
        calls: Vec<ParallelCall>,
    },
    Barrier {
        id: String,
        group: String,
    },
    Readback {
        id: String,
        client: String,
        tool: String,
        arguments: Map<String, Value>,
        expected: ExpectedResult,
        assertions: Vec<Assertion>,
        captures: Vec<Capture>,
        state_effect: StateEffect,
    },
}

impl Step {
    pub(crate) const SPEC_AUTHORIZED_KINDS: [&'static str; 9] = [
        "mcp_call",
        "git_commit",
        "git_dirty",
        "git_clean",
        "server_restart",
        "leader_kill",
        "parallel",
        "barrier",
        "readback",
    ];

    pub(crate) const fn kind(&self) -> &'static str {
        match self {
            Self::McpCall { .. } => "mcp_call",
            Self::GitCommit { .. } => "git_commit",
            Self::GitDirty { .. } => "git_dirty",
            Self::GitClean { .. } => "git_clean",
            Self::ServerRestart { .. } => "server_restart",
            Self::LeaderKill { .. } => "leader_kill",
            Self::Parallel { .. } => "parallel",
            Self::Barrier { .. } => "barrier",
            Self::Readback { .. } => "readback",
        }
    }

    pub(crate) fn id(&self) -> &str {
        match self {
            Self::McpCall { id, .. }
            | Self::GitCommit { id, .. }
            | Self::GitDirty { id, .. }
            | Self::GitClean { id, .. }
            | Self::ServerRestart { id }
            | Self::LeaderKill { id }
            | Self::Parallel { id, .. }
            | Self::Barrier { id, .. }
            | Self::Readback { id, .. } => id,
        }
    }

    pub(crate) fn public_call_contract(&self) -> Option<PublicCallContract<'_>> {
        match self {
            Self::McpCall {
                client,
                tool,
                arguments,
                expected,
                assertions,
                captures,
                state_effect,
                ..
            } => Some(PublicCallContract {
                client,
                tool,
                arguments,
                expected: *expected,
                assertions,
                captures,
                state_effect,
                readback_only: false,
            }),
            Self::Readback {
                client,
                tool,
                arguments,
                expected,
                assertions,
                captures,
                state_effect,
                ..
            } => Some(PublicCallContract {
                client,
                tool,
                arguments,
                expected: *expected,
                assertions,
                captures,
                state_effect,
                readback_only: true,
            }),
            Self::GitCommit { .. }
            | Self::GitDirty { .. }
            | Self::GitClean { .. }
            | Self::ServerRestart { .. }
            | Self::LeaderKill { .. }
            | Self::Parallel { .. }
            | Self::Barrier { .. } => None,
        }
    }

    #[cfg(test)]
    pub(crate) fn public_call_parts_mut_for_test(
        &mut self,
    ) -> Option<PublicCallPartsMutForTest<'_>> {
        match self {
            Self::McpCall {
                tool,
                arguments,
                assertions,
                state_effect,
                ..
            }
            | Self::Readback {
                tool,
                arguments,
                assertions,
                state_effect,
                ..
            } => Some(PublicCallPartsMutForTest {
                tool,
                arguments,
                assertions,
                state_effect,
            }),
            Self::GitCommit { .. }
            | Self::GitDirty { .. }
            | Self::GitClean { .. }
            | Self::ServerRestart { .. }
            | Self::LeaderKill { .. }
            | Self::Parallel { .. }
            | Self::Barrier { .. } => None,
        }
    }

    #[cfg(test)]
    pub(crate) fn remove_capture_for_test(&mut self, capture_id: &str) -> bool {
        let captures = match self {
            Self::McpCall { captures, .. } | Self::Readback { captures, .. } => captures,
            Self::GitCommit { .. }
            | Self::GitDirty { .. }
            | Self::GitClean { .. }
            | Self::ServerRestart { .. }
            | Self::LeaderKill { .. }
            | Self::Parallel { .. }
            | Self::Barrier { .. } => return false,
        };
        let original_len = captures.len();
        captures.retain(|capture| capture.id() != capture_id);
        captures.len() != original_len
    }
}

#[cfg(test)]
pub(crate) struct PublicCallPartsMutForTest<'a> {
    pub(crate) tool: &'a mut String,
    pub(crate) arguments: &'a mut Map<String, Value>,
    pub(crate) assertions: &'a mut Vec<Assertion>,
    pub(crate) state_effect: &'a mut StateEffect,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct PublicCallContract<'a> {
    client: &'a str,
    tool: &'a str,
    arguments: &'a Map<String, Value>,
    expected: ExpectedResult,
    assertions: &'a [Assertion],
    captures: &'a [Capture],
    state_effect: &'a StateEffect,
    readback_only: bool,
}

impl<'a> PublicCallContract<'a> {
    pub(crate) const fn client(&self) -> &'a str {
        self.client
    }

    pub(crate) const fn tool(&self) -> &'a str {
        self.tool
    }

    pub(crate) const fn arguments(&self) -> &'a Map<String, Value> {
        self.arguments
    }

    pub(crate) const fn expected(&self) -> ExpectedResult {
        self.expected
    }

    pub(crate) const fn assertions(&self) -> &'a [Assertion] {
        self.assertions
    }

    pub(crate) const fn captures(&self) -> &'a [Capture] {
        self.captures
    }

    pub(crate) const fn state_effect(&self) -> &'a StateEffect {
        self.state_effect
    }

    pub(crate) const fn readback_only(&self) -> bool {
        self.readback_only
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ParallelCall {
    kind: ParallelCallKind,
    id: String,
    client: String,
    tool: String,
    arguments: Map<String, Value>,
    expected: ExpectedResult,
    assertions: Vec<Assertion>,
    captures: Vec<Capture>,
    state_effect: StateEffect,
}

impl ParallelCall {
    pub(crate) fn id(&self) -> &str {
        &self.id
    }

    pub(crate) fn client(&self) -> &str {
        &self.client
    }

    pub(crate) fn tool(&self) -> &str {
        &self.tool
    }

    pub(crate) fn arguments(&self) -> &Map<String, Value> {
        &self.arguments
    }

    pub(crate) fn expected(&self) -> ExpectedResult {
        self.expected
    }

    pub(crate) fn assertions(&self) -> &[Assertion] {
        &self.assertions
    }

    pub(crate) fn captures(&self) -> &[Capture] {
        &self.captures
    }

    pub(crate) fn state_effect(&self) -> &StateEffect {
        &self.state_effect
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ParallelCallKind {
    McpCall,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum FileChange {
    Write { path: String, content: String },
    Delete { path: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ExpectedResult {
    Success,
    ToolError,
    ProtocolError,
    ProcessExit,
    Timeout,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum StateEffect {
    None,
    Unchanged,
    CursorDelta {
        delta: u64,
    },
    Readback {
        tool: String,
        arguments: Map<String, Value>,
        #[serde(default)]
        assertions: Vec<Assertion>,
    },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Capture {
    id: String,
    pointer: String,
}

impl Capture {
    pub(crate) fn id(&self) -> &str {
        &self.id
    }

    pub(crate) fn pointer(&self) -> &str {
        &self.pointer
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Assertion {
    Exact {
        value: Value,
    },
    PointerEquals {
        pointer: String,
        #[serde(default)]
        value: Option<Value>,
        #[serde(default)]
        capture: Option<String>,
    },
    PointerPresent {
        pointer: String,
    },
    PointerAbsent {
        pointer: String,
    },
    PointerNull {
        pointer: String,
    },
    ArrayLength {
        pointer: String,
        length: usize,
    },
    ArrayMembers {
        pointer: String,
        members: Vec<Value>,
    },
    ObjectKeys {
        pointer: String,
        keys: Vec<String>,
    },
    StringEquals {
        pointer: String,
        value: String,
    },
    StringContains {
        pointer: String,
        value: String,
    },
    StringStartsWith {
        pointer: String,
        value: String,
    },
    StringEndsWith {
        pointer: String,
        value: String,
    },
    ToolError {
        code: String,
        retryable: bool,
        #[serde(default)]
        path: Option<String>,
        #[serde(default)]
        generation: Option<u64>,
        #[serde(default)]
        expected_generation: Option<u64>,
        #[serde(default)]
        observed_generation: Option<u64>,
    },
    CompactLines {
        lines: Vec<String>,
    },
    CapturedEqual {
        left: String,
        right: String,
    },
    StateUnchanged,
    CursorDelta {
        delta: u64,
    },
    SelectedAction {
        path: String,
        role: String,
        stage: String,
        generation: u64,
        state: String,
    },
    DashboardUrl {
        workspace: String,
        project: String,
        path: String,
    },
    GitSpan {
        commits: Vec<String>,
    },
    RestartEqual {
        before: String,
        after: String,
    },
    Converges {
        captures: Vec<String>,
        result: Value,
    },
}

impl Assertion {
    pub(crate) fn tool_error_code(&self) -> Option<&str> {
        match self {
            Self::ToolError { code, .. } => Some(code),
            _ => None,
        }
    }

    pub(crate) fn pointer_equals_literal(&self, expected_pointer: &str) -> Option<&Value> {
        match self {
            Self::PointerEquals {
                pointer,
                value: Some(value),
                capture: None,
            } if pointer == expected_pointer => Some(value),
            _ => None,
        }
    }

    pub(crate) fn is_pointer_present(&self, expected_pointer: &str) -> bool {
        matches!(
            self,
            Self::PointerPresent { pointer } if pointer == expected_pointer
        )
    }

    #[cfg(test)]
    pub(crate) fn replace_pointer_equals_value_for_test(
        &mut self,
        expected_pointer: &str,
        replacement: Value,
    ) -> bool {
        match self {
            Self::PointerEquals {
                pointer,
                value: Some(value),
                capture: None,
            } if pointer == expected_pointer => {
                *value = replacement;
                true
            }
            _ => false,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct ModelError {
    pub(crate) location: String,
    pub(crate) detail: String,
}

impl ModelError {
    fn at(location: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            location: location.into(),
            detail: detail.into(),
        }
    }
}

#[derive(Debug)]
struct ActiveParallel {
    captures: Vec<String>,
}

#[derive(Debug, Clone, Copy)]
enum CaptureKind {
    Capture,
    FixtureRepositoryPath,
    FixtureRepositoryHead,
    FixtureWorktreePath,
    ReadbackResult,
    BarrierResult,
}

impl CaptureKind {
    fn description(self) -> &'static str {
        match self {
            Self::Capture => "capture",
            Self::FixtureRepositoryPath => "fixture repository-path capture",
            Self::FixtureRepositoryHead => "fixture repository-head capture",
            Self::FixtureWorktreePath => "fixture worktree-path capture",
            Self::ReadbackResult => "readback-result capture",
            Self::BarrierResult => "barrier-result capture",
        }
    }
}

#[derive(Debug)]
struct CaptureDeclaration {
    kind: CaptureKind,
    location: String,
}

#[derive(Debug, Clone, Copy)]
struct CallSpec<'a> {
    client: &'a str,
    tool: &'a str,
    arguments: &'a Map<String, Value>,
    expected: ExpectedResult,
    assertions: &'a [Assertion],
    captures: &'a [Capture],
    state_effect: &'a StateEffect,
    readback_only: bool,
    capture_publication: CapturePublication,
}

#[derive(Debug, Clone, Copy)]
enum CapturePublication {
    Immediate,
    Barrier,
}

#[derive(Debug)]
struct ValidationState<'a> {
    repositories: BTreeMap<&'a str, BTreeSet<&'a str>>,
    clients: BTreeSet<&'a str>,
    step_ids: BTreeSet<&'a str>,
    reserved_captures: BTreeMap<String, CaptureDeclaration>,
    available_captures: BTreeSet<String>,
    active_groups: BTreeMap<String, ActiveParallel>,
    declared_groups: BTreeSet<String>,
    dirty_paths: BTreeMap<&'a str, BTreeSet<String>>,
    captures_and_assertions: usize,
    execution_step_count: usize,
}

impl<'a> ValidationState<'a> {
    fn new() -> Self {
        Self {
            repositories: BTreeMap::new(),
            clients: BTreeSet::new(),
            step_ids: BTreeSet::new(),
            reserved_captures: BTreeMap::new(),
            available_captures: BTreeSet::new(),
            active_groups: BTreeMap::new(),
            declared_groups: BTreeSet::new(),
            dirty_paths: BTreeMap::new(),
            captures_and_assertions: 0,
            execution_step_count: 0,
        }
    }

    fn account_captures_and_assertions(
        &mut self,
        location: &str,
        captures: usize,
        assertions: usize,
    ) -> Result<(), ModelError> {
        self.captures_and_assertions = self
            .captures_and_assertions
            .checked_add(captures)
            .and_then(|count| count.checked_add(assertions))
            .ok_or_else(|| {
                ModelError::at(
                    location,
                    "capture plus assertion count overflowed the platform limit",
                )
            })?;
        if self.captures_and_assertions > MAX_CAPTURES_AND_ASSERTIONS {
            Err(ModelError::at(
                location,
                format!("capture plus assertion count exceeds {MAX_CAPTURES_AND_ASSERTIONS}"),
            ))
        } else {
            Ok(())
        }
    }
}

pub(crate) fn validate_scenario(
    source: &Path,
    document: ScenarioDocument,
    fixture_packets: &BTreeMap<String, Option<ImportFixtureAuthority>>,
) -> Result<ValidatedScenario, ModelError> {
    if document.schema != 1 {
        return Err(ModelError::at(
            "$.schema",
            format!("schema must equal 1, observed {}", document.schema),
        ));
    }
    validate_id("$.id", &document.id)?;
    validate_nonempty_bounded("$.summary", &document.summary, MAX_SUMMARY_BYTES)?;
    validate_platform(document.platform)?;
    if matches!(
        document.database_fixture,
        DatabaseFixture::FamilyUnavailable | DatabaseFixture::FamilyUnsafe
    ) && document.platform == Platform::Any
    {
        return Err(ModelError::at(
            "$.platform",
            "platform-specific database fixture requires unix or non_unix",
        ));
    }
    if document.coverage.is_empty() {
        return Err(ModelError::at("$.coverage", "coverage must not be empty"));
    }
    if document.repositories.len() > MAX_REPOSITORIES {
        return Err(ModelError::at(
            "$.repositories",
            format!("repository count exceeds {MAX_REPOSITORIES}"),
        ));
    }
    if document.clients.len() > MAX_CLIENTS {
        return Err(ModelError::at(
            "$.clients",
            format!("client count exceeds {MAX_CLIENTS}"),
        ));
    }
    if document.steps.is_empty() {
        return Err(ModelError::at("$.steps", "steps must not be empty"));
    }
    if document.steps.len() > MAX_STEPS {
        return Err(ModelError::at(
            "$.steps",
            format!("step count exceeds {MAX_STEPS}"),
        ));
    }

    validate_coverage(&document.coverage)?;
    let mut state = ValidationState::new();
    let fixture_paths = fixture_packets.keys().cloned().collect();
    validate_repositories(&document.repositories, &fixture_paths, &mut state)?;
    validate_clients(&document.clients, &mut state)?;
    validate_lifecycle_oracle_authority(&document)?;
    validate_steps(&document.steps, &mut state)?;
    if state.execution_step_count > MAX_STEPS {
        return Err(ModelError::at(
            "$.steps",
            format!("expanded step count exceeds {MAX_STEPS}"),
        ));
    }
    if !state.active_groups.is_empty() {
        return Err(ModelError::at(
            "$.steps",
            format!(
                "parallel groups lack matching barriers: {:?}",
                state.active_groups.keys().collect::<Vec<_>>()
            ),
        ));
    }
    let import_authorities = document
        .repositories
        .iter()
        .filter_map(|repository| {
            fixture_packets
                .get(&repository.fixture)
                .and_then(Option::as_ref)
                .cloned()
                .map(|authority| (repository.id.clone(), authority))
        })
        .collect();
    Ok(ValidatedScenario {
        source: source.to_owned(),
        document,
        import_authorities,
    })
}

fn validate_lifecycle_oracle_authority(document: &ScenarioDocument) -> Result<(), ModelError> {
    let Some(LifecycleOracleFixtureAuthority::Canonical) = document.lifecycle_oracle else {
        return Ok(());
    };
    let [repository] = document.repositories.as_slice() else {
        return Err(ModelError::at(
            "$.lifecycle_oracle",
            "canonical lifecycle oracle authority requires exactly one fixture repository",
        ));
    };
    let has_canonical_primary = document.clients.iter().any(|client| {
        client.repository == repository.id
            && matches!(client.worktree, WorktreeSelector::Primary)
            && client.metadata == WorkspaceMetadataMode::Canonical
    });
    if !has_canonical_primary {
        return Err(ModelError::at(
            "$.lifecycle_oracle",
            "canonical lifecycle oracle authority requires a canonical primary-worktree client",
        ));
    }
    Ok(())
}

fn validate_platform(platform: Platform) -> Result<(), ModelError> {
    let supported = match platform {
        Platform::Any => true,
        Platform::Unix => cfg!(unix),
        Platform::NonUnix => !cfg!(unix),
    };
    if supported {
        Ok(())
    } else {
        Err(ModelError::at(
            "$.platform",
            format!("scenario platform {platform:?} is unsupported on this host"),
        ))
    }
}

fn validate_coverage(coverage: &[Coverage]) -> Result<(), ModelError> {
    let mut represented = BTreeSet::new();
    for (index, key) in coverage.iter().enumerate() {
        let location = format!("$.coverage[{index}]");
        let identity = validate_scenario_key(key)
            .map_err(|detail| ModelError::at(location.clone(), detail))?;
        if !represented.insert(identity) {
            return Err(ModelError::at(location, "duplicate coverage key"));
        }
    }
    Ok(())
}

fn validate_repositories<'a>(
    repositories: &'a [Repository],
    fixture_packets: &BTreeSet<String>,
    state: &mut ValidationState<'a>,
) -> Result<(), ModelError> {
    for (index, repository) in repositories.iter().enumerate() {
        let location = format!("$.repositories[{index}]");
        validate_id(&format!("{location}.id"), &repository.id)?;
        validate_relative_path(&format!("{location}.fixture"), &repository.fixture)?;
        if !fixture_packets.contains(&repository.fixture) {
            return Err(ModelError::at(
                format!("{location}.fixture"),
                format!("fixture packet {:?} is not declared", repository.fixture),
            ));
        }
        let mut worktrees = BTreeSet::new();
        for (worktree_index, worktree) in repository.linked_worktrees.iter().enumerate() {
            let worktree_location = format!("{location}.linked_worktrees[{worktree_index}]");
            validate_id(&worktree_location, worktree)?;
            if !worktrees.insert(worktree.as_str()) {
                return Err(ModelError::at(
                    worktree_location,
                    format!("duplicate linked worktree {worktree:?}"),
                ));
            }
        }
        if state
            .repositories
            .insert(repository.id.as_str(), worktrees)
            .is_some()
        {
            return Err(ModelError::at(
                format!("{location}.id"),
                format!("duplicate repository id {:?}", repository.id),
            ));
        }
        state
            .dirty_paths
            .insert(repository.id.as_str(), BTreeSet::new());
        for (capture_index, capture) in fixture_capture_ids(
            &repository.id,
            repository.linked_worktrees.iter().map(String::as_str),
        )
        .into_iter()
        .enumerate()
        {
            let (capture_location, kind) = match capture_index {
                0 => (format!("{location}.id"), CaptureKind::FixtureRepositoryPath),
                1 => (format!("{location}.id"), CaptureKind::FixtureRepositoryHead),
                _ => (
                    format!("{location}.linked_worktrees[{}]", capture_index - 2),
                    CaptureKind::FixtureWorktreePath,
                ),
            };
            reserve_capture_kind(&capture_location, capture.capture_id(), kind, state)?;
            state.account_captures_and_assertions(&capture_location, 1, 0)?;
            publish_capture(&capture_location, capture.capture_id().to_owned(), state)?;
        }
    }
    Ok(())
}

fn validate_clients<'a>(
    clients: &'a [Client],
    state: &mut ValidationState<'a>,
) -> Result<(), ModelError> {
    for (index, client) in clients.iter().enumerate() {
        let location = format!("$.clients[{index}]");
        validate_id(&format!("{location}.id"), &client.id)?;
        let Some(worktrees) = state.repositories.get(client.repository.as_str()) else {
            return Err(ModelError::at(
                format!("{location}.repository"),
                format!("undeclared repository {:?}", client.repository),
            ));
        };
        if let WorktreeSelector::Named { id } = &client.worktree {
            validate_id(&format!("{location}.worktree.id"), id)?;
            if !worktrees.contains(id.as_str()) {
                return Err(ModelError::at(
                    format!("{location}.worktree.id"),
                    format!("undeclared worktree {id:?}"),
                ));
            }
        }
        let _metadata_mode = client.metadata;
        if !state.clients.insert(client.id.as_str()) {
            return Err(ModelError::at(
                format!("{location}.id"),
                format!("duplicate client id {:?}", client.id),
            ));
        }
    }
    Ok(())
}

fn validate_steps<'a>(
    steps: &'a [Step],
    state: &mut ValidationState<'a>,
) -> Result<(), ModelError> {
    for (index, step) in steps.iter().enumerate() {
        let location = format!("$.steps[{index}]");
        state.execution_step_count += 1;
        match step {
            Step::McpCall {
                id,
                client,
                tool,
                arguments,
                expected,
                assertions,
                captures,
                state_effect,
            } => {
                validate_step_id(&location, id, state)?;
                validate_call(
                    &location,
                    CallSpec {
                        client,
                        tool,
                        arguments,
                        expected: *expected,
                        assertions,
                        captures,
                        state_effect,
                        readback_only: false,
                        capture_publication: CapturePublication::Immediate,
                    },
                    state,
                )?;
            }
            Step::Readback {
                id,
                client,
                tool,
                arguments,
                expected,
                assertions,
                captures,
                state_effect,
            } => {
                validate_step_id(&location, id, state)?;
                let result = ReadbackResultId::for_step(id);
                reserve_capture_kind(
                    &format!("{location}.id"),
                    result.capture_id(),
                    CaptureKind::ReadbackResult,
                    state,
                )?;
                state.account_captures_and_assertions(&format!("{location}.id"), 1, 0)?;
                validate_call(
                    &location,
                    CallSpec {
                        client,
                        tool,
                        arguments,
                        expected: *expected,
                        assertions,
                        captures,
                        state_effect,
                        readback_only: true,
                        capture_publication: CapturePublication::Immediate,
                    },
                    state,
                )?;
                publish_capture(
                    &format!("{location}.id"),
                    result.capture_id().to_owned(),
                    state,
                )?;
            }
            Step::GitCommit {
                id,
                repository,
                changes,
                author_time,
                committer_time,
                message,
                capture,
            } => {
                validate_step_id(&location, id, state)?;
                require_repository(&format!("{location}.repository"), repository, state)?;
                validate_changes(&location, repository, changes, false, state)?;
                validate_git_time(&format!("{location}.author_time"), *author_time)?;
                validate_git_time(&format!("{location}.committer_time"), *committer_time)?;
                validate_nonempty_bounded(
                    &format!("{location}.message"),
                    message,
                    MAX_MESSAGE_BYTES,
                )?;
                reserve_capture(&format!("{location}.capture"), capture, state)?;
                state.account_captures_and_assertions(&format!("{location}.capture"), 1, 0)?;
                publish_capture(&format!("{location}.capture"), capture.clone(), state)?;
            }
            Step::GitDirty {
                id,
                repository,
                changes,
            } => {
                validate_step_id(&location, id, state)?;
                require_repository(&format!("{location}.repository"), repository, state)?;
                validate_changes(&location, repository, changes, true, state)?;
            }
            Step::GitClean {
                id,
                repository,
                paths,
            } => {
                validate_step_id(&location, id, state)?;
                require_repository(&format!("{location}.repository"), repository, state)?;
                if paths.is_empty() {
                    return Err(ModelError::at(
                        format!("{location}.paths"),
                        "git_clean paths must not be empty",
                    ));
                }
                let dirty = state
                    .dirty_paths
                    .get_mut(repository.as_str())
                    .expect("declared repository has dirty-path state");
                for (path_index, path) in paths.iter().enumerate() {
                    validate_relative_path(&format!("{location}.paths[{path_index}]"), path)?;
                    if !dirty.remove(path) {
                        return Err(ModelError::at(
                            format!("{location}.paths[{path_index}]"),
                            format!("git_clean path {path:?} was not declared dirty earlier"),
                        ));
                    }
                }
            }
            Step::ServerRestart { id } | Step::LeaderKill { id } => {
                validate_step_id(&location, id, state)?;
            }
            Step::Parallel { id, group, calls } => {
                validate_step_id(&location, id, state)?;
                validate_id(&format!("{location}.group"), group)?;
                if !state.declared_groups.insert(group.clone()) {
                    return Err(ModelError::at(
                        format!("{location}.group"),
                        format!("duplicate parallel group {group:?}"),
                    ));
                }
                if let Some((active_group, _)) = state.active_groups.first_key_value() {
                    return Err(ModelError::at(
                        format!("{location}.group"),
                        format!(
                            "cannot start parallel group {group:?} while group {active_group:?} is active"
                        ),
                    ));
                }
                let result = BarrierResultId::for_group(group);
                reserve_capture_kind(
                    &format!("{location}.group"),
                    result.capture_id(),
                    CaptureKind::BarrierResult,
                    state,
                )?;
                state.account_captures_and_assertions(&format!("{location}.group"), 1, 0)?;
                let mut group_captures = Vec::new();
                for (call_index, call) in calls.iter().enumerate() {
                    state.execution_step_count += 1;
                    let call_location = format!("{location}.calls[{call_index}]");
                    if call.kind != ParallelCallKind::McpCall {
                        return Err(ModelError::at(
                            format!("{call_location}.kind"),
                            "parallel controls may contain only mcp_call",
                        ));
                    }
                    validate_step_id(&call_location, &call.id, state)?;
                    validate_call(
                        &call_location,
                        CallSpec {
                            client: &call.client,
                            tool: &call.tool,
                            arguments: &call.arguments,
                            expected: call.expected,
                            assertions: &call.assertions,
                            captures: &call.captures,
                            state_effect: &call.state_effect,
                            readback_only: false,
                            capture_publication: CapturePublication::Barrier,
                        },
                        state,
                    )?;
                    group_captures.extend(call.captures.iter().map(|capture| capture.id.clone()));
                }
                if state
                    .active_groups
                    .insert(
                        group.clone(),
                        ActiveParallel {
                            captures: group_captures,
                        },
                    )
                    .is_some()
                {
                    return Err(ModelError::at(
                        format!("{location}.group"),
                        format!("duplicate active parallel group {group:?}"),
                    ));
                }
            }
            Step::Barrier { id, group } => {
                validate_step_id(&location, id, state)?;
                validate_id(&format!("{location}.group"), group)?;
                let Some(active) = state.active_groups.remove(group) else {
                    return Err(ModelError::at(
                        format!("{location}.group"),
                        format!("barrier references undeclared or completed group {group:?}"),
                    ));
                };
                for capture in active.captures {
                    publish_capture(&format!("{location}.group"), capture, state)?;
                }
                let result = BarrierResultId::for_group(group);
                publish_capture(
                    &format!("{location}.group"),
                    result.capture_id().to_owned(),
                    state,
                )?;
            }
        }
    }
    Ok(())
}

fn validate_call(
    location: &str,
    call: CallSpec<'_>,
    state: &mut ValidationState<'_>,
) -> Result<(), ModelError> {
    if !state.clients.contains(call.client) {
        return Err(ModelError::at(
            format!("{location}.client"),
            format!("undeclared client {:?}", call.client),
        ));
    }
    let read_only = require_tool(&format!("{location}.tool"), call.tool)?;
    if call.readback_only && !read_only {
        return Err(ModelError::at(
            format!("{location}.tool"),
            "readback control requires a public read tool",
        ));
    }
    let _expected_result = call.expected;
    validate_references(
        &Value::Object(call.arguments.clone()),
        &format!("{location}.arguments"),
        &state.available_captures,
    )?;
    validate_state_effect(location, read_only, call.state_effect, state)?;
    for (assertion_index, assertion) in call.assertions.iter().enumerate() {
        validate_assertion(
            assertion,
            &format!("{location}.assertions[{assertion_index}]"),
            &state.available_captures,
        )?;
    }
    for (capture_index, capture) in call.captures.iter().enumerate() {
        let capture_location = format!("{location}.captures[{capture_index}]");
        reserve_capture(&format!("{capture_location}.id"), &capture.id, state)?;
        validate_pointer(&format!("{capture_location}.pointer"), &capture.pointer)?;
    }
    let state_assertion_count = match call.state_effect {
        StateEffect::Readback { assertions, .. } => assertions.len(),
        StateEffect::None | StateEffect::Unchanged | StateEffect::CursorDelta { .. } => 0,
    };
    state.account_captures_and_assertions(
        location,
        call.captures.len(),
        call.assertions.len() + state_assertion_count,
    )?;
    if matches!(call.capture_publication, CapturePublication::Immediate) {
        for capture in call.captures {
            publish_capture(&format!("{location}.captures"), capture.id.clone(), state)?;
        }
    }
    Ok(())
}

fn validate_state_effect(
    location: &str,
    read_only: bool,
    effect: &StateEffect,
    state: &ValidationState<'_>,
) -> Result<(), ModelError> {
    match effect {
        StateEffect::None if read_only => Ok(()),
        StateEffect::None => Err(ModelError::at(
            format!("{location}.state_effect"),
            "mutating call must declare unchanged, cursor_delta, or readback state effect",
        )),
        StateEffect::Unchanged if !read_only => Ok(()),
        StateEffect::CursorDelta { delta } if !read_only => {
            let _expected_delta = delta;
            Ok(())
        }
        StateEffect::Readback {
            tool,
            arguments,
            assertions,
        } if !read_only => {
            let readback_is_read_only =
                require_tool(&format!("{location}.state_effect.tool"), tool)?;
            if !readback_is_read_only {
                return Err(ModelError::at(
                    format!("{location}.state_effect.tool"),
                    "state-effect readback must use a public read tool",
                ));
            }
            validate_references(
                &Value::Object(arguments.clone()),
                &format!("{location}.state_effect.arguments"),
                &state.available_captures,
            )?;
            for (index, assertion) in assertions.iter().enumerate() {
                validate_assertion(
                    assertion,
                    &format!("{location}.state_effect.assertions[{index}]"),
                    &state.available_captures,
                )?;
            }
            Ok(())
        }
        _ => Err(ModelError::at(
            format!("{location}.state_effect"),
            "read call must declare state_effect none",
        )),
    }
}

fn validate_assertion(
    assertion: &Assertion,
    location: &str,
    captures: &BTreeSet<String>,
) -> Result<(), ModelError> {
    match assertion {
        Assertion::Exact { value } => validate_references(value, location, captures),
        Assertion::PointerEquals {
            pointer,
            value,
            capture,
        } => {
            validate_pointer(&format!("{location}.pointer"), pointer)?;
            if value.is_some() == capture.is_some() {
                return Err(ModelError::at(
                    location,
                    "pointer_equals requires exactly one of value or capture",
                ));
            }
            if let Some(value) = value {
                validate_references(value, &format!("{location}.value"), captures)?;
            }
            if let Some(capture) = capture {
                require_capture(&format!("{location}.capture"), capture, captures)?;
            }
            Ok(())
        }
        Assertion::PointerPresent { pointer }
        | Assertion::PointerAbsent { pointer }
        | Assertion::PointerNull { pointer } => {
            validate_pointer(&format!("{location}.pointer"), pointer)
        }
        Assertion::ArrayLength { pointer, length } => {
            validate_pointer(&format!("{location}.pointer"), pointer)?;
            let _expected_length = length;
            Ok(())
        }
        Assertion::ArrayMembers { pointer, members } => {
            validate_pointer(&format!("{location}.pointer"), pointer)?;
            for (index, member) in members.iter().enumerate() {
                validate_references(member, &format!("{location}.members[{index}]"), captures)?;
            }
            Ok(())
        }
        Assertion::ObjectKeys { pointer, keys } => {
            validate_pointer(&format!("{location}.pointer"), pointer)?;
            let mut unique = BTreeSet::new();
            for (index, key) in keys.iter().enumerate() {
                validate_nonempty_bounded(
                    &format!("{location}.keys[{index}]"),
                    key,
                    MAX_LITERAL_CONTENT_BYTES,
                )?;
                if !unique.insert(key) {
                    return Err(ModelError::at(
                        format!("{location}.keys[{index}]"),
                        format!("duplicate object key {key:?}"),
                    ));
                }
            }
            Ok(())
        }
        Assertion::StringEquals { pointer, value }
        | Assertion::StringContains { pointer, value }
        | Assertion::StringStartsWith { pointer, value }
        | Assertion::StringEndsWith { pointer, value } => {
            validate_pointer(&format!("{location}.pointer"), pointer)?;
            validate_nonempty_bounded(
                &format!("{location}.value"),
                value,
                MAX_LITERAL_CONTENT_BYTES,
            )
        }
        Assertion::ToolError {
            code,
            retryable,
            path,
            generation,
            expected_generation,
            observed_generation,
        } => {
            validate_token(&format!("{location}.code"), code)?;
            let _expected_fields = (
                retryable,
                path,
                generation,
                expected_generation,
                observed_generation,
            );
            Ok(())
        }
        Assertion::CompactLines { lines } => {
            if lines.is_empty() || lines.iter().any(String::is_empty) {
                return Err(ModelError::at(
                    format!("{location}.lines"),
                    "compact semantic lines must be nonempty",
                ));
            }
            Ok(())
        }
        Assertion::CapturedEqual { left, right }
        | Assertion::RestartEqual {
            before: left,
            after: right,
        } => {
            require_capture(&format!("{location}.left"), left, captures)?;
            require_capture(&format!("{location}.right"), right, captures)
        }
        Assertion::GitSpan { commits } => {
            if commits.is_empty() {
                return Err(ModelError::at(
                    format!("{location}.commits"),
                    "git span commit captures must not be empty",
                ));
            }
            for (index, capture) in commits.iter().enumerate() {
                require_capture(&format!("{location}.commits[{index}]"), capture, captures)?;
            }
            Ok(())
        }
        Assertion::Converges {
            captures: convergence_captures,
            result,
        } => {
            if convergence_captures.is_empty() {
                return Err(ModelError::at(
                    format!("{location}.captures"),
                    "convergence captures must not be empty",
                ));
            }
            for (index, capture) in convergence_captures.iter().enumerate() {
                require_capture(&format!("{location}.captures[{index}]"), capture, captures)?;
            }
            validate_references(result, &format!("{location}.result"), captures)
        }
        Assertion::StateUnchanged => Ok(()),
        Assertion::CursorDelta { delta } => {
            let _expected_delta = delta;
            Ok(())
        }
        Assertion::SelectedAction {
            path,
            role,
            stage,
            generation,
            state,
        } => {
            validate_relative_path(&format!("{location}.path"), path)?;
            validate_token(&format!("{location}.role"), role)?;
            validate_token(&format!("{location}.stage"), stage)?;
            validate_token(&format!("{location}.state"), state)?;
            let _expected_generation = generation;
            Ok(())
        }
        Assertion::DashboardUrl {
            workspace,
            project,
            path,
        } => {
            validate_token(&format!("{location}.workspace"), workspace)?;
            validate_relative_path(&format!("{location}.project"), project)?;
            validate_relative_path(&format!("{location}.path"), path)
        }
    }
}

fn validate_changes(
    location: &str,
    repository: &str,
    changes: &[FileChange],
    retain_dirty: bool,
    state: &mut ValidationState<'_>,
) -> Result<(), ModelError> {
    if changes.is_empty() {
        return Err(ModelError::at(
            format!("{location}.changes"),
            "file changes must not be empty",
        ));
    }
    let mut paths = BTreeSet::new();
    for (index, change) in changes.iter().enumerate() {
        let change_location = format!("{location}.changes[{index}]");
        let path = match change {
            FileChange::Write { path, content } => {
                if content.len() > MAX_LITERAL_CONTENT_BYTES {
                    return Err(ModelError::at(
                        format!("{change_location}.content"),
                        format!("literal content exceeds {MAX_LITERAL_CONTENT_BYTES} bytes"),
                    ));
                }
                path
            }
            FileChange::Delete { path } => path,
        };
        validate_relative_path(&format!("{change_location}.path"), path)?;
        if path == ".git" || path.starts_with(".git/") {
            return Err(ModelError::at(
                format!("{change_location}.path"),
                "fixture file changes cannot select Git internals",
            ));
        }
        if !paths.insert(path.as_str()) {
            return Err(ModelError::at(
                format!("{change_location}.path"),
                format!("duplicate file-change path {path:?}"),
            ));
        }
        if retain_dirty {
            state
                .dirty_paths
                .get_mut(repository)
                .expect("declared repository has dirty-path state")
                .insert(path.clone());
        }
    }
    Ok(())
}

fn validate_step_id<'a>(
    location: &str,
    id: &'a str,
    state: &mut ValidationState<'a>,
) -> Result<(), ModelError> {
    validate_id(&format!("{location}.id"), id)?;
    if state.step_ids.insert(id) {
        Ok(())
    } else {
        Err(ModelError::at(
            format!("{location}.id"),
            format!("duplicate step id {id:?}"),
        ))
    }
}

fn reserve_capture(
    location: &str,
    id: &str,
    state: &mut ValidationState<'_>,
) -> Result<(), ModelError> {
    reserve_capture_kind(location, id, CaptureKind::Capture, state)
}

fn reserve_capture_kind(
    location: &str,
    id: &str,
    kind: CaptureKind,
    state: &mut ValidationState<'_>,
) -> Result<(), ModelError> {
    if matches!(kind, CaptureKind::Capture) {
        validate_id(location, id)?;
    } else {
        validate_capture_id(location, id)?;
    }
    match state.reserved_captures.entry(id.to_owned()) {
        Entry::Vacant(entry) => {
            entry.insert(CaptureDeclaration {
                kind,
                location: location.to_owned(),
            });
            Ok(())
        }
        Entry::Occupied(entry) => {
            let previous = entry.get();
            Err(ModelError::at(
                location,
                format!(
                    "duplicate capture identifier collision for {id:?}: {} at {location} conflicts with {} at {}",
                    kind.description(),
                    previous.kind.description(),
                    previous.location
                ),
            ))
        }
    }
}

fn publish_capture(
    location: &str,
    id: String,
    state: &mut ValidationState<'_>,
) -> Result<(), ModelError> {
    if state.available_captures.insert(id.clone()) {
        Ok(())
    } else {
        Err(ModelError::at(
            location,
            format!("capture {id:?} was already published"),
        ))
    }
}

fn require_capture(
    location: &str,
    id: &str,
    captures: &BTreeSet<String>,
) -> Result<(), ModelError> {
    validate_capture_id(location, id)?;
    if captures.contains(id) {
        Ok(())
    } else {
        Err(ModelError::at(
            location,
            format!("reference to undeclared or incomplete capture {id:?}"),
        ))
    }
}

fn validate_references(
    value: &Value,
    location: &str,
    captures: &BTreeSet<String>,
) -> Result<(), ModelError> {
    match value {
        Value::Object(object) => {
            if let Some(reference) = object.get("$ref") {
                if object.len() != 1 {
                    return Err(ModelError::at(
                        location,
                        "reference object must contain only $ref",
                    ));
                }
                let id = reference.as_str().ok_or_else(|| {
                    ModelError::at(location, "reference identifier must be a string")
                })?;
                return require_capture(location, id, captures);
            }
            for (key, nested) in object {
                validate_references(nested, &format!("{location}.{key}"), captures)?;
            }
            Ok(())
        }
        Value::Array(values) => {
            for (index, nested) in values.iter().enumerate() {
                validate_references(nested, &format!("{location}[{index}]"), captures)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn validate_pointer(location: &str, pointer: &str) -> Result<(), ModelError> {
    if !pointer.is_empty() && !pointer.starts_with('/') {
        return Err(ModelError::at(
            location,
            "JSON pointer must be empty or begin with '/'",
        ));
    }
    let bytes = pointer.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'~' {
            if bytes
                .get(index + 1)
                .is_none_or(|escaped| !matches!(escaped, b'0' | b'1'))
            {
                return Err(ModelError::at(
                    location,
                    "JSON pointer contains a malformed RFC 6901 escape",
                ));
            }
            index += 1;
        }
        index += 1;
    }
    Ok(())
}

fn require_repository(
    location: &str,
    id: &str,
    state: &ValidationState<'_>,
) -> Result<(), ModelError> {
    if state.repositories.contains_key(id) {
        Ok(())
    } else {
        Err(ModelError::at(
            location,
            format!("undeclared repository {id:?}"),
        ))
    }
}

fn require_tool(location: &str, tool: &str) -> Result<bool, ModelError> {
    if matches!(tool, "resources/list" | "resources/read") {
        return Ok(true);
    }
    ToolId::parse(tool)
        .map(ToolId::is_read_only)
        .map_err(|_| ModelError::at(location, format!("unknown tool {tool:?}")))
}

fn validate_id(location: &str, value: &str) -> Result<(), ModelError> {
    validate_kebab_id(location, value, MAX_ID_BYTES)
}

fn validate_capture_id(location: &str, value: &str) -> Result<(), ModelError> {
    validate_kebab_id(location, value, MAX_CAPTURE_ID_BYTES)
}

fn validate_kebab_id(location: &str, value: &str, maximum_bytes: usize) -> Result<(), ModelError> {
    if value.is_empty()
        || value.len() > maximum_bytes
        || value.starts_with('-')
        || value.ends_with('-')
        || value.contains("--")
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    {
        return Err(ModelError::at(
            location,
            format!("id {value:?} must be normalized lowercase-kebab"),
        ));
    }
    Ok(())
}

fn validate_token(location: &str, value: &str) -> Result<(), ModelError> {
    if value.is_empty()
        || value.len() > MAX_ID_BYTES
        || !value.bytes().all(|byte| {
            byte.is_ascii_lowercase()
                || byte.is_ascii_digit()
                || matches!(byte, b'-' | b'_' | b':' | b'.')
        })
    {
        return Err(ModelError::at(
            location,
            format!("value {value:?} is not a normalized token"),
        ));
    }
    Ok(())
}

fn validate_nonempty_bounded(
    location: &str,
    value: &str,
    maximum: usize,
) -> Result<(), ModelError> {
    if value.trim().is_empty() {
        return Err(ModelError::at(location, "value must not be empty"));
    }
    if value.len() > maximum {
        return Err(ModelError::at(
            location,
            format!("value exceeds {maximum} bytes"),
        ));
    }
    Ok(())
}

fn validate_relative_path(location: &str, value: &str) -> Result<(), ModelError> {
    if value.is_empty()
        || value.len() > MAX_PATH_BYTES
        || value.contains('\\')
        || value.contains('\0')
        || value.chars().any(char::is_control)
        || value.starts_with('/')
        || value.ends_with('/')
        || value.contains("//")
        || value
            .split('/')
            .next()
            .is_some_and(|component| component.contains(':'))
    {
        return Err(ModelError::at(
            location,
            format!("path {value:?} is not normalized and relative"),
        ));
    }
    let path = Path::new(value);
    if path.is_absolute()
        || path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
        || path.to_string_lossy() != value
    {
        return Err(ModelError::at(
            location,
            format!("path {value:?} is not normalized and relative"),
        ));
    }
    Ok(())
}

fn validate_git_time(location: &str, value: i64) -> Result<(), ModelError> {
    const MAX_FIXTURE_TIMESTAMP: i64 = 4_102_444_800;
    if (0..=MAX_FIXTURE_TIMESTAMP).contains(&value) {
        Ok(())
    } else {
        Err(ModelError::at(
            location,
            "Git fixture timestamp is outside the bounded UTC range",
        ))
    }
}
