use std::{collections::BTreeSet, fmt};

use serde::{Deserialize, Deserializer, Serialize, de};
use uuid::Uuid;

use super::{
    domain::WorkspaceProvenanceKey,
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
