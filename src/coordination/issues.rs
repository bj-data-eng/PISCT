use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

use serde::{Deserialize, Deserializer, Serialize, de};
use serde_json::Value;
use uuid::Uuid;

use super::{
    domain::{GitObjectId, RepositoryRelativePath, WorkspaceProvenanceKey},
    path::{HierarchyPath, PathError},
    role::{
        CoordinatorIssueCommandInput, CoordinatorIssueRequest, IssueDetailView,
        IssueHistoryEntryView, IssueHistoryEventView, IssueMutationOperationView,
        IssueMutationResult, IssuePriorityInput, IssueReadQueryInput, IssueReadRequest,
        IssueReadResult, IssueReadView, IssueStateInput, IssueSummaryView, ReadFormat,
    },
    sha256,
};

const MAX_SIGNED_STORAGE_VALUE: u64 = i64::MAX as u64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum IssueModelError {
    InvalidIdentity,
    EmptyContent {
        field: &'static str,
    },
    InvalidControl {
        field: &'static str,
    },
    ContentTooLong {
        field: &'static str,
        maximum: usize,
        observed: usize,
    },
    InvalidCursor,
    CursorExhausted,
    InvalidRevision,
    RevisionExhausted,
    InvalidCommentCount,
    CommentCountExhausted,
    InvalidSequence,
    SequenceExhausted,
    InvalidTotalCount,
    TotalCountExhausted,
    InvalidTransition {
        from: IssueState,
        to: IssueState,
    },
    NoOpEdit,
    EmptyFilter {
        field: &'static str,
    },
    DuplicateFilter {
        field: &'static str,
    },
    InvalidPageLimit,
    ContinuationRequiresCursor {
        field: &'static str,
    },
    InvalidContinuation {
        field: &'static str,
    },
    InvalidRequestKey,
    CollectionTooLarge {
        field: &'static str,
        maximum: usize,
        observed: usize,
    },
    InvalidLabel,
    InvalidAttribute {
        reason: &'static str,
    },
    InvalidReference {
        reason: &'static str,
    },
    EmptyEdit,
    DuplicateIssue,
    InvalidSearch {
        reason: &'static str,
    },
    InvalidActivity {
        reason: &'static str,
    },
    Path(PathError),
}

