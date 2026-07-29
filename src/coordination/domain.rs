use std::{
    fmt,
    path::{Component, Path, PathBuf},
};

use rmcp::schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize, de};
use uuid::Uuid;

use super::{
    bootstrap::NormalizedBootstrapImport,
    document::{
        NormalizedCreateEntity, NormalizedEditDocument, NormalizedPublishRevision,
        NormalizedPublishSnapshot, NormalizedRecordFinding,
    },
    path::{EntityKind, HierarchyPath, PathError},
};

#[derive(Debug)]
pub enum ModelError {
    InvalidIdentity { kind: &'static str },
    EmptyText { field: &'static str },
    InvalidText { field: &'static str },
    InvalidDigest { kind: &'static str },
    InvalidProvenanceKey,
    InvalidRepositoryRoot,
    InvalidWorkspaceCursor,
    WorkspaceCursorExhausted,
    InvalidRelativePath,
    InvalidGitReference,
    InvalidHierarchyParent { path: HierarchyPath },
    EmptyCollection { field: &'static str },
    Path(PathError),
}

impl fmt::Display for ModelError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidIdentity { kind } => {
                write!(formatter, "{kind} must be a canonical UUIDv7")
            }
            Self::EmptyText { field } | Self::EmptyCollection { field } => {
                write!(formatter, "{field} must not be empty")
            }
            Self::InvalidText { field } => {
                write!(formatter, "{field} contains disallowed control characters")
            }
            Self::InvalidDigest { kind } => {
                write!(formatter, "{kind} must be a canonical sha256 digest")
            }
            Self::InvalidProvenanceKey => formatter.write_str(
                "repository provenance key must be repo-sha256 followed by 64 lowercase hexadecimal characters",
            ),
            Self::InvalidRepositoryRoot => {
                formatter.write_str("repository root must be an absolute normalized UTF-8 path")
            }
            Self::InvalidWorkspaceCursor => formatter.write_str(
                "workspace allocation cursor exceeds the signed 64-bit storage domain",
            ),
            Self::WorkspaceCursorExhausted => {
                formatter.write_str("workspace allocation cursor is exhausted")
            }
            Self::InvalidRelativePath => {
                formatter.write_str("Git path must be a normalized repository-relative UTF-8 path")
            }
            Self::InvalidGitReference => formatter.write_str("Git reference is not canonical"),
            Self::InvalidHierarchyParent { path } => {
                write!(
                    formatter,
                    "path '{path}' does not have its exact typed parent"
                )
            }
            Self::Path(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for ModelError {}

impl From<PathError> for ModelError {
    fn from(error: PathError) -> Self {
        Self::Path(error)
    }
}

macro_rules! uuid_identity {
    ($name:ident, $kind:literal) => {
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            #[must_use]
            pub fn generate() -> Self {
                Self(Uuid::now_v7().to_string())
            }

            pub fn parse(authored: impl Into<String>) -> Result<Self, ModelError> {
                let authored = authored.into();
                let parsed = Uuid::parse_str(&authored)
                    .map_err(|_| ModelError::InvalidIdentity { kind: $kind })?;
                if parsed.get_version_num() != 7 || parsed.to_string() != authored {
                    return Err(ModelError::InvalidIdentity { kind: $kind });
                }
                Ok(Self(authored))
            }

            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str(self.as_str())
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
            where
                D: Deserializer<'de>,
            {
                let authored = String::deserialize(deserializer)?;
                Self::parse(authored).map_err(de::Error::custom)
            }
        }
    };
}

uuid_identity!(WorkspaceId, "workspace identity");
uuid_identity!(WorkspaceIncarnationId, "workspace incarnation identity");
uuid_identity!(EventId, "event identity");
uuid_identity!(EntityId, "entity identity");
uuid_identity!(DocumentId, "document identity");
uuid_identity!(SectionId, "section identity");
uuid_identity!(DocumentRevisionId, "document revision identity");
uuid_identity!(PlanningSnapshotId, "planning snapshot identity");
uuid_identity!(AssignmentId, "assignment identity");
uuid_identity!(VerificationRunId, "verification run identity");
uuid_identity!(FindingId, "finding identity");
uuid_identity!(GitOperationId, "Git operation identity");
uuid_identity!(CommandId, "command identity");
uuid_identity!(RepositoryId, "repository identity");
uuid_identity!(WorktreeId, "worktree identity");
uuid_identity!(GitBasisId, "Git basis identity");
uuid_identity!(GitSpanId, "Git span identity");
uuid_identity!(LifecycleDecisionId, "lifecycle decision identity");

macro_rules! digest_identity {
    ($name:ident, $kind:literal) => {
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            pub fn parse(authored: impl Into<String>) -> Result<Self, ModelError> {
                let authored = authored.into();
                let hex = authored
                    .strip_prefix("sha256:")
                    .ok_or(ModelError::InvalidDigest { kind: $kind })?;
                if hex.len() != 64
                    || !hex
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
                {
                    return Err(ModelError::InvalidDigest { kind: $kind });
                }
                Ok(Self(authored))
            }

            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
            where
                D: Deserializer<'de>,
            {
                let authored = String::deserialize(deserializer)?;
                Self::parse(authored).map_err(de::Error::custom)
            }
        }
    };
}

digest_identity!(ContextDigest, "context digest");
digest_identity!(ContentDigest, "content digest");

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct Title(String);

impl Title {
    pub fn normalize(authored: impl Into<String>) -> Result<Self, ModelError> {
        let normalized = authored.into().trim().to_owned();
        validate_text(&normalized, "title", false)?;
        Ok(Self(normalized))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for Title {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let authored = String::deserialize(deserializer)?;
        let normalized = Self::normalize(authored.clone()).map_err(de::Error::custom)?;
        if normalized.as_str() != authored {
            return Err(de::Error::custom("title is not in normalized form"));
        }
        Ok(normalized)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Body(String);

impl Body {
    pub fn normalize(authored: impl Into<String>) -> Result<Self, ModelError> {
        let normalized = authored.into().replace("\r\n", "\n").replace('\r', "\n");
        validate_text(&normalized, "body", true)?;
        Ok(Self(normalized))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for Body {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let authored = String::deserialize(deserializer)?;
        let normalized = Self::normalize(authored.clone()).map_err(de::Error::custom)?;
        if normalized.as_str() != authored {
            return Err(de::Error::custom("body is not in normalized form"));
        }
        Ok(normalized)
    }
}

fn validate_text(value: &str, field: &'static str, allow_empty: bool) -> Result<(), ModelError> {
    if !allow_empty && value.is_empty() {
        return Err(ModelError::EmptyText { field });
    }
    if value
        .chars()
        .any(|character| character.is_control() && !matches!(character, '\n' | '\t'))
    {
        return Err(ModelError::InvalidText { field });
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct CanonicalRepositoryRoot(String);

impl CanonicalRepositoryRoot {
    pub fn normalize(authored: impl Into<String>) -> Result<Self, ModelError> {
        let authored = authored.into();
        let path = Path::new(&authored);
        if !path.is_absolute() {
            return Err(ModelError::InvalidRepositoryRoot);
        }
        let mut normalized = PathBuf::new();
        for component in path.components() {
            match component {
                Component::ParentDir => return Err(ModelError::InvalidRepositoryRoot),
                Component::CurDir => {}
                Component::Prefix(_) | Component::RootDir | Component::Normal(_) => {
                    normalized.push(component.as_os_str());
                }
            }
        }
        let normalized = normalized
            .into_os_string()
            .into_string()
            .map_err(|_| ModelError::InvalidRepositoryRoot)?;
        if normalized.is_empty() || !Path::new(&normalized).is_absolute() {
            return Err(ModelError::InvalidRepositoryRoot);
        }
        Ok(Self(normalized))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for CanonicalRepositoryRoot {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let authored = String::deserialize(deserializer)?;
        let normalized = Self::normalize(authored.clone()).map_err(de::Error::custom)?;
        if normalized.as_str() != authored {
            return Err(de::Error::custom(
                "repository root is not in canonical lexical form",
            ));
        }
        Ok(normalized)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, JsonSchema)]
#[serde(transparent)]
pub struct WorkspaceProvenanceKey(
    #[schemars(regex(pattern = r"^repo-sha256:[0-9a-f]{64}$"))] String,
);

impl WorkspaceProvenanceKey {
    pub(super) fn for_repository(repository: &CanonicalRepositoryRoot) -> Self {
        Self(format!(
            "repo-{}",
            super::sha256::digest_hex(repository.as_str().as_bytes())
        ))
    }

    pub fn parse(authored: impl Into<String>) -> Result<Self, ModelError> {
        let authored = authored.into();
        let Some(hex) = authored.strip_prefix("repo-sha256:") else {
            return Err(ModelError::InvalidProvenanceKey);
        };
        if hex.len() != 64
            || !hex
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return Err(ModelError::InvalidProvenanceKey);
        }
        Ok(Self(authored))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for WorkspaceProvenanceKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for WorkspaceProvenanceKey {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        Self::parse(String::deserialize(deserializer)?).map_err(de::Error::custom)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct WorkspaceDisplayLabel(String);

impl WorkspaceDisplayLabel {
    pub(super) fn for_repository(
        title: &str,
        repository: &CanonicalRepositoryRoot,
    ) -> Result<Self, ModelError> {
        let title = Title::normalize(title.to_owned())?;
        let digest = super::sha256::digest_hex(repository.as_str().as_bytes());
        let suffix = digest
            .strip_prefix("sha256:")
            .and_then(|hex| hex.get(..12))
            .ok_or(ModelError::InvalidProvenanceKey)?;
        Ok(Self(format!("{}-{suffix}", title.as_str())))
    }

    pub fn parse(authored: impl Into<String>) -> Result<Self, ModelError> {
        Title::normalize(authored).map(|title| Self(title.0))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for WorkspaceDisplayLabel {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for WorkspaceDisplayLabel {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let authored = String::deserialize(deserializer)?;
        let normalized = Self::parse(authored.clone()).map_err(de::Error::custom)?;
        if normalized.as_str() != authored {
            return Err(de::Error::custom(
                "workspace display label is not in normalized form",
            ));
        }
        Ok(normalized)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub(super) struct WorkspaceAllocationCursor(u64);

impl WorkspaceAllocationCursor {
    pub(super) const MAX: u64 = i64::MAX as u64;
    pub(super) const ZERO: Self = Self(0);

    pub(super) fn new(value: u64) -> Result<Self, ModelError> {
        if value > Self::MAX {
            return Err(ModelError::InvalidWorkspaceCursor);
        }
        Ok(Self(value))
    }

    pub(super) fn from_sql(value: i64) -> Result<Self, ModelError> {
        let value = u64::try_from(value).map_err(|_| ModelError::InvalidWorkspaceCursor)?;
        Self::new(value)
    }

    pub(super) fn checked_next(self) -> Result<Self, ModelError> {
        let next = self
            .0
            .checked_add(1)
            .ok_or(ModelError::WorkspaceCursorExhausted)?;
        if next > Self::MAX {
            return Err(ModelError::WorkspaceCursorExhausted);
        }
        Ok(Self(next))
    }

    pub(super) const fn get(self) -> u64 {
        self.0
    }

    pub(super) const fn as_sql(self) -> i64 {
        self.0 as i64
    }
}

impl<'de> Deserialize<'de> for WorkspaceAllocationCursor {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        Self::new(u64::deserialize(deserializer)?).map_err(de::Error::custom)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct FrozenWorkspaceAuthority {
    pub(super) workspace_id: WorkspaceId,
    pub(super) incarnation: WorkspaceIncarnationId,
    pub(super) provenance_key: WorkspaceProvenanceKey,
    pub(super) canonical_repository: CanonicalRepositoryRoot,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct FrozenCoordinatorAuthority {
    pub(super) assignment_id: AssignmentId,
    pub(super) assignment_path: HierarchyPath,
    pub(super) generation: u64,
    pub(super) role: CoordinationRole,
    pub(super) action: String,
    pub(super) stage: LifecycleStage,
    pub(super) actor: FrozenWorkspaceAuthority,
    pub(super) target: FrozenWorkspaceAuthority,
    pub(super) target_project_id: EntityId,
    pub(super) authorized_scope_id: EntityId,
    pub(super) planning_snapshot_id: PlanningSnapshotId,
    pub(super) planning_snapshot_digest: ContentDigest,
    pub(super) repository_basis_digest: ContentDigest,
    pub(super) prompt_basis_digest: ContextDigest,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CoordinatorCreateAuthorization {
    pub(super) frozen: FrozenCoordinatorAuthority,
    pub(super) context_digest: ContextDigest,
    pub(super) parent_path: HierarchyPath,
    pub(super) parent_entity_id: EntityId,
    pub(super) expected_cursor: WorkspaceAllocationCursor,
}

impl CoordinatorCreateAuthorization {
    #[cfg(test)]
    pub(super) const fn actor(&self) -> &FrozenWorkspaceAuthority {
        &self.frozen.actor
    }

    #[cfg(test)]
    pub(super) const fn target(&self) -> &FrozenWorkspaceAuthority {
        &self.frozen.target
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct RepositoryRelativePath(String);

impl RepositoryRelativePath {
    pub fn normalize(authored: impl Into<String>) -> Result<Self, ModelError> {
        let authored = authored.into();
        let path = Path::new(&authored);
        if authored.is_empty()
            || path.is_absolute()
            || authored != path.to_string_lossy()
            || path.components().any(|component| {
                matches!(
                    component,
                    Component::CurDir | Component::ParentDir | Component::RootDir
                )
            })
        {
            return Err(ModelError::InvalidRelativePath);
        }
        Ok(Self(authored))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for RepositoryRelativePath {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let authored = String::deserialize(deserializer)?;
        Self::normalize(authored).map_err(de::Error::custom)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct GitReference(String);

impl GitReference {
    pub fn normalize(authored: impl Into<String>) -> Result<Self, ModelError> {
        let authored = authored.into();
        if authored.is_empty()
            || authored.starts_with('/')
            || authored.ends_with('/')
            || authored.ends_with('.')
            || Path::new(&authored)
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("lock"))
            || authored.contains("..")
            || authored.contains("@{")
            || authored
                .chars()
                .any(|character| character.is_control() || " ~^:?*[\\".contains(character))
        {
            return Err(ModelError::InvalidGitReference);
        }
        Ok(Self(authored))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for GitReference {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let authored = String::deserialize(deserializer)?;
        Self::normalize(authored).map_err(de::Error::custom)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub enum GitObjectId {
    Sha1(String),
    Sha256(String),
}

impl GitObjectId {
    pub fn parse(authored: impl Into<String>) -> Result<Self, ModelError> {
        let authored = authored.into();
        if !authored
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return Err(ModelError::InvalidDigest {
                kind: "Git object identity",
            });
        }
        match authored.len() {
            40 => Ok(Self::Sha1(authored)),
            64 => Ok(Self::Sha256(authored)),
            _ => Err(ModelError::InvalidDigest {
                kind: "Git object identity",
            }),
        }
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Sha1(value) | Self::Sha256(value) => value,
        }
    }
}

impl<'de> Deserialize<'de> for GitObjectId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        enum AuthoredGitObjectId {
            Sha1(String),
            Sha256(String),
        }

        let authored = AuthoredGitObjectId::deserialize(deserializer)?;
        let (expected_sha1, value) = match authored {
            AuthoredGitObjectId::Sha1(value) => (true, value),
            AuthoredGitObjectId::Sha256(value) => (false, value),
        };
        let parsed = Self::parse(value).map_err(de::Error::custom)?;
        if matches!(parsed, Self::Sha1(_)) != expected_sha1 {
            return Err(de::Error::custom(
                "Git object identity variant does not match its digest length",
            ));
        }
        Ok(parsed)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SectionKind {
    Purpose,
    Objective,
    Scope,
    Constraint,
    Acceptance,
    Evidence,
    Dependency,
    ReturnContract,
    Narrative,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CoordinationRole {
    Coordinator,
    Worker,
    Reviewer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionKind {
    Author,
    Implement,
    Review,
    Verify,
    Generate,
    Publish,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FindingSeverity {
    Low,
    Medium,
    High,
    Critical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CargoOperation {
    Build,
    Check,
    Clippy,
    Test,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GeneratedPlansMode {
    Verify,
    Preview,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GitIntegrityOperation {
    Ancestry,
    ObjectConnectivity,
    WorktreeScope,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GitObjectFormat {
    Sha1,
    Sha256,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LifecycleStage {
    Directive,
    AuthoredPlanning,
    PlanningReview,
    Implementation,
    TaskReview,
    HolisticCycleReview,
    InitiativeSprawlReview,
    SemverClassification,
    GeneratedPlanningSnapshot,
    AuthorizedPublication,
    Complete,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthoredCreateWorkspace {
    pub command_id: String,
    pub workspace_id: String,
    pub title: String,
    pub workspace_key: String,
    pub incarnation: String,
    pub canonical_repository: String,
    pub expected_workspace_sequence: u64,
}

impl AuthoredCreateWorkspace {
    pub fn normalize(self) -> Result<NormalizedCreateWorkspace, ModelError> {
        Ok(NormalizedCreateWorkspace {
            command_id: CommandId::parse(self.command_id)?,
            workspace_id: WorkspaceId::parse(self.workspace_id)?,
            title: Title::normalize(self.title)?,
            workspace_key: WorkspaceDisplayLabel::parse(self.workspace_key)?,
            incarnation: WorkspaceIncarnationId::parse(self.incarnation)?,
            canonical_repository: CanonicalRepositoryRoot::normalize(self.canonical_repository)?,
            expected_workspace_sequence: self.expected_workspace_sequence,
        })
    }

    #[cfg(test)]
    pub(crate) fn for_test(
        command_id: &CommandId,
        workspace_id: &WorkspaceId,
        title: impl Into<String>,
    ) -> Self {
        Self::for_test_repository(
            command_id,
            workspace_id,
            title,
            format!("test-{}", workspace_id.as_str()),
            format!("/test/repositories/{}", workspace_id.as_str()),
        )
    }

    #[cfg(test)]
    pub(crate) fn for_test_repository(
        command_id: &CommandId,
        workspace_id: &WorkspaceId,
        title: impl Into<String>,
        workspace_key: impl Into<String>,
        canonical_repository: impl Into<String>,
    ) -> Self {
        Self {
            command_id: command_id.to_string(),
            workspace_id: workspace_id.to_string(),
            title: title.into(),
            workspace_key: workspace_key.into(),
            incarnation: workspace_id.to_string(),
            canonical_repository: canonical_repository.into(),
            expected_workspace_sequence: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NormalizedCreateWorkspace {
    command_id: CommandId,
    workspace_id: WorkspaceId,
    title: Title,
    workspace_key: WorkspaceDisplayLabel,
    incarnation: WorkspaceIncarnationId,
    canonical_repository: CanonicalRepositoryRoot,
    expected_workspace_sequence: u64,
}

impl NormalizedCreateWorkspace {
    #[must_use]
    pub const fn workspace_id(&self) -> &WorkspaceId {
        &self.workspace_id
    }

    #[must_use]
    pub const fn title(&self) -> &Title {
        &self.title
    }

    #[must_use]
    pub const fn workspace_key(&self) -> &WorkspaceDisplayLabel {
        &self.workspace_key
    }

    #[must_use]
    pub const fn incarnation(&self) -> &WorkspaceIncarnationId {
        &self.incarnation
    }

    #[must_use]
    pub const fn canonical_repository(&self) -> &CanonicalRepositoryRoot {
        &self.canonical_repository
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthoredRegisterProject {
    pub command_id: String,
    pub workspace_id: String,
    pub expected_workspace_sequence: u64,
    pub path: String,
    pub title: String,
    pub repository_root: String,
}

impl AuthoredRegisterProject {
    pub fn normalize(self) -> Result<NormalizedRegisterProject, ModelError> {
        let path = HierarchyPath::parse(&self.path)?;
        if path.kind() != EntityKind::Project {
            return Err(ModelError::InvalidHierarchyParent { path });
        }
        Ok(NormalizedRegisterProject {
            command_id: CommandId::parse(self.command_id)?,
            workspace_id: WorkspaceId::parse(self.workspace_id)?,
            expected_workspace_sequence: self.expected_workspace_sequence,
            path,
            title: Title::normalize(self.title)?,
            repository_root: CanonicalRepositoryRoot::normalize(self.repository_root)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NormalizedRegisterProject {
    command_id: CommandId,
    workspace_id: WorkspaceId,
    expected_workspace_sequence: u64,
    path: HierarchyPath,
    title: Title,
    repository_root: CanonicalRepositoryRoot,
}

impl NormalizedRegisterProject {
    #[must_use]
    pub const fn workspace_id(&self) -> &WorkspaceId {
        &self.workspace_id
    }

    #[must_use]
    pub const fn path(&self) -> &HierarchyPath {
        &self.path
    }

    #[must_use]
    pub const fn title(&self) -> &Title {
        &self.title
    }

    #[must_use]
    pub const fn repository_root(&self) -> &CanonicalRepositoryRoot {
        &self.repository_root
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
pub enum NormalizedCommand {
    CreateWorkspace(NormalizedCreateWorkspace),
    RegisterProject(NormalizedRegisterProject),
    CreateEntity(NormalizedCreateEntity),
    EditDocument(NormalizedEditDocument),
    PublishRevision(NormalizedPublishRevision),
    PublishSnapshot(NormalizedPublishSnapshot),
    RecordFinding(NormalizedRecordFinding),
    BootstrapImport(NormalizedBootstrapImport),
}

impl NormalizedCommand {
    #[must_use]
    pub const fn command_id(&self) -> &CommandId {
        match self {
            Self::CreateWorkspace(command) => &command.command_id,
            Self::RegisterProject(command) => &command.command_id,
            Self::CreateEntity(command) => command.command_id(),
            Self::EditDocument(command) => command.command_id(),
            Self::PublishRevision(command) => command.command_id(),
            Self::PublishSnapshot(command) => command.command_id(),
            Self::RecordFinding(command) => command.command_id(),
            Self::BootstrapImport(command) => command.command_id(),
        }
    }

    #[must_use]
    pub const fn workspace_id(&self) -> &WorkspaceId {
        match self {
            Self::CreateWorkspace(command) => &command.workspace_id,
            Self::RegisterProject(command) => &command.workspace_id,
            Self::CreateEntity(command) => command.workspace_id(),
            Self::EditDocument(command) => command.workspace_id(),
            Self::PublishRevision(command) => command.workspace_id(),
            Self::PublishSnapshot(command) => command.workspace_id(),
            Self::RecordFinding(command) => command.workspace_id(),
            Self::BootstrapImport(command) => command.workspace_id(),
        }
    }

    #[must_use]
    pub const fn expected_workspace_sequence(&self) -> u64 {
        match self {
            Self::CreateWorkspace(command) => command.expected_workspace_sequence,
            Self::RegisterProject(command) => command.expected_workspace_sequence,
            Self::CreateEntity(command) => command.expected_workspace_sequence(),
            Self::EditDocument(command) => command.expected_workspace_sequence(),
            Self::PublishRevision(command) => command.expected_workspace_sequence(),
            Self::PublishSnapshot(command) => command.expected_workspace_sequence(),
            Self::RecordFinding(command) => command.expected_workspace_sequence(),
            Self::BootstrapImport(command) => command.expected_workspace_sequence(),
        }
    }
}