impl fmt::Display for IssueModelError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidIdentity => {
                formatter.write_str("issue identity must be a canonical UUIDv7")
            }
            Self::EmptyContent { field } => write!(formatter, "{field} must not be empty"),
            Self::InvalidControl { field } => {
                write!(formatter, "{field} contains a disallowed control character")
            }
            Self::ContentTooLong {
                field,
                maximum,
                observed,
            } => write!(
                formatter,
                "{field} exceeds its {maximum}-byte limit (observed {observed} bytes)"
            ),
            Self::InvalidCursor => {
                formatter.write_str("issue cursor exceeds the signed 64-bit storage domain")
            }
            Self::CursorExhausted => formatter.write_str("issue cursor is exhausted"),
            Self::InvalidRevision => formatter.write_str(
                "issue revision must be positive and fit the signed 64-bit storage domain",
            ),
            Self::RevisionExhausted => formatter.write_str("issue revision is exhausted"),
            Self::InvalidCommentCount => {
                formatter.write_str("issue comment count exceeds the signed 64-bit storage domain")
            }
            Self::CommentCountExhausted => formatter.write_str("issue comment count is exhausted"),
            Self::InvalidSequence => formatter.write_str(
                "issue history sequence must be positive and fit the signed 64-bit storage domain",
            ),
            Self::SequenceExhausted => formatter.write_str("issue history sequence is exhausted"),
            Self::InvalidTotalCount => {
                formatter.write_str("issue total count exceeds the signed 64-bit storage domain")
            }
            Self::TotalCountExhausted => formatter.write_str("issue total count is exhausted"),
            Self::InvalidTransition { from, to } => {
                write!(
                    formatter,
                    "issue state transition from {from} to {to} is not allowed"
                )
            }
            Self::NoOpEdit => {
                formatter.write_str("issue edit must change title, detail, or priority")
            }
            Self::EmptyFilter { field } => write!(formatter, "{field} filter must not be empty"),
            Self::DuplicateFilter { field } => {
                write!(formatter, "{field} filter contains a duplicate value")
            }
            Self::InvalidPageLimit => {
                formatter.write_str("issue page limit must be between 1 and 128")
            }
            Self::ContinuationRequiresCursor { field } => {
                write!(formatter, "{field} requires issue_cursor")
            }
            Self::InvalidContinuation { field } => {
                write!(
                    formatter,
                    "{field} does not belong to the selected issue result set"
                )
            }
            Self::InvalidRequestKey => {
                formatter.write_str("issue request key must be a canonical sha256 digest")
            }
            Self::CollectionTooLarge {
                field,
                maximum,
                observed,
            } => write!(
                formatter,
                "{field} exceeds its {maximum}-item limit (observed {observed} items)"
            ),
            Self::InvalidLabel => formatter.write_str(
                "issue label must match [a-z0-9][a-z0-9._-]* after ASCII lowercasing and fit 64 bytes",
            ),
            Self::InvalidAttribute { reason } => {
                write!(formatter, "issue attributes are invalid: {reason}")
            }
            Self::InvalidReference { reason } => {
                write!(formatter, "issue reference is invalid: {reason}")
            }
            Self::EmptyEdit => formatter.write_str("issue edit must replace at least one field"),
            Self::DuplicateIssue => {
                formatter.write_str("issue update rows must contain distinct issue identities")
            }
            Self::InvalidSearch { reason } => {
                write!(formatter, "issue search is invalid: {reason}")
            }
            Self::InvalidActivity { reason } => {
                write!(formatter, "issue activity is invalid: {reason}")
            }
            Self::Path(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for IssueModelError {}

impl From<PathError> for IssueModelError {
    fn from(error: PathError) -> Self {
        Self::Path(error)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub(super) struct IssueId(String);

impl IssueId {
    pub(super) fn generate() -> Self {
        Self(Uuid::now_v7().to_string())
    }

    pub(super) fn parse(authored: impl Into<String>) -> Result<Self, IssueModelError> {
        let authored = authored.into();
        let parsed = Uuid::parse_str(&authored).map_err(|_| IssueModelError::InvalidIdentity)?;
        if parsed.get_version_num() != 7 || parsed.to_string() != authored {
            return Err(IssueModelError::InvalidIdentity);
        }
        Ok(Self(authored))
    }

    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for IssueId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        Self::parse(String::deserialize(deserializer)?).map_err(de::Error::custom)
    }
}

macro_rules! normalized_text_type {
    ($name:ident, $field:literal, $maximum:expr, $trim:expr, $allow_lines:expr) => {
        #[derive(Debug, Clone, PartialEq, Eq, Serialize)]
        #[serde(transparent)]
        pub(super) struct $name(String);

        impl $name {
            pub(super) fn normalize(authored: impl Into<String>) -> Result<Self, IssueModelError> {
                normalize_text(authored.into(), $field, $maximum, $trim, $allow_lines).map(Self)
            }

            pub(super) fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
            where
                D: Deserializer<'de>,
            {
                let authored = String::deserialize(deserializer)?;
                let normalized = Self::normalize(authored.clone()).map_err(de::Error::custom)?;
                if normalized.as_str() != authored {
                    return Err(de::Error::custom(concat!($field, " is not normalized")));
                }
                Ok(normalized)
            }
        }
    };
}

normalized_text_type!(IssueTitle, "issue title", 512, true, false);
normalized_text_type!(IssueDetail, "issue detail", 16_384, false, true);
normalized_text_type!(IssueCommentBody, "issue comment body", 16_384, false, true);
normalized_text_type!(
    IssueTransitionReason,
    "issue transition reason",
    2_048,
    true,
    false
);

fn normalize_text(
    authored: String,
    field: &'static str,
    maximum: usize,
    trim: bool,
    allow_lines: bool,
) -> Result<String, IssueModelError> {
    let normalized_lines = if allow_lines {
        authored.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        authored
    };
    let normalized = if trim {
        normalized_lines.trim().to_owned()
    } else {
        normalized_lines
    };
    if normalized.trim().is_empty() {
        return Err(IssueModelError::EmptyContent { field });
    }
    if normalized.chars().any(|character| {
        character.is_control() && !(allow_lines && matches!(character, '\n' | '\t'))
    }) {
        return Err(IssueModelError::InvalidControl { field });
    }
    if normalized.len() > maximum {
        return Err(IssueModelError::ContentTooLong {
            field,
            maximum,
            observed: normalized.len(),
        });
    }
    Ok(normalized)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum IssuePriority {
    Low,
    Normal,
    High,
    Critical,
}

impl IssuePriority {
    pub(super) const ALL: [Self; 4] = [Self::Low, Self::Normal, Self::High, Self::Critical];

    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Normal => "normal",
            Self::High => "high",
            Self::Critical => "critical",
        }
    }
}

impl From<IssuePriorityInput> for IssuePriority {
    fn from(value: IssuePriorityInput) -> Self {
        match value {
            IssuePriorityInput::Low => Self::Low,
            IssuePriorityInput::Normal => Self::Normal,
            IssuePriorityInput::High => Self::High,
            IssuePriorityInput::Critical => Self::Critical,
        }
    }
}

impl From<IssuePriority> for IssuePriorityInput {
    fn from(value: IssuePriority) -> Self {
        match value {
            IssuePriority::Low => Self::Low,
            IssuePriority::Normal => Self::Normal,
            IssuePriority::High => Self::High,
            IssuePriority::Critical => Self::Critical,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum IssueState {
    Open,
    InProgress,
    Blocked,
    Resolved,
    Closed,
}

impl IssueState {
    pub(super) const ALL: [Self; 5] = [
        Self::Open,
        Self::InProgress,
        Self::Blocked,
        Self::Resolved,
        Self::Closed,
    ];

    pub(super) fn ensure_transition(self, to: Self) -> Result<(), IssueModelError> {
        let allowed = matches!(
            (self, to),
            (
                Self::Open,
                Self::InProgress | Self::Blocked | Self::Resolved | Self::Closed
            ) | (
                Self::InProgress,
                Self::Open | Self::Blocked | Self::Resolved | Self::Closed
            ) | (
                Self::Blocked,
                Self::Open | Self::InProgress | Self::Resolved | Self::Closed
            ) | (Self::Resolved, Self::Open | Self::Closed)
                | (Self::Closed, Self::Open)
        );
        if allowed {
            Ok(())
        } else {
            Err(IssueModelError::InvalidTransition { from: self, to })
        }
    }

    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::InProgress => "in_progress",
            Self::Blocked => "blocked",
            Self::Resolved => "resolved",
            Self::Closed => "closed",
        }
    }
}

impl fmt::Display for IssueState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl From<IssueStateInput> for IssueState {
    fn from(value: IssueStateInput) -> Self {
        match value {
            IssueStateInput::Open => Self::Open,
            IssueStateInput::InProgress => Self::InProgress,
            IssueStateInput::Blocked => Self::Blocked,
            IssueStateInput::Resolved => Self::Resolved,
            IssueStateInput::Closed => Self::Closed,
        }
    }
}

impl From<IssueState> for IssueStateInput {
    fn from(value: IssueState) -> Self {
        match value {
            IssueState::Open => Self::Open,
            IssueState::InProgress => Self::InProgress,
            IssueState::Blocked => Self::Blocked,
            IssueState::Resolved => Self::Resolved,
            IssueState::Closed => Self::Closed,
        }
    }
}

macro_rules! bounded_issue_number {
    ($name:ident, $minimum:expr, $invalid:ident, $exhausted:ident) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
        #[serde(transparent)]
        pub(super) struct $name(u64);

        impl $name {
            pub(super) fn new(value: u64) -> Result<Self, IssueModelError> {
                if !($minimum..=MAX_SIGNED_STORAGE_VALUE).contains(&value) {
                    Err(IssueModelError::$invalid)
                } else {
                    Ok(Self(value))
                }
            }

            pub(super) fn get(self) -> u64 {
                self.0
            }

            pub(super) fn advance(self) -> Result<Self, IssueModelError> {
                self.0
                    .checked_add(1)
                    .filter(|value| *value <= MAX_SIGNED_STORAGE_VALUE)
                    .map(Self)
                    .ok_or(IssueModelError::$exhausted)
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
            where
                D: Deserializer<'de>,
            {
                Self::new(u64::deserialize(deserializer)?).map_err(de::Error::custom)
            }
        }
    };
}

bounded_issue_number!(IssueCursor, 0, InvalidCursor, CursorExhausted);
bounded_issue_number!(IssueRevision, 1, InvalidRevision, RevisionExhausted);
bounded_issue_number!(
    IssueCommentCount,
    0,
    InvalidCommentCount,
    CommentCountExhausted
);
bounded_issue_number!(IssueSequence, 1, InvalidSequence, SequenceExhausted);
bounded_issue_number!(IssueTotalCount, 0, InvalidTotalCount, TotalCountExhausted);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct IssueContent {
    title: IssueTitle,
    detail: IssueDetail,
    priority: IssuePriority,
}

impl IssueContent {
    pub(super) const fn new(
        title: IssueTitle,
        detail: IssueDetail,
        priority: IssuePriority,
    ) -> Self {
        Self {
            title,
            detail,
            priority,
        }
    }
    pub(super) const fn title(&self) -> &IssueTitle {
        &self.title
    }
    pub(super) const fn detail(&self) -> &IssueDetail {
        &self.detail
    }
    pub(super) const fn priority(&self) -> IssuePriority {
        self.priority
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum IssueOperation {
    Create,
    Edit,
    Comment,
    Transition,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum IssueHistoryOperation {
    Created {
        content: IssueContent,
    },
    Edited {
        content: IssueContent,
    },
    Commented {
        body: IssueCommentBody,
    },
    StateChanged {
        from: IssueState,
        to: IssueState,
        reason: IssueTransitionReason,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct IssueCreateCommand {
    path: HierarchyPath,
    expected_cursor: IssueCursor,
    content: IssueContent,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct IssueEditCommand {
    path: HierarchyPath,
    issue_id: IssueId,
    expected_cursor: IssueCursor,
    expected_revision: IssueRevision,
    content: IssueContent,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct IssueCommentCommand {
    path: HierarchyPath,
    issue_id: IssueId,
    expected_cursor: IssueCursor,
    expected_revision: IssueRevision,
    body: IssueCommentBody,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct IssueTransitionCommand {
    path: HierarchyPath,
    issue_id: IssueId,
    expected_cursor: IssueCursor,
    expected_revision: IssueRevision,
    state: IssueState,
    reason: IssueTransitionReason,
}

impl IssueCreateCommand {
    pub(super) const fn path(&self) -> &HierarchyPath {
        &self.path
    }
    pub(super) const fn expected_cursor(&self) -> IssueCursor {
        self.expected_cursor
    }
    pub(super) const fn content(&self) -> &IssueContent {
        &self.content
    }
}
impl IssueEditCommand {
    pub(super) const fn path(&self) -> &HierarchyPath {
        &self.path
    }
    pub(super) const fn issue_id(&self) -> &IssueId {
        &self.issue_id
    }
    pub(super) const fn expected_cursor(&self) -> IssueCursor {
        self.expected_cursor
    }
    pub(super) const fn expected_revision(&self) -> IssueRevision {
        self.expected_revision
    }
    pub(super) fn ensure_not_noop(&self, current: &IssueContent) -> Result<(), IssueModelError> {
        if self.content == *current {
            Err(IssueModelError::NoOpEdit)
        } else {
            Ok(())
        }
    }
    pub(super) const fn content(&self) -> &IssueContent {
        &self.content
    }
}

impl IssueCommentCommand {
    pub(super) const fn path(&self) -> &HierarchyPath {
        &self.path
    }
    pub(super) const fn issue_id(&self) -> &IssueId {
        &self.issue_id
    }
    pub(super) const fn expected_cursor(&self) -> IssueCursor {
        self.expected_cursor
    }
    pub(super) const fn expected_revision(&self) -> IssueRevision {
        self.expected_revision
    }
    pub(super) const fn body(&self) -> &IssueCommentBody {
        &self.body
    }
}

impl IssueTransitionCommand {
    pub(super) const fn path(&self) -> &HierarchyPath {
        &self.path
    }
    pub(super) const fn issue_id(&self) -> &IssueId {
        &self.issue_id
    }
    pub(super) const fn expected_cursor(&self) -> IssueCursor {
        self.expected_cursor
    }
    pub(super) const fn expected_revision(&self) -> IssueRevision {
        self.expected_revision
    }
    pub(super) const fn state(&self) -> IssueState {
        self.state
    }
    pub(super) const fn reason(&self) -> &IssueTransitionReason {
        &self.reason
    }
    pub(super) fn ensure_transition_from(&self, from: IssueState) -> Result<(), IssueModelError> {
        from.ensure_transition(self.state)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum IssueMutationCommand {
    Create(IssueCreateCommand),
    Edit(IssueEditCommand),
    Comment(IssueCommentCommand),
    Transition(IssueTransitionCommand),
}

impl IssueMutationCommand {
    pub(super) const fn operation(&self) -> IssueOperation {
        match self {
            Self::Create(_) => IssueOperation::Create,
            Self::Edit(_) => IssueOperation::Edit,
            Self::Comment(_) => IssueOperation::Comment,
            Self::Transition(_) => IssueOperation::Transition,
        }
    }

    pub(super) const fn path(&self) -> &HierarchyPath {
        match self {
            Self::Create(command) => command.path(),
            Self::Edit(command) => command.path(),
            Self::Comment(command) => command.path(),
            Self::Transition(command) => command.path(),
        }
    }

    pub(super) const fn expected_cursor(&self) -> IssueCursor {
        match self {
            Self::Create(command) => command.expected_cursor(),
            Self::Edit(command) => command.expected_cursor(),
            Self::Comment(command) => command.expected_cursor(),
            Self::Transition(command) => command.expected_cursor(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub(super) struct IssueRequestKey(String);

impl IssueRequestKey {
    pub(super) fn for_command(command: &IssueMutationCommand) -> Self {
        let mut material = RequestKeyMaterial::new();
        material.field("contract", b"surgeist.issue.request.v1");
        match command {
            IssueMutationCommand::Create(value) => {
                material.field("operation", b"create");
                material.common(&value.path, value.expected_cursor);
                material.content(&value.content);
            }
            IssueMutationCommand::Edit(value) => {
                material.field("operation", b"edit");
                material.common(&value.path, value.expected_cursor);
                material.field("issue_id", value.issue_id.as_str().as_bytes());
                material.number("revision", value.expected_revision.get());
                material.content(&value.content);
            }
            IssueMutationCommand::Comment(value) => {
                material.field("operation", b"comment");
                material.common(&value.path, value.expected_cursor);
                material.field("issue_id", value.issue_id.as_str().as_bytes());
                material.number("revision", value.expected_revision.get());
                material.field("body", value.body.as_str().as_bytes());
            }
            IssueMutationCommand::Transition(value) => {
                material.field("operation", b"transition");
                material.common(&value.path, value.expected_cursor);
                material.field("issue_id", value.issue_id.as_str().as_bytes());
                material.number("revision", value.expected_revision.get());
                material.field("state", value.state.as_str().as_bytes());
                material.field("reason", value.reason.as_str().as_bytes());
            }
        }
        Self(sha256::digest_hex(&material.0))
    }

    pub(super) fn for_create_request(canonical_request_json: &str) -> Self {
        let mut material = RequestKeyMaterial::new();
        material.field("contract", b"surgeist.issue.create.v2");
        material.field("operation", b"create");
        material.field("request", canonical_request_json.as_bytes());
        Self(sha256::digest_hex(&material.0))
    }

    pub(super) fn for_update_request(canonical_request_json: &str) -> Self {
        let mut material = RequestKeyMaterial::new();
        material.field("contract", b"surgeist.issue.update.v2");
        material.field("operation", b"update");
        material.field("request", canonical_request_json.as_bytes());
        Self(sha256::digest_hex(&material.0))
    }

    pub(super) fn parse(authored: impl Into<String>) -> Result<Self, IssueModelError> {
        let authored = authored.into();
        let Some(hex) = authored.strip_prefix("sha256:") else {
            return Err(IssueModelError::InvalidRequestKey);
        };
        if hex.len() != 64
            || !hex
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return Err(IssueModelError::InvalidRequestKey);
        }
        Ok(Self(authored))
    }
    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for IssueRequestKey {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        Self::parse(String::deserialize(deserializer)?).map_err(de::Error::custom)
    }
}

struct RequestKeyMaterial(Vec<u8>);
impl RequestKeyMaterial {
    fn new() -> Self {
        Self(Vec::new())
    }
    fn field(&mut self, name: &str, value: &[u8]) {
        self.0.extend_from_slice(&(name.len() as u64).to_be_bytes());
        self.0.extend_from_slice(name.as_bytes());
        self.0
            .extend_from_slice(&(value.len() as u64).to_be_bytes());
        self.0.extend_from_slice(value);
    }
    fn number(&mut self, name: &str, value: u64) {
        self.field(name, &value.to_be_bytes());
    }
    fn common(&mut self, path: &HierarchyPath, cursor: IssueCursor) {
        self.field("path", path.to_string().as_bytes());
        self.number("cursor", cursor.get());
    }
    fn content(&mut self, content: &IssueContent) {
        self.field("title", content.title().as_str().as_bytes());
        self.field("detail", content.detail().as_str().as_bytes());
        self.field("priority", content.priority().as_str().as_bytes());
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NormalizedIssueMutation {
    request_key: IssueRequestKey,
    command: IssueMutationCommand,
}
impl NormalizedIssueMutation {
    pub(super) const fn request_key(&self) -> &IssueRequestKey {
        &self.request_key
    }
    pub(super) const fn command(&self) -> &IssueMutationCommand {
        &self.command
    }

    pub(super) fn into_parts(self) -> (IssueRequestKey, IssueMutationCommand) {
        (self.request_key, self.command)
    }
}

impl TryFrom<CoordinatorIssueRequest> for NormalizedIssueMutation {
    type Error = IssueModelError;
    fn try_from(request: CoordinatorIssueRequest) -> Result<Self, Self::Error> {
        let command = match request.command {
            CoordinatorIssueCommandInput::Create {
                path,
                expected_issue_cursor,
                title,
                detail,
                priority,
            } => IssueMutationCommand::Create(IssueCreateCommand {
                path: HierarchyPath::parse(&path)?,
                expected_cursor: IssueCursor::new(expected_issue_cursor)?,
                content: IssueContent::new(
                    IssueTitle::normalize(title)?,
                    IssueDetail::normalize(detail)?,
                    priority.into(),
                ),
            }),
            CoordinatorIssueCommandInput::Edit {
                path,
                issue_id,
                expected_issue_cursor,
                expected_revision,
                title,
                detail,
                priority,
            } => IssueMutationCommand::Edit(IssueEditCommand {
                path: HierarchyPath::parse(&path)?,
                issue_id: IssueId::parse(issue_id)?,
                expected_cursor: IssueCursor::new(expected_issue_cursor)?,
                expected_revision: IssueRevision::new(expected_revision)?,
                content: IssueContent::new(
                    IssueTitle::normalize(title)?,
                    IssueDetail::normalize(detail)?,
                    priority.into(),
                ),
            }),
            CoordinatorIssueCommandInput::Comment {
                path,
                issue_id,
                expected_issue_cursor,
                expected_revision,
                body,
            } => IssueMutationCommand::Comment(IssueCommentCommand {
                path: HierarchyPath::parse(&path)?,
                issue_id: IssueId::parse(issue_id)?,
                expected_cursor: IssueCursor::new(expected_issue_cursor)?,
                expected_revision: IssueRevision::new(expected_revision)?,
                body: IssueCommentBody::normalize(body)?,
            }),
            CoordinatorIssueCommandInput::Transition {
                path,
                issue_id,
                expected_issue_cursor,
                expected_revision,
                state,
                reason,
            } => IssueMutationCommand::Transition(IssueTransitionCommand {
                path: HierarchyPath::parse(&path)?,
                issue_id: IssueId::parse(issue_id)?,
                expected_cursor: IssueCursor::new(expected_issue_cursor)?,
                expected_revision: IssueRevision::new(expected_revision)?,
                state: state.into(),
                reason: IssueTransitionReason::normalize(reason)?,
            }),
        };
        Ok(Self {
            request_key: IssueRequestKey::for_command(&command),
            command,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct IssuePageLimit(u16);
impl IssuePageLimit {
    pub(super) fn new(value: u16) -> Result<Self, IssueModelError> {
        if (1..=128).contains(&value) {
            Ok(Self(value))
        } else {
            Err(IssueModelError::InvalidPageLimit)
        }
    }
    pub(super) const fn get(self) -> u16 {
        self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum NormalizedIssueReadQuery {
    List {
        include_descendants: bool,
        states: Option<BTreeSet<IssueState>>,
        priorities: Option<BTreeSet<IssuePriority>>,
        after: Option<IssueId>,
        limit: IssuePageLimit,
        issue_cursor: Option<IssueCursor>,
    },
    Detail {
        issue_id: IssueId,
        history_after_revision: Option<IssueRevision>,
        limit: IssuePageLimit,
        issue_cursor: Option<IssueCursor>,
    },
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NormalizedIssueRead {
    path: HierarchyPath,
    query: NormalizedIssueReadQuery,
    format: ReadFormat,
}

impl TryFrom<IssueReadRequest> for NormalizedIssueRead {
    type Error = IssueModelError;
    fn try_from(request: IssueReadRequest) -> Result<Self, Self::Error> {
        let path = HierarchyPath::parse(&request.path)?;
        let query = match request.query {
            IssueReadQueryInput::List {
                include_descendants,
                states,
                priorities,
                after,
                limit,
                issue_cursor,
            } => {
                if after.is_some() && issue_cursor.is_none() {
                    return Err(IssueModelError::ContinuationRequiresCursor { field: "after" });
                }
                NormalizedIssueReadQuery::List {
                    include_descendants,
                    states: normalize_filter(states, "states")?
                        .map(|values| values.into_iter().map(Into::into).collect()),
                    priorities: normalize_filter(priorities, "priorities")?
                        .map(|values| values.into_iter().map(Into::into).collect()),
                    after: after.map(IssueId::parse).transpose()?,
                    limit: IssuePageLimit::new(limit)?,
                    issue_cursor: issue_cursor.map(IssueCursor::new).transpose()?,
                }
            }
            IssueReadQueryInput::Detail {
                issue_id,
                history_after_revision,
                limit,
                issue_cursor,
            } => {
                if history_after_revision.is_some() && issue_cursor.is_none() {
                    return Err(IssueModelError::ContinuationRequiresCursor {
                        field: "history_after_revision",
                    });
                }
                NormalizedIssueReadQuery::Detail {
                    issue_id: IssueId::parse(issue_id)?,
                    history_after_revision: history_after_revision
                        .map(IssueRevision::new)
                        .transpose()?,
                    limit: IssuePageLimit::new(limit)?,
                    issue_cursor: issue_cursor.map(IssueCursor::new).transpose()?,
                }
            }
        };
        Ok(Self {
            path,
            query,
            format: request.format.unwrap_or_default(),
        })
    }
}

impl NormalizedIssueRead {
    pub(super) fn into_parts(self) -> (HierarchyPath, NormalizedIssueReadQuery, ReadFormat) {
        (self.path, self.query, self.format)
    }
}

fn normalize_filter<T: Ord>(
    values: Option<Vec<T>>,
    field: &'static str,
) -> Result<Option<BTreeSet<T>>, IssueModelError> {
    let Some(values) = values else {
        return Ok(None);
    };
    if values.is_empty() {
        return Err(IssueModelError::EmptyFilter { field });
    }
    let original_len = values.len();
    let normalized = values.into_iter().collect::<BTreeSet<_>>();
    if normalized.len() != original_len {
        return Err(IssueModelError::DuplicateFilter { field });
    }
    Ok(Some(normalized))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct IssueMutationReceipt {
    issue_id: IssueId,
    path: HierarchyPath,
    operation: IssueOperation,
    revision: IssueRevision,
    issue_cursor: IssueCursor,
    state: IssueState,
    priority: IssuePriority,
}

impl IssueMutationReceipt {
    pub(super) const fn new(
        issue_id: IssueId,
        path: HierarchyPath,
        operation: IssueOperation,
        revision: IssueRevision,
        issue_cursor: IssueCursor,
        state: IssueState,
        priority: IssuePriority,
    ) -> Self {
        Self {
            issue_id,
            path,
            operation,
            revision,
            issue_cursor,
            state,
            priority,
        }
    }

    pub(super) const fn issue_id(&self) -> &IssueId {
        &self.issue_id
    }

    pub(super) const fn path(&self) -> &HierarchyPath {
        &self.path
    }

    pub(super) const fn operation(&self) -> IssueOperation {
        self.operation
    }

    pub(super) const fn revision(&self) -> IssueRevision {
        self.revision
    }

    pub(super) const fn issue_cursor(&self) -> IssueCursor {
        self.issue_cursor
    }

    pub(super) const fn state(&self) -> IssueState {
        self.state
    }

    pub(super) const fn priority(&self) -> IssuePriority {
        self.priority
    }
}

impl From<IssueMutationReceipt> for IssueMutationResult {
    fn from(value: IssueMutationReceipt) -> Self {
        Self {
            issue_id: value.issue_id.as_str().to_owned(),
            path: value.path.to_string(),
            operation: match value.operation {
                IssueOperation::Create => IssueMutationOperationView::Created,
                IssueOperation::Edit => IssueMutationOperationView::Edited,
                IssueOperation::Comment => IssueMutationOperationView::Commented,
                IssueOperation::Transition => IssueMutationOperationView::Transitioned,
            },
            revision: value.revision.get(),
            issue_cursor: value.issue_cursor.get(),
            state: value.state.into(),
            priority: value.priority.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct IssueSummary {
    issue_id: IssueId,
    path: HierarchyPath,
    title: IssueTitle,
    priority: IssuePriority,
    state: IssueState,
    revision: IssueRevision,
    created_role_sequence: IssueSequence,
    updated_role_sequence: IssueSequence,
    comment_count: IssueCommentCount,
}

impl From<IssueSummary> for IssueSummaryView {
    fn from(value: IssueSummary) -> Self {
        Self {
            issue_id: value.issue_id.as_str().to_owned(),
            path: value.path.to_string(),
            title: value.title.as_str().to_owned(),
            priority: value.priority.into(),
            state: value.state.into(),
            revision: value.revision.get(),
            created_role_sequence: value.created_role_sequence.get(),
            updated_role_sequence: value.updated_role_sequence.get(),
            comment_count: value.comment_count.get(),
        }
    }
}

impl IssueSummary {
    #[expect(
        clippy::too_many_arguments,
        reason = "the constructor preserves the complete persisted issue summary contract"
    )]
    pub(super) const fn new(
        issue_id: IssueId,
        path: HierarchyPath,
        title: IssueTitle,
        priority: IssuePriority,
        state: IssueState,
        revision: IssueRevision,
        created_role_sequence: IssueSequence,
        updated_role_sequence: IssueSequence,
        comment_count: IssueCommentCount,
    ) -> Self {
        Self {
            issue_id,
            path,
            title,
            priority,
            state,
            revision,
            created_role_sequence,
            updated_role_sequence,
            comment_count,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct IssueHistoryEntry {
    issue_id: IssueId,
    revision: IssueRevision,
    actor_workspace: WorkspaceProvenanceKey,
    role_event_sequence: IssueSequence,
    workspace_sequence: IssueSequence,
    operation: IssueHistoryOperation,
    resulting_priority: IssuePriority,
    resulting_state: IssueState,
}

impl From<IssueHistoryEntry> for IssueHistoryEntryView {
    fn from(value: IssueHistoryEntry) -> Self {
        let event = match value.operation {
            IssueHistoryOperation::Created { content } => IssueHistoryEventView::Created {
                title: content.title().as_str().to_owned(),
                detail: content.detail().as_str().to_owned(),
                priority: content.priority().into(),
            },
            IssueHistoryOperation::Edited { content } => IssueHistoryEventView::Edited {
                title: content.title().as_str().to_owned(),
                detail: content.detail().as_str().to_owned(),
                priority: content.priority().into(),
            },
            IssueHistoryOperation::Commented { body } => IssueHistoryEventView::Commented {
                body: body.as_str().to_owned(),
            },
            IssueHistoryOperation::StateChanged { from, to, reason } => {
                IssueHistoryEventView::StateChanged {
                    from: from.into(),
                    to: to.into(),
                    reason: reason.as_str().to_owned(),
                }
            }
        };
        Self {
            issue_id: value.issue_id.as_str().to_owned(),
            revision: value.revision.get(),
            actor_workspace: value.actor_workspace,
            role_event_sequence: value.role_event_sequence.get(),
            workspace_sequence: value.workspace_sequence.get(),
            event,
            resulting_priority: value.resulting_priority.into(),
            resulting_state: value.resulting_state.into(),
        }
    }
}

impl IssueHistoryEntry {
    #[expect(
        clippy::too_many_arguments,
        reason = "the constructor preserves the complete immutable issue history contract"
    )]
    pub(super) const fn new(
        issue_id: IssueId,
        revision: IssueRevision,
        actor_workspace: WorkspaceProvenanceKey,
        role_event_sequence: IssueSequence,
        workspace_sequence: IssueSequence,
        operation: IssueHistoryOperation,
        resulting_priority: IssuePriority,
        resulting_state: IssueState,
    ) -> Self {
        Self {
            issue_id,
            revision,
            actor_workspace,
            role_event_sequence,
            workspace_sequence,
            operation,
            resulting_priority,
            resulting_state,
        }
    }

    pub(super) const fn revision(&self) -> IssueRevision {
        self.revision
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum IssueReadPage {
    List {
        items: Vec<IssueSummary>,
        total: IssueTotalCount,
        next_issue_id: Option<IssueId>,
    },
    Detail {
        issue: IssueSummary,
        detail: IssueDetail,
        history: Vec<IssueHistoryEntry>,
        next_history_revision: Option<IssueRevision>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct IssueReadPageResult {
    path: HierarchyPath,
    issue_cursor: IssueCursor,
    page: IssueReadPage,
}

impl IssueReadPageResult {
    pub(super) const fn new(
        path: HierarchyPath,
        issue_cursor: IssueCursor,
        page: IssueReadPage,
    ) -> Self {
        Self {
            path,
            issue_cursor,
            page,
        }
    }
}

impl From<IssueReadPageResult> for IssueReadResult {
    fn from(value: IssueReadPageResult) -> Self {
        let result = match value.page {
            IssueReadPage::List {
                items,
                total,
                next_issue_id,
            } => IssueReadView::List {
                items: items.into_iter().map(Into::into).collect(),
                total: total.get(),
                next_issue_id: next_issue_id.map(|issue_id| issue_id.as_str().to_owned()),
            },
            IssueReadPage::Detail {
                issue,
                detail,
                history,
                next_history_revision,
            } => IssueReadView::Detail {
                issue: IssueDetailView {
                    summary: issue.into(),
                    detail: detail.as_str().to_owned(),
                },
                history: history.into_iter().map(Into::into).collect(),
                next_history_revision: next_history_revision.map(IssueRevision::get),
            },
        };
        Self {
            path: value.path.to_string(),
            issue_cursor: value.issue_cursor.get(),
            result,
        }
    }
}

// P09 final issue contracts are introduced alongside the legacy persistence
// model. Later C02 tasks cut storage and routing over to these phase-specific
// types; keeping the boundary additive here prevents a half-routed protocol.
use super::role::issue_contract::{
    IssueActivityEventView, IssueActivityView, IssueAttributePredicateInput, IssueCreateRequest,
    IssueCreateRowInput, IssueLabelInput, IssueLabelView, IssueMutationItemView,
    IssueReadRequest as FinalIssueReadRequest, IssueReferenceInput, IssueSearchRequest,
    IssueSearchSortInput, IssueUpdateActionInput, IssueUpdateRequest, IssueUpdateRowInput,
    IssueView,
};

normalized_text_type!(IssueBody, "issue body", 16_384, false, true);
normalized_text_type!(IssueSearchLiteral, "issue search query", 2_048, true, false);

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub(super) struct IssueLabel(String);

impl IssueLabel {
    fn normalize(authored: String) -> Result<Self, IssueModelError> {
        let normalized = authored.to_ascii_lowercase();
        let mut bytes = normalized.bytes();
        let valid_first = bytes
            .next()
            .is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit());
        if !valid_first
            || normalized.len() > 64
            || !bytes.all(|byte| {
                byte.is_ascii_lowercase()
                    || byte.is_ascii_digit()
                    || matches!(byte, b'.' | b'_' | b'-')
            })
        {
            return Err(IssueModelError::InvalidLabel);
        }
        Ok(Self(normalized))
    }

    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(transparent)]
pub(super) struct IssueLabels(Vec<IssueLabel>);

impl IssueLabels {
    fn normalize(authored: Vec<IssueLabelInput>) -> Result<Self, IssueModelError> {
        if authored.len() > 16 {
            return Err(IssueModelError::CollectionTooLarge {
                field: "issue labels",
                maximum: 16,
                observed: authored.len(),
            });
        }
        let normalized = authored
            .into_iter()
            .map(|label| IssueLabel::normalize(label.0))
            .collect::<Result<BTreeSet<_>, _>>()?;
        Ok(Self(normalized.into_iter().collect()))
    }

    pub(super) fn as_strings(&self) -> Vec<&str> {
        self.0.iter().map(IssueLabel::as_str).collect()
    }

    pub(super) fn to_views(&self) -> Vec<IssueLabelView> {
        self.0
            .iter()
            .map(|label| IssueLabelView(label.as_str().to_owned()))
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(transparent)]
pub(super) struct IssueAttributes(BTreeMap<String, Value>);

impl IssueAttributes {
    fn normalize(authored: BTreeMap<String, Value>) -> Result<Self, IssueModelError> {
        let mut nodes = 1_usize;
        let normalized = authored
            .into_iter()
            .map(|(key, value)| {
                validate_attribute_key(&key)?;
                Ok((key, normalize_attribute_value(value, 2, &mut nodes)?))
            })
            .collect::<Result<BTreeMap<_, _>, IssueModelError>>()?;
        let this = Self(normalized);
        let observed = this.canonical_json().len();
        if observed > 16_384 {
            return Err(IssueModelError::ContentTooLong {
                field: "issue attributes",
                maximum: 16_384,
                observed,
            });
        }
        Ok(this)
    }

    pub(super) fn canonical_json(&self) -> String {
        serde_json::to_string(&self.0).expect("normalized JSON object is serializable")
    }

    fn to_map(&self) -> BTreeMap<String, Value> {
        self.0.clone()
    }

    pub(super) const fn as_map(&self) -> &BTreeMap<String, Value> {
        &self.0
    }
}

fn validate_attribute_key(key: &str) -> Result<(), IssueModelError> {
    if key.is_empty() {
        return Err(IssueModelError::InvalidAttribute {
            reason: "key is empty",
        });
    }
    if key.len() > 128 {
        return Err(IssueModelError::InvalidAttribute {
            reason: "key exceeds 128 UTF-8 bytes",
        });
    }
    if key.chars().any(char::is_control) {
        return Err(IssueModelError::InvalidAttribute {
            reason: "key contains a control character",
        });
    }
    Ok(())
}

fn normalize_attribute_value(
    value: Value,
    depth: usize,
    nodes: &mut usize,
) -> Result<Value, IssueModelError> {
    if depth > 8 {
        return Err(IssueModelError::InvalidAttribute {
            reason: "depth exceeds eight",
        });
    }
    *nodes = nodes
        .checked_add(1)
        .ok_or(IssueModelError::InvalidAttribute {
            reason: "node count overflowed",
        })?;
    if *nodes > 256 {
        return Err(IssueModelError::InvalidAttribute {
            reason: "node count exceeds 256",
        });
    }
    match value {
        Value::Array(values) => Ok(Value::Array(
            values
                .into_iter()
                .map(|value| normalize_attribute_value(value, depth + 1, nodes))
                .collect::<Result<_, _>>()?,
        )),
        Value::Object(values) => Ok(Value::Object(
            values
                .into_iter()
                .map(|(key, value)| {
                    validate_attribute_key(&key)?;
                    Ok((key, normalize_attribute_value(value, depth + 1, nodes)?))
                })
                .collect::<Result<_, IssueModelError>>()?,
        )),
        scalar => Ok(scalar),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum IssueReference {
    File {
        path: String,
        line_start: Option<u64>,
        line_end: Option<u64>,
    },
    Commit {
        object_id: String,
    },
    Issue {
        issue_id: IssueId,
    },
    Hierarchy {
        path: String,
    },
    Url {
        value: String,
    },
}

impl TryFrom<IssueReferenceInput> for IssueReference {
    type Error = IssueModelError;

    fn try_from(input: IssueReferenceInput) -> Result<Self, Self::Error> {
        Ok(match input {
            IssueReferenceInput::File {
                path,
                line_start,
                line_end,
            } => {
                let path = RepositoryRelativePath::normalize(path).map_err(|_| {
                    IssueModelError::InvalidReference {
                        reason: "file path is not canonical repository-relative UTF-8",
                    }
                })?;
                if line_end.is_some() && line_start.is_none() {
                    return Err(IssueModelError::InvalidReference {
                        reason: "file line_end requires line_start",
                    });
                }
                if line_start.is_some_and(|value| value == 0 || value > MAX_SIGNED_STORAGE_VALUE)
                    || line_end.is_some_and(|value| value == 0 || value > MAX_SIGNED_STORAGE_VALUE)
                    || matches!((line_start, line_end), (Some(start), Some(end)) if start > end)
                {
                    return Err(IssueModelError::InvalidReference {
                        reason: "file line range must be positive, ordered, and i64-safe",
                    });
                }
                Self::File {
                    path: path.as_str().to_owned(),
                    line_start,
                    line_end,
                }
            }
            IssueReferenceInput::Commit { object_id } => Self::Commit {
                object_id: GitObjectId::parse(object_id)
                    .map_err(|_| IssueModelError::InvalidReference {
                        reason: "commit object_id is not canonical lowercase hexadecimal",
                    })?
                    .as_str()
                    .to_owned(),
            },
            IssueReferenceInput::Issue { issue_id } => Self::Issue {
                issue_id: IssueId::parse(issue_id)?,
            },
            IssueReferenceInput::Hierarchy { path } => Self::Hierarchy {
                path: HierarchyPath::parse(&path)?.to_string(),
            },
            IssueReferenceInput::Url { value } => {
                if value.len() > 2_048
                    || !value.starts_with("https://")
                    || value.len() == "https://".len()
                    || value
                        .chars()
                        .any(|character| character.is_control() || character.is_whitespace())
                    || !value.chars().flat_map(char::to_lowercase).eq(value.chars())
                {
                    return Err(IssueModelError::InvalidReference {
                        reason: "URL must be a control-free lowercase https:// value within 2,048 bytes",
                    });
                }
                Self::Url { value }
            }
        })
    }
}

impl From<&IssueReference> for IssueReferenceInput {
    fn from(reference: &IssueReference) -> Self {
        match reference {
            IssueReference::File {
                path,
                line_start,
                line_end,
            } => Self::File {
                path: path.clone(),
                line_start: *line_start,
                line_end: *line_end,
            },
            IssueReference::Commit { object_id } => Self::Commit {
                object_id: object_id.clone(),
            },
            IssueReference::Issue { issue_id } => Self::Issue {
                issue_id: issue_id.as_str().to_owned(),
            },
            IssueReference::Hierarchy { path } => Self::Hierarchy { path: path.clone() },
            IssueReference::Url { value } => Self::Url {
                value: value.clone(),
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(transparent)]
pub(super) struct IssueReferences(Vec<IssueReference>);

impl IssueReferences {
    fn normalize(authored: Vec<IssueReferenceInput>) -> Result<Self, IssueModelError> {
        if authored.len() > 32 {
            return Err(IssueModelError::CollectionTooLarge {
                field: "issue references",
                maximum: 32,
                observed: authored.len(),
            });
        }
        Ok(Self(
            authored
                .into_iter()
                .map(IssueReference::try_from)
                .collect::<Result<BTreeSet<_>, _>>()?
                .into_iter()
                .collect(),
        ))
    }

    pub(super) fn len(&self) -> usize {
        self.0.len()
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = &IssueReference> {
        self.0.iter()
    }

    pub(super) fn canonical_json(&self) -> String {
        serde_json::to_string(&self.0).expect("normalized issue references are serializable")
    }

    fn to_inputs(&self) -> Vec<IssueReferenceInput> {
        self.0.iter().map(Into::into).collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct FinalIssueContent {
    title: IssueTitle,
    body: IssueBody,
    priority: IssuePriority,
    labels: IssueLabels,
    attributes: IssueAttributes,
    references: IssueReferences,
}

impl FinalIssueContent {
    fn normalize(row: IssueCreateRowInput) -> Result<(HierarchyPath, Self), IssueModelError> {
        Ok((
            HierarchyPath::parse(&row.path)?,
            Self {
                title: IssueTitle::normalize(row.title)?,
                body: IssueBody::normalize(row.body)?,
                priority: row.priority.into(),
                labels: IssueLabels::normalize(row.labels)?,
                attributes: IssueAttributes::normalize(row.attributes)?,
                references: IssueReferences::normalize(row.references)?,
            },
        ))
    }

    pub(super) const fn title(&self) -> &IssueTitle {
        &self.title
    }
    pub(super) const fn body(&self) -> &IssueBody {
        &self.body
    }
    pub(super) const fn priority(&self) -> IssuePriority {
        self.priority
    }
    pub(super) const fn labels(&self) -> &IssueLabels {
        &self.labels
    }
    pub(super) const fn attributes(&self) -> &IssueAttributes {
        &self.attributes
    }
    pub(super) const fn references(&self) -> &IssueReferences {
        &self.references
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct NormalizedIssueCreateRow {
    path: HierarchyPath,
    content: FinalIssueContent,
}

impl NormalizedIssueCreateRow {
    pub(super) const fn path(&self) -> &HierarchyPath {
        &self.path
    }
    pub(super) const fn content(&self) -> &FinalIssueContent {
        &self.content
    }

    pub(super) fn provision(
        &self,
        issue_id: IssueId,
    ) -> Result<IssueProvisionalMutation, IssueModelError> {
        let current = IssueCurrent {
            issue_id,
            path: self.path.clone(),
            content: self.content.clone(),
            state: IssueState::Open,
            revision: IssueRevision::new(1)?,
            comment_count: IssueCommentCount::new(0)?,
        };
        let event = IssuePersistedEvent::created(&current);
        Ok(IssueProvisionalMutation {
            current,
            events: vec![event],
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct NormalizedIssueCreate {
    expected_cursor: IssueCursor,
    rows: Vec<NormalizedIssueCreateRow>,
}

impl TryFrom<IssueCreateRequest> for NormalizedIssueCreate {
    type Error = IssueModelError;

    fn try_from(request: IssueCreateRequest) -> Result<Self, Self::Error> {
        if !(1..=512).contains(&request.rows.len()) {
            return Err(IssueModelError::CollectionTooLarge {
                field: "issue create rows",
                maximum: 512,
                observed: request.rows.len(),
            });
        }
        Ok(Self {
            expected_cursor: IssueCursor::new(request.expected_issue_cursor)?,
            rows: request
                .rows
                .into_iter()
                .map(|row| {
                    let (path, content) = FinalIssueContent::normalize(row)?;
                    Ok(NormalizedIssueCreateRow { path, content })
                })
                .collect::<Result<_, IssueModelError>>()?,
        })
    }
}

impl NormalizedIssueCreate {
    pub(super) const fn expected_cursor(&self) -> IssueCursor {
        self.expected_cursor
    }
    pub(super) fn rows(&self) -> &[NormalizedIssueCreateRow] {
        &self.rows
    }

    pub(super) fn canonical_json(&self) -> String {
        #[derive(Serialize)]
        struct CanonicalRequest<'a> {
            expected_issue_cursor: u64,
            rows: Vec<CanonicalRow<'a>>,
        }

        #[derive(Serialize)]
        struct CanonicalRow<'a> {
            path: String,
            title: &'a str,
            body: &'a str,
            priority: IssuePriority,
            labels: Vec<&'a str>,
            attributes: &'a BTreeMap<String, Value>,
            references: Vec<IssueReferenceInput>,
        }

        let request = CanonicalRequest {
            expected_issue_cursor: self.expected_cursor.get(),
            rows: self
                .rows
                .iter()
                .map(|row| CanonicalRow {
                    path: row.path.to_string(),
                    title: row.content.title.as_str(),
                    body: row.content.body.as_str(),
                    priority: row.content.priority,
                    labels: row.content.labels.as_strings(),
                    attributes: row.content.attributes.as_map(),
                    references: row.content.references.to_inputs(),
                })
                .collect(),
        };
        serde_json::to_string(&request).expect("normalized issue create request is serializable")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct IssueEditPatch {
    title: Option<IssueTitle>,
    body: Option<IssueBody>,
    priority: Option<IssuePriority>,
    labels: Option<IssueLabels>,
    attributes: Option<IssueAttributes>,
    references: Option<IssueReferences>,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum NormalizedIssueUpdateAction {
    Edit(IssueEditPatch),
    Comment(IssueCommentBody),
    Transition {
        state: IssueState,
        reason: IssueTransitionReason,
    },
}

impl TryFrom<IssueUpdateActionInput> for NormalizedIssueUpdateAction {
    type Error = IssueModelError;

    fn try_from(action: IssueUpdateActionInput) -> Result<Self, Self::Error> {
        Ok(match action {
            IssueUpdateActionInput::Edit {
                title,
                body,
                priority,
                labels,
                attributes,
                references,
            } => {
                if title.is_none()
                    && body.is_none()
                    && priority.is_none()
                    && labels.is_none()
                    && attributes.is_none()
                    && references.is_none()
                {
                    return Err(IssueModelError::EmptyEdit);
                }
                Self::Edit(IssueEditPatch {
                    title: title.map(IssueTitle::normalize).transpose()?,
                    body: body.map(IssueBody::normalize).transpose()?,
                    priority: priority.map(Into::into),
                    labels: labels.map(IssueLabels::normalize).transpose()?,
                    attributes: attributes.map(IssueAttributes::normalize).transpose()?,
                    references: references.map(IssueReferences::normalize).transpose()?,
                })
            }
            IssueUpdateActionInput::Comment { body } => {
                Self::Comment(IssueCommentBody::normalize(body)?)
            }
            IssueUpdateActionInput::Transition { state, reason } => Self::Transition {
                state: state.into(),
                reason: IssueTransitionReason::normalize(reason)?,
            },
        })
    }
}

impl NormalizedIssueUpdateAction {
    pub(super) fn replacement_references(&self) -> Option<&IssueReferences> {
        match self {
            Self::Edit(patch) => patch.references.as_ref(),
            Self::Comment(_) | Self::Transition { .. } => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct NormalizedIssueUpdateRow {
    issue_id: IssueId,
    expected_revision: IssueRevision,
    actions: Vec<NormalizedIssueUpdateAction>,
}

impl TryFrom<IssueUpdateRowInput> for NormalizedIssueUpdateRow {
    type Error = IssueModelError;

    fn try_from(row: IssueUpdateRowInput) -> Result<Self, Self::Error> {
        if !(1..=16).contains(&row.actions.len()) {
            return Err(IssueModelError::CollectionTooLarge {
                field: "issue update actions",
                maximum: 16,
                observed: row.actions.len(),
            });
        }
        Ok(Self {
            issue_id: IssueId::parse(row.issue_id)?,
            expected_revision: IssueRevision::new(row.expected_revision)?,
            actions: row
                .actions
                .into_iter()
                .map(TryInto::try_into)
                .collect::<Result<_, _>>()?,
        })
    }
}

impl NormalizedIssueUpdateRow {
    pub(super) const fn issue_id(&self) -> &IssueId {
        &self.issue_id
    }
    pub(super) const fn expected_revision(&self) -> IssueRevision {
        self.expected_revision
    }
    pub(super) fn actions(&self) -> &[NormalizedIssueUpdateAction] {
        &self.actions
    }

    pub(super) fn apply_to(
        &self,
        mut current: IssueCurrent,
    ) -> Result<IssueProvisionalMutation, IssueModelError> {
        if current.issue_id != self.issue_id || current.revision != self.expected_revision {
            return Err(IssueModelError::InvalidRevision);
        }
        let mut events = Vec::with_capacity(self.actions.len());
        for action in &self.actions {
            events.push(current.apply_action(action)?);
        }
        Ok(IssueProvisionalMutation { current, events })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct NormalizedIssueUpdate {
    expected_cursor: IssueCursor,
    rows: Vec<NormalizedIssueUpdateRow>,
}

impl TryFrom<IssueUpdateRequest> for NormalizedIssueUpdate {
    type Error = IssueModelError;

    fn try_from(request: IssueUpdateRequest) -> Result<Self, Self::Error> {
        if !(1..=128).contains(&request.rows.len()) {
            return Err(IssueModelError::CollectionTooLarge {
                field: "issue update rows",
                maximum: 128,
                observed: request.rows.len(),
            });
        }
        let rows = request
            .rows
            .into_iter()
            .map(TryInto::try_into)
            .collect::<Result<Vec<_>, _>>()?;
        let mut identities = BTreeSet::new();
        if rows
            .iter()
            .any(|row: &NormalizedIssueUpdateRow| !identities.insert(row.issue_id.clone()))
        {
            return Err(IssueModelError::DuplicateIssue);
        }
        Ok(Self {
            expected_cursor: IssueCursor::new(request.expected_issue_cursor)?,
            rows,
        })
    }
}

impl NormalizedIssueUpdate {
    pub(super) const fn expected_cursor(&self) -> IssueCursor {
        self.expected_cursor
    }
    pub(super) fn rows(&self) -> &[NormalizedIssueUpdateRow] {
        &self.rows
    }

    pub(super) fn canonical_json(&self) -> String {
        #[derive(Serialize)]
        struct CanonicalRequest<'a> {
            expected_issue_cursor: u64,
            rows: Vec<CanonicalRow<'a>>,
        }

        #[derive(Serialize)]
        struct CanonicalRow<'a> {
            issue_id: &'a str,
            expected_revision: u64,
            actions: Vec<CanonicalAction<'a>>,
        }

        #[derive(Serialize)]
        #[serde(tag = "action", rename_all = "snake_case")]
        enum CanonicalAction<'a> {
            Edit {
                #[serde(skip_serializing_if = "Option::is_none")]
                title: Option<&'a str>,
                #[serde(skip_serializing_if = "Option::is_none")]
                body: Option<&'a str>,
                #[serde(skip_serializing_if = "Option::is_none")]
                priority: Option<IssuePriority>,
                #[serde(skip_serializing_if = "Option::is_none")]
                labels: Option<Vec<&'a str>>,
                #[serde(skip_serializing_if = "Option::is_none")]
                attributes: Option<&'a BTreeMap<String, Value>>,
                #[serde(skip_serializing_if = "Option::is_none")]
                references: Option<Vec<IssueReferenceInput>>,
            },
            Comment {
                body: &'a str,
            },
            Transition {
                state: IssueState,
                reason: &'a str,
            },
        }

        let rows = self
            .rows
            .iter()
            .map(|row| CanonicalRow {
                issue_id: row.issue_id.as_str(),
                expected_revision: row.expected_revision.get(),
                actions: row
                    .actions
                    .iter()
                    .map(|action| match action {
                        NormalizedIssueUpdateAction::Edit(patch) => CanonicalAction::Edit {
                            title: patch.title.as_ref().map(IssueTitle::as_str),
                            body: patch.body.as_ref().map(IssueBody::as_str),
                            priority: patch.priority,
                            labels: patch.labels.as_ref().map(IssueLabels::as_strings),
                            attributes: patch.attributes.as_ref().map(IssueAttributes::as_map),
                            references: patch.references.as_ref().map(IssueReferences::to_inputs),
                        },
                        NormalizedIssueUpdateAction::Comment(body) => CanonicalAction::Comment {
                            body: body.as_str(),
                        },
                        NormalizedIssueUpdateAction::Transition { state, reason } => {
                            CanonicalAction::Transition {
                                state: *state,
                                reason: reason.as_str(),
                            }
                        }
                    })
                    .collect(),
            })
            .collect();
        serde_json::to_string(&CanonicalRequest {
            expected_issue_cursor: self.expected_cursor.get(),
            rows,
        })
        .expect("normalized issue update request is serializable")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct IssueCurrent {
    issue_id: IssueId,
    path: HierarchyPath,
    content: FinalIssueContent,
    state: IssueState,
    revision: IssueRevision,
    comment_count: IssueCommentCount,
}

pub(super) struct IssueCurrentStorage {
    pub(super) issue_id: IssueId,
    pub(super) path: HierarchyPath,
    pub(super) title: String,
    pub(super) body: String,
    pub(super) priority: IssuePriority,
    pub(super) state: IssueState,
    pub(super) labels_json: String,
    pub(super) attributes_json: String,
    pub(super) references_json: String,
    pub(super) revision: IssueRevision,
    pub(super) comment_count: IssueCommentCount,
}

impl IssueCurrent {
    pub(super) const fn issue_id(&self) -> &IssueId {
        &self.issue_id
    }
    pub(super) const fn path(&self) -> &HierarchyPath {
        &self.path
    }
    pub(super) const fn content(&self) -> &FinalIssueContent {
        &self.content
    }
    pub(super) const fn state(&self) -> IssueState {
        self.state
    }
    pub(super) const fn revision(&self) -> IssueRevision {
        self.revision
    }
    pub(super) const fn comment_count(&self) -> IssueCommentCount {
        self.comment_count
    }

    pub(super) fn apply_action(
        &mut self,
        action: &NormalizedIssueUpdateAction,
    ) -> Result<IssuePersistedEvent, IssueModelError> {
        let persisted = match action {
            NormalizedIssueUpdateAction::Edit(patch) => {
                let before = self.content.clone();
                if let Some(value) = &patch.title {
                    self.content.title = value.clone();
                }
                if let Some(value) = &patch.body {
                    self.content.body = value.clone();
                }
                if let Some(value) = patch.priority {
                    self.content.priority = value;
                }
                if let Some(value) = &patch.labels {
                    self.content.labels = value.clone();
                }
                if let Some(value) = &patch.attributes {
                    self.content.attributes = value.clone();
                }
                if let Some(value) = &patch.references {
                    self.content.references = value.clone();
                }
                if self.content == before {
                    return Err(IssueModelError::NoOpEdit);
                }
                IssuePersistedAction::Edited {
                    patch: patch.clone(),
                }
            }
            NormalizedIssueUpdateAction::Comment(body) => {
                self.comment_count = self.comment_count.advance()?;
                IssuePersistedAction::Commented { body: body.clone() }
            }
            NormalizedIssueUpdateAction::Transition { state, reason } => {
                let from = self.state;
                from.ensure_transition(*state)?;
                self.state = *state;
                IssuePersistedAction::Transitioned {
                    from,
                    to: *state,
                    reason: reason.clone(),
                }
            }
        };
        self.revision = self.revision.advance()?;
        Ok(IssuePersistedEvent {
            issue_id: self.issue_id.clone(),
            path: self.path.clone(),
            revision: self.revision,
            action: persisted,
        })
    }

    pub(super) fn from_creation_event(
        event: &IssuePersistedEvent,
    ) -> Result<Self, IssueModelError> {
        let IssuePersistedAction::Created { content, state } = event.action() else {
            return Err(IssueModelError::InvalidActivity {
                reason: "first activity is not create",
            });
        };
        if event.revision().get() != 1 || *state != IssueState::Open {
            return Err(IssueModelError::InvalidActivity {
                reason: "create activity has an invalid revision or state",
            });
        }
        Ok(Self {
            issue_id: event.issue_id().clone(),
            path: event.path().clone(),
            content: content.clone(),
            state: *state,
            revision: event.revision(),
            comment_count: IssueCommentCount::new(0)?,
        })
    }

    pub(super) fn apply_persisted_event(
        &mut self,
        event: &IssuePersistedEvent,
    ) -> Result<(), IssueModelError> {
        if event.issue_id() != &self.issue_id
            || event.path() != &self.path
            || self.revision.advance().ok() != Some(event.revision())
        {
            return Err(IssueModelError::InvalidActivity {
                reason: "activity identity, attachment, or revision is not contiguous",
            });
        }
        match event.action() {
            IssuePersistedAction::Created { .. } => {
                return Err(IssueModelError::InvalidActivity {
                    reason: "create activity is not first",
                });
            }
            IssuePersistedAction::Edited { patch } => {
                let before = self.content.clone();
                if let Some(value) = &patch.title {
                    self.content.title = value.clone();
                }
                if let Some(value) = &patch.body {
                    self.content.body = value.clone();
                }
                if let Some(value) = patch.priority {
                    self.content.priority = value;
                }
                if let Some(value) = &patch.labels {
                    self.content.labels = value.clone();
                }
                if let Some(value) = &patch.attributes {
                    self.content.attributes = value.clone();
                }
                if let Some(value) = &patch.references {
                    self.content.references = value.clone();
                }
                if self.content == before {
                    return Err(IssueModelError::NoOpEdit);
                }
            }
            IssuePersistedAction::Commented { .. } => {
                self.comment_count = self.comment_count.advance()?;
            }
            IssuePersistedAction::Transitioned { from, to, .. } => {
                if *from != self.state {
                    return Err(IssueModelError::InvalidActivity {
                        reason: "transition activity does not start at current state",
                    });
                }
                from.ensure_transition(*to)?;
                self.state = *to;
            }
        }
        self.revision = event.revision();
        Ok(())
    }

    pub(super) fn from_storage(record: IssueCurrentStorage) -> Result<Self, IssueModelError> {
        let normalized_title = IssueTitle::normalize(record.title.clone())?;
        let normalized_body = IssueBody::normalize(record.body.clone())?;
        if normalized_title.as_str() != record.title || normalized_body.as_str() != record.body {
            return Err(IssueModelError::InvalidAttribute {
                reason: "stored issue text is not canonical",
            });
        }
        let label_values =
            serde_json::from_str::<Vec<String>>(&record.labels_json).map_err(|_| {
                IssueModelError::InvalidAttribute {
                    reason: "stored issue labels are not canonical JSON",
                }
            })?;
        let labels = IssueLabels::normalize(
            label_values
                .into_iter()
                .map(|value| {
                    IssueLabelInput::parse(value).map_err(|_| IssueModelError::InvalidLabel)
                })
                .collect::<Result<Vec<_>, _>>()?,
        )?;
        if serde_json::to_string(&labels.as_strings()).ok().as_deref()
            != Some(record.labels_json.as_str())
        {
            return Err(IssueModelError::InvalidAttribute {
                reason: "stored issue labels are not normalized",
            });
        }
        let attribute_values = serde_json::from_str::<BTreeMap<String, Value>>(
            &record.attributes_json,
        )
        .map_err(|_| IssueModelError::InvalidAttribute {
            reason: "stored issue attributes are not canonical JSON",
        })?;
        let attributes = IssueAttributes::normalize(attribute_values)?;
        if attributes.canonical_json() != record.attributes_json {
            return Err(IssueModelError::InvalidAttribute {
                reason: "stored issue attributes are not normalized",
            });
        }
        let reference_values = serde_json::from_str::<Vec<IssueReferenceInput>>(
            &record.references_json,
        )
        .map_err(|_| IssueModelError::InvalidReference {
            reason: "stored issue references are not canonical JSON",
        })?;
        let references = IssueReferences::normalize(reference_values)?;
        if references.canonical_json() != record.references_json {
            return Err(IssueModelError::InvalidReference {
                reason: "stored issue references are not normalized",
            });
        }
        Ok(Self {
            issue_id: record.issue_id,
            path: record.path,
            content: FinalIssueContent {
                title: normalized_title,
                body: normalized_body,
                priority: record.priority,
                labels,
                attributes,
                references,
            },
            state: record.state,
            revision: record.revision,
            comment_count: record.comment_count,
        })
    }

    #[cfg(test)]
    pub(super) fn for_test(
        issue_id: &str,
        path: &str,
        title: &str,
        body: &str,
        state: IssueStateInput,
    ) -> Result<Self, IssueModelError> {
        Ok(Self {
            issue_id: IssueId::parse(issue_id)?,
            path: HierarchyPath::parse(path)?,
            content: FinalIssueContent {
                title: IssueTitle::normalize(title.to_owned())?,
                body: IssueBody::normalize(body.to_owned())?,
                priority: IssuePriority::Normal,
                labels: IssueLabels::default(),
                attributes: IssueAttributes::default(),
                references: IssueReferences::default(),
            },
            state: state.into(),
            revision: IssueRevision::new(2)?,
            comment_count: IssueCommentCount::new(0)?,
        })
    }
}

impl From<&IssueCurrent> for IssueView {
    fn from(current: &IssueCurrent) -> Self {
        Self {
            issue_id: current.issue_id.as_str().to_owned(),
            path: current.path.to_string(),
            title: current.content.title.as_str().to_owned(),
            body: current.content.body.as_str().to_owned(),
            priority: current.content.priority.into(),
            state: current.state.into(),
            labels: current.content.labels.to_views(),
            attributes: current.content.attributes.to_map(),
            references: current.content.references.to_inputs(),
            revision: current.revision.get(),
            comment_count: current.comment_count.get(),
        }
    }
}

impl From<&IssueCurrent> for IssueMutationItemView {
    fn from(current: &IssueCurrent) -> Self {
        let body = current.content.body.as_str();
        let excerpt = if body.len() <= 512 {
            body.replace(['\n', '\t'], " ")
        } else {
            let end = body.floor_char_boundary(509);
            format!("{}...", body[..end].replace(['\n', '\t'], " "))
        };
        Self {
            title: current.content.title.as_str().to_owned(),
            excerpt,
            state: current.state.into(),
            priority: current.content.priority.into(),
            labels: current.content.labels.to_views(),
            path: current.path.to_string(),
            issue_id: current.issue_id.as_str().to_owned(),
            revision: current.revision.get(),
            comment_count: current.comment_count.get(),
            expected_revision: current.revision.get(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct IssueProvisionalMutation {
    current: IssueCurrent,
    events: Vec<IssuePersistedEvent>,
}

impl IssueProvisionalMutation {
    pub(super) fn from_parts(current: IssueCurrent, events: Vec<IssuePersistedEvent>) -> Self {
        Self { current, events }
    }

    pub(super) const fn current(&self) -> &IssueCurrent {
        &self.current
    }
    pub(super) fn events(&self) -> &[IssuePersistedEvent] {
        &self.events
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum IssuePersistedAction {
    Created {
        content: FinalIssueContent,
        state: IssueState,
    },
    Edited {
        patch: IssueEditPatch,
    },
    Commented {
        body: IssueCommentBody,
    },
    Transitioned {
        from: IssueState,
        to: IssueState,
        reason: IssueTransitionReason,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct IssuePersistedEvent {
    issue_id: IssueId,
    path: HierarchyPath,
    revision: IssueRevision,
    action: IssuePersistedAction,
}

impl IssuePersistedEvent {
    fn created(current: &IssueCurrent) -> Self {
        Self {
            issue_id: current.issue_id.clone(),
            path: current.path.clone(),
            revision: current.revision,
            action: IssuePersistedAction::Created {
                content: current.content.clone(),
                state: current.state,
            },
        }
    }

    pub(super) const fn issue_id(&self) -> &IssueId {
        &self.issue_id
    }

    pub(super) const fn path(&self) -> &HierarchyPath {
        &self.path
    }

    pub(super) const fn revision(&self) -> IssueRevision {
        self.revision
    }

    pub(super) const fn action(&self) -> &IssuePersistedAction {
        &self.action
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct IssueActivityProjection {
    issue_id: IssueId,
    path: HierarchyPath,
    revision: IssueRevision,
    action: IssuePersistedAction,
}

impl From<IssuePersistedEvent> for IssueActivityProjection {
    fn from(event: IssuePersistedEvent) -> Self {
        Self {
            issue_id: event.issue_id,
            path: event.path,
            revision: event.revision,
            action: event.action,
        }
    }
}

impl IssueActivityProjection {
    pub(super) const fn revision(&self) -> IssueRevision {
        self.revision
    }
}

impl From<IssueActivityProjection> for IssueActivityView {
    fn from(activity: IssueActivityProjection) -> Self {
        let event = match activity.action {
            IssuePersistedAction::Created { content, state: _ } => {
                IssueActivityEventView::Created {
                    title: content.title.as_str().to_owned(),
                    body: content.body.as_str().to_owned(),
                    priority: content.priority.into(),
                    labels: content.labels.to_views(),
                    attributes: content.attributes.to_map(),
                    references: content.references.to_inputs(),
                }
            }
            IssuePersistedAction::Edited { patch } => IssueActivityEventView::Edited {
                title: patch.title.map(|value| value.as_str().to_owned()),
                body: patch.body.map(|value| value.as_str().to_owned()),
                priority: patch.priority.map(Into::into),
                labels: patch.labels.map(|value| value.to_views()),
                attributes: patch.attributes.map(|value| value.to_map()),
                references: patch.references.map(|value| value.to_inputs()),
            },
            IssuePersistedAction::Commented { body } => IssueActivityEventView::Commented {
                body: body.as_str().to_owned(),
            },
            IssuePersistedAction::Transitioned { from, to, reason } => {
                IssueActivityEventView::Transitioned {
                    from: from.into(),
                    to: to.into(),
                    reason: reason.as_str().to_owned(),
                }
            }
        };
        Self {
            revision: activity.revision.get(),
            event,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "operator", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum IssueAttributePredicate {
    Equals { key: String, value: Value },
    ContainsAny { key: String, values: Vec<Value> },
}

impl TryFrom<IssueAttributePredicateInput> for IssueAttributePredicate {
    type Error = IssueModelError;

    fn try_from(input: IssueAttributePredicateInput) -> Result<Self, Self::Error> {
        let (key, mut values, contains) = match input {
            IssueAttributePredicateInput::Equals { key, value } => {
                (key, vec![Value::from(value)], false)
            }
            IssueAttributePredicateInput::ContainsAny { key, values } => {
                (key, values.into_iter().map(Value::from).collect(), true)
            }
        };
        validate_attribute_key(&key)?;
        if contains && values.is_empty() {
            return Err(IssueModelError::InvalidSearch {
                reason: "contains_any values are empty",
            });
        }
        if contains && values.len() > 128 {
            return Err(IssueModelError::CollectionTooLarge {
                field: "attribute contains_any values",
                maximum: 128,
                observed: values.len(),
            });
        }
        if values
            .iter()
            .any(|value| matches!(value, Value::Array(_) | Value::Object(_)))
        {
            return Err(IssueModelError::InvalidSearch {
                reason: "attribute predicates require scalar values",
            });
        }
        if contains {
            values.sort_by_key(|value| serde_json::to_string(value).expect("scalar JSON"));
            let original_len = values.len();
            values.dedup();
            if values.len() != original_len {
                return Err(IssueModelError::DuplicateFilter {
                    field: "attribute contains_any values",
                });
            }
            Ok(Self::ContainsAny { key, values })
        } else {
            Ok(Self::Equals {
                key,
                value: values.into_iter().next().expect("equals value"),
            })
        }
    }
}

impl IssueAttributePredicate {
    pub(super) fn matches(&self, attributes: &IssueAttributes) -> bool {
        match self {
            Self::Equals { key, value } => attributes.as_map().get(key) == Some(value),
            Self::ContainsAny { key, values } => attributes
                .as_map()
                .get(key)
                .and_then(Value::as_array)
                .is_some_and(|stored| stored.iter().any(|value| values.contains(value))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "sort", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum IssueSearchPosition {
    Relevance {
        match_rank: u8,
        updated_sequence: IssueSequence,
        issue_id: IssueId,
    },
    UpdatedDesc {
        updated_sequence: IssueSequence,
        issue_id: IssueId,
    },
    CreatedAsc {
        created_sequence: IssueSequence,
        issue_id: IssueId,
    },
    PriorityDesc {
        priority: IssuePriority,
        updated_sequence: IssueSequence,
        issue_id: IssueId,
    },
}

impl IssueSearchPosition {
    pub(super) const fn relevance(
        match_rank: u8,
        updated_sequence: IssueSequence,
        issue_id: IssueId,
    ) -> Self {
        Self::Relevance {
            match_rank,
            updated_sequence,
            issue_id,
        }
    }

    pub(super) const fn updated_desc(updated_sequence: IssueSequence, issue_id: IssueId) -> Self {
        Self::UpdatedDesc {
            updated_sequence,
            issue_id,
        }
    }

    pub(super) const fn created_asc(created_sequence: IssueSequence, issue_id: IssueId) -> Self {
        Self::CreatedAsc {
            created_sequence,
            issue_id,
        }
    }

    pub(super) const fn priority_desc(
        priority: IssuePriority,
        updated_sequence: IssueSequence,
        issue_id: IssueId,
    ) -> Self {
        Self::PriorityDesc {
            priority,
            updated_sequence,
            issue_id,
        }
    }

    fn matches_sort(&self, sort: IssueSearchSortInput) -> bool {
        matches!(
            (self, sort),
            (
                Self::Relevance {
                    match_rank: 0..=5,
                    ..
                },
                IssueSearchSortInput::Relevance
            ) | (Self::UpdatedDesc { .. }, IssueSearchSortInput::UpdatedDesc)
                | (Self::CreatedAsc { .. }, IssueSearchSortInput::CreatedAsc)
                | (
                    Self::PriorityDesc { .. },
                    IssueSearchSortInput::PriorityDesc
                )
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct IssueSearchAfter {
    request_digest: String,
    issue_cursor: IssueCursor,
    position: IssueSearchPosition,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub(super) struct CanonicalIssueSearchRequest {
    scope: String,
    include_descendants: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    query: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    states: Option<Vec<IssueState>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    priorities: Option<Vec<IssuePriority>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    labels_all: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    labels_any: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    attributes: Option<Vec<IssueAttributePredicate>>,
    sort: IssueSearchSortInput,
    limit: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    issue_cursor: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    after: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct NormalizedIssueSearch {
    scope: HierarchyPath,
    include_descendants: bool,
    query: Option<IssueSearchLiteral>,
    states: Option<BTreeSet<IssueState>>,
    priorities: Option<BTreeSet<IssuePriority>>,
    labels_all: Option<IssueLabels>,
    labels_any: Option<IssueLabels>,
    attributes: Option<Vec<IssueAttributePredicate>>,
    sort: IssueSearchSortInput,
    limit: IssuePageLimit,
    issue_cursor: Option<IssueCursor>,
    after: Option<IssueSearchAfter>,
}

impl TryFrom<IssueSearchRequest> for NormalizedIssueSearch {
    type Error = IssueModelError;

    fn try_from(request: IssueSearchRequest) -> Result<Self, Self::Error> {
        if request.issue_cursor.is_some() != request.after.is_some() {
            return Err(IssueModelError::ContinuationRequiresCursor { field: "after" });
        }
        if matches!(request.sort, IssueSearchSortInput::Relevance) && request.query.is_none() {
            return Err(IssueModelError::InvalidSearch {
                reason: "relevance sort requires query",
            });
        }
        let labels_all = normalize_search_labels(request.labels_all, "labels_all")?;
        let labels_any = normalize_search_labels(request.labels_any, "labels_any")?;
        let attributes = match request.attributes {
            None => None,
            Some(values) if values.is_empty() => {
                return Err(IssueModelError::EmptyFilter {
                    field: "attributes",
                });
            }
            Some(values) if values.len() > 32 => {
                return Err(IssueModelError::CollectionTooLarge {
                    field: "attribute predicates",
                    maximum: 32,
                    observed: values.len(),
                });
            }
            Some(values) => {
                let original_len = values.len();
                let normalized = values
                    .into_iter()
                    .map(TryInto::try_into)
                    .collect::<Result<Vec<_>, _>>()?;
                let keyed = normalized
                    .into_iter()
                    .map(|predicate| (attribute_predicate_key(&predicate), predicate))
                    .collect::<BTreeMap<_, _>>();
                if keyed.len() != original_len {
                    return Err(IssueModelError::DuplicateFilter {
                        field: "attribute predicates",
                    });
                }
                Some(keyed.into_values().collect())
            }
        };
        let authored_after = request.after;
        let mut normalized = Self {
            scope: HierarchyPath::parse(&request.scope)?,
            include_descendants: request.include_descendants,
            query: request
                .query
                .map(IssueSearchLiteral::normalize)
                .transpose()?,
            states: normalize_filter(request.states, "states")?
                .map(|values| values.into_iter().map(Into::into).collect()),
            priorities: normalize_filter(request.priorities, "priorities")?
                .map(|values| values.into_iter().map(Into::into).collect()),
            labels_all,
            labels_any,
            attributes,
            sort: request.sort,
            limit: IssuePageLimit::new(request.limit)?,
            issue_cursor: request.issue_cursor.map(IssueCursor::new).transpose()?,
            after: None,
        };
        let first_json = serde_json::to_vec(&normalized.first_request())
            .expect("normalized issue search request is serializable");
        if first_json.len() > 1_048_576 {
            return Err(IssueModelError::InvalidSearch {
                reason: "normalized request exceeds one MiB",
            });
        }
        if let Some(authored_after) = authored_after {
            if authored_after.is_empty()
                || authored_after.len() > 2_048
                || authored_after.chars().any(char::is_control)
            {
                return Err(IssueModelError::InvalidSearch {
                    reason: "after cursor is invalid",
                });
            }
            let after =
                serde_json::from_str::<IssueSearchAfter>(&authored_after).map_err(|_| {
                    IssueModelError::InvalidSearch {
                        reason: "after cursor is invalid",
                    }
                })?;
            if serde_json::to_string(&after).ok().as_deref() != Some(authored_after.as_str())
                || Some(after.issue_cursor) != normalized.issue_cursor
                || after.request_digest != sha256::digest_hex(&first_json)
                || !after.position.matches_sort(normalized.sort)
            {
                return Err(IssueModelError::InvalidSearch {
                    reason: "after cursor does not bind the normalized first request",
                });
            }
            normalized.after = Some(after);
        }
        let complete_json = serde_json::to_vec(&normalized.request_with_cursor())
            .expect("normalized complete issue search request is serializable");
        if complete_json.len() > 1_048_576 {
            return Err(IssueModelError::InvalidSearch {
                reason: "normalized request exceeds one MiB",
            });
        }
        Ok(normalized)
    }
}

impl NormalizedIssueSearch {
    pub(super) const fn scope(&self) -> &HierarchyPath {
        &self.scope
    }

    pub(super) const fn include_descendants(&self) -> bool {
        self.include_descendants
    }

    pub(super) fn query(&self) -> Option<&str> {
        self.query.as_ref().map(IssueSearchLiteral::as_str)
    }

    pub(super) const fn states(&self) -> Option<&BTreeSet<IssueState>> {
        self.states.as_ref()
    }

    pub(super) const fn priorities(&self) -> Option<&BTreeSet<IssuePriority>> {
        self.priorities.as_ref()
    }

    pub(super) fn labels_all(&self) -> Option<&[IssueLabel]> {
        self.labels_all.as_ref().map(|labels| labels.0.as_slice())
    }

    pub(super) fn labels_any(&self) -> Option<&[IssueLabel]> {
        self.labels_any.as_ref().map(|labels| labels.0.as_slice())
    }

    pub(super) fn attributes(&self) -> Option<&[IssueAttributePredicate]> {
        self.attributes.as_deref()
    }

    pub(super) const fn sort(&self) -> IssueSearchSortInput {
        self.sort
    }

    pub(super) const fn limit(&self) -> usize {
        self.limit.get() as usize
    }

    pub(super) const fn issue_cursor(&self) -> Option<IssueCursor> {
        self.issue_cursor
    }

    pub(super) fn after(&self) -> Option<&IssueSearchPosition> {
        self.after.as_ref().map(|after| &after.position)
    }

    pub(super) fn first_request(&self) -> CanonicalIssueSearchRequest {
        self.canonical_request(None, None)
    }

    pub(super) fn continuation_request(
        &self,
        cursor: IssueCursor,
        position: IssueSearchPosition,
    ) -> Result<CanonicalIssueSearchRequest, IssueModelError> {
        let first_json = serde_json::to_vec(&self.first_request())
            .expect("normalized issue search request is serializable");
        let after = IssueSearchAfter {
            request_digest: sha256::digest_hex(&first_json),
            issue_cursor: cursor,
            position,
        };
        let after = serde_json::to_string(&after)
            .expect("issue search continuation position is serializable");
        if after.len() > 2_048 {
            return Err(IssueModelError::InvalidSearch {
                reason: "server issue search continuation exceeds 2,048 bytes",
            });
        }
        Ok(self.canonical_request(Some(cursor), Some(after)))
    }

    fn request_with_cursor(&self) -> CanonicalIssueSearchRequest {
        self.canonical_request(
            self.issue_cursor,
            self.after.as_ref().map(|after| {
                serde_json::to_string(after).expect("normalized after is serializable")
            }),
        )
    }

    fn canonical_request(
        &self,
        issue_cursor: Option<IssueCursor>,
        after: Option<String>,
    ) -> CanonicalIssueSearchRequest {
        CanonicalIssueSearchRequest {
            scope: self.scope.to_string(),
            include_descendants: self.include_descendants,
            query: self.query().map(str::to_owned),
            states: self
                .states
                .as_ref()
                .map(|values| values.iter().copied().collect()),
            priorities: self
                .priorities
                .as_ref()
                .map(|values| values.iter().copied().collect()),
            labels_all: self.labels_all.as_ref().map(|labels| {
                labels
                    .0
                    .iter()
                    .map(|label| label.as_str().to_owned())
                    .collect()
            }),
            labels_any: self.labels_any.as_ref().map(|labels| {
                labels
                    .0
                    .iter()
                    .map(|label| label.as_str().to_owned())
                    .collect()
            }),
            attributes: self.attributes.clone(),
            sort: self.sort,
            limit: self.limit.get(),
            issue_cursor: issue_cursor.map(IssueCursor::get),
            after,
        }
    }
}

fn attribute_predicate_key(predicate: &IssueAttributePredicate) -> String {
    match predicate {
        IssueAttributePredicate::Equals { key, value } => format!(
            "equals\0{key}\0{}",
            serde_json::to_string(value).expect("scalar JSON")
        ),
        IssueAttributePredicate::ContainsAny { key, values } => format!(
            "contains_any\0{key}\0{}",
            serde_json::to_string(values).expect("scalar JSON array")
        ),
    }
}

fn normalize_search_labels(
    authored: Option<Vec<IssueLabelInput>>,
    field: &'static str,
) -> Result<Option<IssueLabels>, IssueModelError> {
    let Some(authored) = authored else {
        return Ok(None);
    };
    if authored.is_empty() {
        return Err(IssueModelError::EmptyFilter { field });
    }
    let original_len = authored.len();
    let normalized = IssueLabels::normalize(authored)?;
    if normalized.0.len() != original_len {
        return Err(IssueModelError::DuplicateFilter { field });
    }
    Ok(Some(normalized))
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct NormalizedFinalIssueRead {
    issue_id: IssueId,
    activity_after: Option<IssueRevision>,
    limit: IssuePageLimit,
    issue_cursor: Option<IssueCursor>,
}

impl TryFrom<FinalIssueReadRequest> for NormalizedFinalIssueRead {
    type Error = IssueModelError;

    fn try_from(request: FinalIssueReadRequest) -> Result<Self, Self::Error> {
        if request.activity_after.is_some() != request.issue_cursor.is_some() {
            return Err(IssueModelError::ContinuationRequiresCursor {
                field: "activity_after",
            });
        }
        Ok(Self {
            issue_id: IssueId::parse(request.issue_id)?,
            activity_after: request.activity_after.map(IssueRevision::new).transpose()?,
            limit: IssuePageLimit::new(request.limit)?,
            issue_cursor: request.issue_cursor.map(IssueCursor::new).transpose()?,
        })
    }
}

impl NormalizedFinalIssueRead {
    pub(super) const fn issue_id(&self) -> &IssueId {
        &self.issue_id
    }

    pub(super) const fn activity_after(&self) -> Option<IssueRevision> {
        self.activity_after
    }

    pub(super) const fn limit(&self) -> u16 {
        self.limit.get()
    }

    pub(super) const fn issue_cursor(&self) -> Option<IssueCursor> {
        self.issue_cursor
    }

    pub(super) fn fresh_request(&self) -> FinalIssueReadRequest {
        FinalIssueReadRequest {
            issue_id: self.issue_id.as_str().to_owned(),
            activity_after: None,
            limit: self.limit.get(),
            issue_cursor: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct IssueSearchProjection {
    current: IssueCurrent,
    created_sequence: IssueSequence,
    updated_sequence: IssueSequence,
    searchable_comments: Vec<IssueCommentBody>,
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use serde_json::json;

    use super::*;
    use crate::coordination::role::CoordinatorIssueRequest;

    #[test]
    fn issue_content_normalizes_and_enforces_exact_utf8_bounds() {
        let generated_id = IssueId::generate();
        assert_eq!(IssueId::parse(generated_id.as_str()).unwrap(), generated_id);
        assert!(IssueId::parse("018f22d2-0c9a-4cc8-99b3-a0b5546a34c1").is_err());

        assert_eq!(
            IssueTitle::normalize("  Caf\u{e9}  ").unwrap().as_str(),
            "Caf\u{e9}"
        );
        assert!(IssueTitle::normalize("a".repeat(512)).is_ok());
        assert!(IssueTitle::normalize("a".repeat(513)).is_err());
        assert!(IssueTitle::normalize("\u{e9}".repeat(256)).is_ok());
        assert!(IssueTitle::normalize("\u{e9}".repeat(257)).is_err());
        for forbidden in ["title\nline", "title\tfield", "title\0field"] {
            assert!(IssueTitle::normalize(forbidden).is_err());
        }

        assert_eq!(
            IssueDetail::normalize("\r\nA\rB\tC\n").unwrap().as_str(),
            "\nA\nB\tC\n"
        );
        assert!(IssueDetail::normalize(" \n\t ").is_err());
        assert!(IssueDetail::normalize("a".repeat(16_384)).is_ok());
        assert!(IssueDetail::normalize("a".repeat(16_385)).is_err());
        assert!(IssueDetail::normalize("\u{e9}".repeat(8_192)).is_ok());
        assert!(IssueDetail::normalize("\u{e9}".repeat(8_193)).is_err());
        assert!(IssueDetail::normalize("detail\u{7f}").is_err());

        assert!(IssueCommentBody::normalize("a".repeat(16_384)).is_ok());
        assert!(IssueCommentBody::normalize("a".repeat(16_385)).is_err());
        assert!(IssueCommentBody::normalize("\tcomment\r\n").is_ok());
        assert!(IssueCommentBody::normalize("\r\n\t").is_err());

        assert_eq!(
            IssueTransitionReason::normalize("  resolved by replacement  ")
                .unwrap()
                .as_str(),
            "resolved by replacement"
        );
        assert!(IssueTransitionReason::normalize("a".repeat(2_048)).is_ok());
        assert!(IssueTransitionReason::normalize("a".repeat(2_049)).is_err());
        for forbidden in ["reason\nline", "reason\tfield", "reason\0field"] {
            assert!(IssueTransitionReason::normalize(forbidden).is_err());
        }

        assert!(
            IssueCursor::new(i64::MAX as u64)
                .unwrap()
                .advance()
                .is_err()
        );
        assert!(IssueCursor::new(i64::MAX as u64 + 1).is_err());
        assert!(IssueRevision::new(0).is_err());
        assert!(
            IssueRevision::new(i64::MAX as u64)
                .unwrap()
                .advance()
                .is_err()
        );
        assert!(
            IssueCommentCount::new(i64::MAX as u64)
                .unwrap()
                .advance()
                .is_err()
        );
    }

    #[test]
    fn issue_state_transition_matrix_is_closed_and_requires_reason() {
        use IssueState::{Blocked, Closed, InProgress, Open, Resolved};

        let expected = BTreeSet::from([
            (Open, InProgress),
            (Open, Blocked),
            (Open, Resolved),
            (Open, Closed),
            (InProgress, Open),
            (InProgress, Blocked),
            (InProgress, Resolved),
            (InProgress, Closed),
            (Blocked, Open),
            (Blocked, InProgress),
            (Blocked, Resolved),
            (Blocked, Closed),
            (Resolved, Open),
            (Resolved, Closed),
            (Closed, Open),
        ]);
        let actual = IssueState::ALL
            .into_iter()
            .flat_map(|from| IssueState::ALL.into_iter().map(move |to| (from, to)))
            .filter(|(from, to)| from.ensure_transition(*to).is_ok())
            .collect::<BTreeSet<_>>();
        assert_eq!(actual, expected);
        assert!(IssueTransitionReason::normalize("  ").is_err());
    }

    #[test]
    fn issue_mutation_normalization_rejects_noops_and_server_owned_fields() {
        let create = json!({
            "command": {
                "operation": "create",
                "path": "P08/I01",
                "expected_issue_cursor": 0,
                "title": "  Missing contract  ",
                "detail": "Line one\r\nLine two",
                "priority": "high"
            }
        });
        let normalized = NormalizedIssueMutation::try_from(
            serde_json::from_value::<CoordinatorIssueRequest>(create.clone()).unwrap(),
        )
        .unwrap();
        let IssueMutationCommand::Create(command) = normalized.command() else {
            panic!("expected create command");
        };
        assert_eq!(command.content().title().as_str(), "Missing contract");
        assert_eq!(command.content().detail().as_str(), "Line one\nLine two");

        let mut caller_owned_identity = create;
        caller_owned_identity["command"]["issue_id"] =
            json!("018f22d2-0c9a-7cc8-99b3-a0b5546a34c1");
        assert!(serde_json::from_value::<CoordinatorIssueRequest>(caller_owned_identity).is_err());

        let caller_owned_state = json!({
            "command": {
                "operation": "edit", "path": "P08/I01", "issue_id": test_issue_id(),
                "expected_issue_cursor": 7, "expected_revision": 3,
                "title": "Replacement", "detail": "Replacement detail",
                "priority": "normal", "state": "closed"
            }
        });
        assert!(serde_json::from_value::<CoordinatorIssueRequest>(caller_owned_state).is_err());

        let edit = normalized_edit("Replacement", "Replacement detail", "normal");
        let IssueMutationCommand::Edit(edit) = edit.command() else {
            panic!("expected edit command");
        };
        let current = IssueContent::new(
            IssueTitle::normalize("Replacement").unwrap(),
            IssueDetail::normalize("Replacement detail").unwrap(),
            IssuePriority::Normal,
        );
        assert!(edit.ensure_not_noop(&current).is_err());
    }

    #[test]
    fn issue_request_key_framing_distinguishes_every_normalized_intent_field() {
        let base = normalized_edit("Replacement", "Replacement detail", "normal");
        let base_key = base.request_key().as_str();
        let variants = [
            normalized_edit_for_issue(
                "018f22d2-0c9a-7cc8-99b3-a0b5546a34c2",
                "P08/I01",
                7,
                3,
                "Replacement",
                "Replacement detail",
                "normal",
            ),
            normalized_edit_at(
                "P08/I02",
                7,
                3,
                "Replacement",
                "Replacement detail",
                "normal",
            ),
            normalized_edit_at(
                "P08/I01",
                8,
                3,
                "Replacement",
                "Replacement detail",
                "normal",
            ),
            normalized_edit_at(
                "P08/I01",
                7,
                4,
                "Replacement",
                "Replacement detail",
                "normal",
            ),
            normalized_edit_at(
                "P08/I01",
                7,
                3,
                "Replacement!",
                "Replacement detail",
                "normal",
            ),
            normalized_edit_at(
                "P08/I01",
                7,
                3,
                "Replacement",
                "Replacement detail!",
                "normal",
            ),
            normalized_edit_at("P08/I01", 7, 3, "Replacement", "Replacement detail", "high"),
        ];
        assert!(
            variants
                .iter()
                .all(|variant| variant.request_key().as_str() != base_key)
        );

        let comment: CoordinatorIssueRequest = serde_json::from_value(json!({
            "command": {
                "operation": "comment", "path": "P08/I01",
                "issue_id": test_issue_id(), "expected_issue_cursor": 7,
                "expected_revision": 3, "body": "Replacement detail"
            }
        }))
        .unwrap();
        assert_ne!(
            NormalizedIssueMutation::try_from(comment)
                .unwrap()
                .request_key(),
            base.request_key()
        );
    }

    fn normalized_edit(title: &str, detail: &str, priority: &str) -> NormalizedIssueMutation {
        normalized_edit_at("P08/I01", 7, 3, title, detail, priority)
    }

    fn normalized_edit_at(
        path: &str,
        cursor: u64,
        revision: u64,
        title: &str,
        detail: &str,
        priority: &str,
    ) -> NormalizedIssueMutation {
        normalized_edit_for_issue(
            test_issue_id(),
            path,
            cursor,
            revision,
            title,
            detail,
            priority,
        )
    }

    fn normalized_edit_for_issue(
        issue_id: &str,
        path: &str,
        cursor: u64,
        revision: u64,
        title: &str,
        detail: &str,
        priority: &str,
    ) -> NormalizedIssueMutation {
        let request = serde_json::from_value::<CoordinatorIssueRequest>(json!({
            "command": {
                "operation": "edit", "path": path, "issue_id": issue_id,
                "expected_issue_cursor": cursor, "expected_revision": revision,
                "title": title, "detail": detail, "priority": priority
            }
        }))
        .unwrap();
        NormalizedIssueMutation::try_from(request).unwrap()
    }

    fn test_issue_id() -> &'static str {
        "018f22d2-0c9a-7cc8-99b3-a0b5546a34c1"
    }
}
