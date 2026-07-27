use std::{
    collections::{HashMap, HashSet},
    fmt,
    path::{Component, Path, PathBuf},
};

use serde::{Deserialize, Deserializer, Serialize, de};
use uuid::Uuid;

use super::{
    bootstrap::NormalizedBootstrapImport,
    document::{
        NormalizedCreateEntity, NormalizedEditDocument, NormalizedPublishRevision,
        NormalizedPublishSnapshot, NormalizedRecordFinding,
    },
    path::{EntityKind, HierarchyPath, PathError, RevisionPath},
};

#[derive(Debug)]
pub enum ModelError {
    InvalidIdentity {
        kind: &'static str,
    },
    EmptyText {
        field: &'static str,
    },
    InvalidText {
        field: &'static str,
    },
    InvalidDigest {
        kind: &'static str,
    },
    InvalidRepositoryRoot,
    InvalidRelativePath,
    InvalidGitReference,
    InvalidHierarchyParent {
        path: HierarchyPath,
    },
    DuplicateIdentity {
        kind: &'static str,
    },
    DuplicateOrdinal,
    UnknownSectionParent,
    SectionCycle,
    ArchivedSectionHasActiveChild,
    RevisionOwnerMismatch,
    SnapshotScopeMismatch,
    InvalidTransition {
        from: AssignmentState,
        to: AssignmentState,
    },
    EmptyCollection {
        field: &'static str,
    },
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
            Self::InvalidRepositoryRoot => {
                formatter.write_str("repository root must be an absolute normalized UTF-8 path")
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
            Self::DuplicateIdentity { kind } => write!(formatter, "duplicate {kind} identity"),
            Self::DuplicateOrdinal => formatter.write_str("sibling ordinals must be unique"),
            Self::UnknownSectionParent => {
                formatter.write_str("section parent must exist in the same document")
            }
            Self::SectionCycle => {
                formatter.write_str("section parent relationships must be acyclic")
            }
            Self::ArchivedSectionHasActiveChild => {
                formatter.write_str("an archived section cannot parent an active section")
            }
            Self::RevisionOwnerMismatch => {
                formatter.write_str("revision path must address the owning document exactly")
            }
            Self::SnapshotScopeMismatch => formatter
                .write_str("snapshot revisions must belong to the selected hierarchy scope"),
            Self::InvalidTransition { from, to } => {
                write!(
                    formatter,
                    "assignment cannot transition from {from:?} to {to:?}"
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
                formatter.write_str(&self.0)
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
uuid_identity!(VersionDecisionId, "version decision identity");
uuid_identity!(VerificationDefinitionId, "verification definition identity");
uuid_identity!(VerificationEvidenceId, "verification evidence identity");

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub struct Ordinal(u32);

impl Ordinal {
    pub fn new(value: u32) -> Result<Self, ModelError> {
        if value == 0 {
            return Err(ModelError::DuplicateOrdinal);
        }
        Ok(Self(value))
    }

    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

impl<'de> Deserialize<'de> for Ordinal {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        Self::new(u32::deserialize(deserializer)?).map_err(de::Error::custom)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HierarchyEntity {
    id: EntityId,
    path: HierarchyPath,
    parent_id: Option<EntityId>,
    document_id: DocumentId,
    title: Title,
}

impl HierarchyEntity {
    pub fn create(
        id: EntityId,
        path: HierarchyPath,
        parent: Option<&Self>,
        document_id: DocumentId,
        title: Title,
    ) -> Result<Self, ModelError> {
        let valid_parent = match (&path, parent) {
            (HierarchyPath::Project { .. }, None) => true,
            (_, Some(parent)) => {
                path.kind().parent() == Some(parent.path.kind())
                    && path.parent().as_ref() == Some(&parent.path)
            }
            _ => false,
        };
        if !valid_parent {
            return Err(ModelError::InvalidHierarchyParent { path });
        }
        Ok(Self {
            id,
            path,
            parent_id: parent.map(|entity| entity.id.clone()),
            document_id,
            title,
        })
    }

    #[must_use]
    pub const fn path(&self) -> &HierarchyPath {
        &self.path
    }

    #[must_use]
    pub const fn id(&self) -> &EntityId {
        &self.id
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DocumentSection {
    id: SectionId,
    parent_id: Option<SectionId>,
    ordinal: Ordinal,
    heading: Title,
    body: Body,
    kind: SectionKind,
    archived: bool,
    last_sequence: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SectionPlacement {
    parent_id: Option<SectionId>,
    ordinal: Ordinal,
}

impl SectionPlacement {
    #[must_use]
    pub const fn new(parent_id: Option<SectionId>, ordinal: Ordinal) -> Self {
        Self { parent_id, ordinal }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SectionContent {
    heading: Title,
    body: Body,
    kind: SectionKind,
}

impl SectionContent {
    #[must_use]
    pub const fn new(heading: Title, body: Body, kind: SectionKind) -> Self {
        Self {
            heading,
            body,
            kind,
        }
    }
}

impl DocumentSection {
    #[must_use]
    pub fn create(
        id: SectionId,
        placement: SectionPlacement,
        content: SectionContent,
        archived: bool,
        last_sequence: u64,
    ) -> Self {
        Self {
            id,
            parent_id: placement.parent_id,
            ordinal: placement.ordinal,
            heading: content.heading,
            body: content.body,
            kind: content.kind,
            archived,
            last_sequence,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StructuredDocument {
    id: DocumentId,
    entity_id: EntityId,
    path: HierarchyPath,
    title: Title,
    generation: u64,
    sections: Vec<DocumentSection>,
}

impl StructuredDocument {
    pub fn create(
        id: DocumentId,
        entity_id: EntityId,
        path: HierarchyPath,
        title: Title,
        generation: u64,
        sections: Vec<DocumentSection>,
    ) -> Result<Self, ModelError> {
        validate_sections(&sections)?;
        Ok(Self {
            id,
            entity_id,
            path,
            title,
            generation,
            sections,
        })
    }
}

fn validate_sections(sections: &[DocumentSection]) -> Result<(), ModelError> {
    let by_id = sections
        .iter()
        .map(|section| (&section.id, section))
        .collect::<HashMap<_, _>>();
    if by_id.len() != sections.len() {
        return Err(ModelError::DuplicateIdentity { kind: "section" });
    }
    let mut sibling_ordinals = HashSet::new();
    for section in sections {
        if !sibling_ordinals.insert((section.parent_id.as_ref(), section.ordinal)) {
            return Err(ModelError::DuplicateOrdinal);
        }
        if let Some(parent_id) = &section.parent_id {
            let parent = by_id
                .get(parent_id)
                .ok_or(ModelError::UnknownSectionParent)?;
            if parent.archived && !section.archived {
                return Err(ModelError::ArchivedSectionHasActiveChild);
            }
            let mut cursor = Some(parent_id);
            let mut visited = HashSet::new();
            while let Some(id) = cursor {
                if id == &section.id || !visited.insert(id) {
                    return Err(ModelError::SectionCycle);
                }
                cursor = by_id
                    .get(id)
                    .and_then(|candidate| candidate.parent_id.as_ref());
            }
        }
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RevisionSection {
    section: DocumentSection,
}

impl RevisionSection {
    #[must_use]
    pub fn from_section(section: DocumentSection) -> Self {
        Self { section }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DocumentRevision {
    id: DocumentRevisionId,
    document_id: DocumentId,
    path: RevisionPath,
    entity_id: EntityId,
    title: Title,
    digest: ContentDigest,
    sections: Vec<RevisionSection>,
}

impl DocumentRevision {
    pub fn publish(
        id: DocumentRevisionId,
        document: &StructuredDocument,
        path: RevisionPath,
        digest: ContentDigest,
    ) -> Result<Self, ModelError> {
        if path.document() != &document.path {
            return Err(ModelError::RevisionOwnerMismatch);
        }
        Ok(Self {
            id,
            document_id: document.id.clone(),
            path,
            entity_id: document.entity_id.clone(),
            title: document.title.clone(),
            digest,
            sections: document
                .sections
                .iter()
                .cloned()
                .map(RevisionSection::from_section)
                .collect(),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PlanningSnapshot {
    id: PlanningSnapshotId,
    scope: HierarchyPath,
    revisions: Vec<DocumentRevisionId>,
    digest: ContentDigest,
}

impl PlanningSnapshot {
    pub fn publish(
        id: PlanningSnapshotId,
        scope: HierarchyPath,
        revisions: Vec<&DocumentRevision>,
        digest: ContentDigest,
    ) -> Result<Self, ModelError> {
        if revisions.is_empty() {
            return Err(ModelError::EmptyCollection {
                field: "snapshot revisions",
            });
        }
        let mut ids = HashSet::new();
        for revision in &revisions {
            let path = revision.path.document();
            if path != &scope && !path.is_descendant_of(&scope) {
                return Err(ModelError::SnapshotScopeMismatch);
            }
            if !ids.insert(revision.id.clone()) {
                return Err(ModelError::DuplicateIdentity {
                    kind: "document revision",
                });
            }
        }
        Ok(Self {
            id,
            scope,
            revisions: revisions
                .into_iter()
                .map(|revision| revision.id.clone())
                .collect(),
            digest,
        })
    }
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
pub enum AssignmentState {
    Pending,
    CheckedOut,
    Blocked,
    Completed,
    Accepted,
    Returned,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Assignment {
    id: AssignmentId,
    target: HierarchyPath,
    generation: u64,
    role: CoordinationRole,
    action: ActionKind,
    state: AssignmentState,
    context_digest: ContextDigest,
    planning_snapshot_id: PlanningSnapshotId,
    git_basis_id: GitBasisId,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AssignmentContext {
    context_digest: ContextDigest,
    planning_snapshot_id: PlanningSnapshotId,
    git_basis_id: GitBasisId,
}

impl AssignmentContext {
    #[must_use]
    pub const fn new(
        context_digest: ContextDigest,
        planning_snapshot_id: PlanningSnapshotId,
        git_basis_id: GitBasisId,
    ) -> Self {
        Self {
            context_digest,
            planning_snapshot_id,
            git_basis_id,
        }
    }
}

impl Assignment {
    #[must_use]
    pub fn create(
        id: AssignmentId,
        target: HierarchyPath,
        generation: u64,
        role: CoordinationRole,
        action: ActionKind,
        context: AssignmentContext,
    ) -> Self {
        Self {
            id,
            target,
            generation,
            role,
            action,
            state: AssignmentState::Pending,
            context_digest: context.context_digest,
            planning_snapshot_id: context.planning_snapshot_id,
            git_basis_id: context.git_basis_id,
        }
    }

    pub fn transition(&mut self, to: AssignmentState) -> Result<(), ModelError> {
        let allowed = matches!(
            (self.state, to),
            (
                AssignmentState::Pending | AssignmentState::Blocked | AssignmentState::Completed,
                AssignmentState::CheckedOut,
            ) | (
                AssignmentState::CheckedOut,
                AssignmentState::Blocked | AssignmentState::Completed | AssignmentState::Returned,
            ) | (AssignmentState::Blocked, AssignmentState::Returned)
                | (AssignmentState::Completed, AssignmentState::Accepted)
        );
        if !allowed {
            return Err(ModelError::InvalidTransition {
                from: self.state,
                to,
            });
        }
        self.state = to;
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AssignmentDependency {
    assignment_id: AssignmentId,
    depends_on: AssignmentId,
}

impl AssignmentDependency {
    pub fn create(
        assignment_id: AssignmentId,
        depends_on: AssignmentId,
    ) -> Result<Self, ModelError> {
        if assignment_id == depends_on {
            return Err(ModelError::DuplicateIdentity {
                kind: "self dependency",
            });
        }
        Ok(Self {
            assignment_id,
            depends_on,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FindingKind {
    Planning,
    Implementation,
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
pub enum FindingDisposition {
    Open,
    Resolved,
    Rejected,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Finding {
    id: FindingId,
    kind: FindingKind,
    snapshot_id: Option<PlanningSnapshotId>,
    revision_id: Option<DocumentRevisionId>,
    section_id: Option<SectionId>,
    assignment_id: Option<AssignmentId>,
    severity: FindingSeverity,
    summary: Title,
    detail: Body,
    disposition: FindingDisposition,
    recorded_sequence: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckDisposition {
    Required,
    Advisory,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum VerificationProvider {
    Cargo {
        operation: CargoOperation,
        target: CargoTarget,
    },
    Rustfmt {
        edition: RustEdition,
    },
    RepositoryTask {
        executable: RepositoryRelativePath,
        arguments: Vec<String>,
    },
    GeneratedPlans {
        project: HierarchyPath,
        mode: GeneratedPlansMode,
    },
    GitIntegrity {
        operation: GitIntegrityOperation,
    },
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
pub enum CargoTarget {
    AllTargets,
    Library,
    Binary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RustEdition {
    #[serde(rename = "2021")]
    Rust2021,
    #[serde(rename = "2024")]
    Rust2024,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct VerificationDefinition {
    id: VerificationDefinitionId,
    stable_name: Title,
    provider: VerificationProvider,
    roles: Vec<CoordinationRole>,
    stages: Vec<LifecycleStage>,
    disposition: CheckDisposition,
    timeout_ms: u64,
    output_limit_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerificationVerdict {
    Passed,
    Failed,
    TimedOut,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct VerificationEvidence {
    id: VerificationEvidenceId,
    run_id: VerificationRunId,
    definition_id: VerificationDefinitionId,
    repository_basis: GitBasisId,
    verdict: VerificationVerdict,
    output_digest: ContentDigest,
    observed_sequence: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GitObjectFormat {
    Sha1,
    Sha256,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Repository {
    id: RepositoryId,
    workspace_id: WorkspaceId,
    canonical_root: CanonicalRepositoryRoot,
    object_format: GitObjectFormat,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Worktree {
    id: WorktreeId,
    repository_id: RepositoryId,
    canonical_root: CanonicalRepositoryRoot,
    git_directory: CanonicalRepositoryRoot,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GitBasis {
    id: GitBasisId,
    repository_id: RepositoryId,
    worktree_id: WorktreeId,
    head_reference: GitReference,
    base_commit: GitObjectId,
    base_tree: GitObjectId,
    status_digest: ContentDigest,
    check_set_digest: ContentDigest,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GitCommit {
    object_id: GitObjectId,
    tree_id: GitObjectId,
    parents: Vec<GitObjectId>,
    changed_paths: Vec<RepositoryRelativePath>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GitSpan {
    id: GitSpanId,
    basis_id: GitBasisId,
    head: GitObjectId,
    commits: Vec<GitCommit>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GitOperationState {
    Prepared,
    GitCommitted,
    Recorded,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GitOperationKind {
    GeneratedPlans,
    Publication,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GitOperation {
    id: GitOperationId,
    project_path: HierarchyPath,
    kind: GitOperationKind,
    state: GitOperationState,
    prepared_digest: ContentDigest,
    expected_head: GitObjectId,
    resulting_commit: Option<GitObjectId>,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LifecycleDecision {
    id: LifecycleDecisionId,
    project_path: HierarchyPath,
    from: LifecycleStage,
    to: LifecycleStage,
    basis_digest: ContextDigest,
    recorded_sequence: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VersionClassification {
    Major,
    Minor,
    Patch,
    None,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct VersionDecision {
    id: VersionDecisionId,
    initiative_path: HierarchyPath,
    classification: VersionClassification,
    package_version: Title,
    evidence_digest: ContentDigest,
    recorded_sequence: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DomainEventKind {
    WorkspaceCreated,
    ProjectRegistered,
    DocumentEdited,
    RevisionPublished,
    SnapshotPublished,
    AssignmentTransitioned,
    FindingRecorded,
    VerificationRecorded,
    GitOperationTransitioned,
    LifecycleDecided,
    VersionDecided,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DomainEvent {
    sequence: u64,
    workspace_sequence: u64,
    command_id: CommandId,
    workspace_id: WorkspaceId,
    kind: DomainEventKind,
    subject: HierarchyPath,
    payload_digest: ContentDigest,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectionMetadata {
    workspace_id: WorkspaceId,
    last_workspace_sequence: u64,
    last_event_sequence: u64,
    schema_identity: Title,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthoredCreateWorkspace {
    pub command_id: String,
    pub workspace_id: String,
    pub title: String,
    pub expected_workspace_sequence: u64,
}

impl AuthoredCreateWorkspace {
    pub fn normalize(self) -> Result<NormalizedCreateWorkspace, ModelError> {
        Ok(NormalizedCreateWorkspace {
            command_id: CommandId::parse(self.command_id)?,
            workspace_id: WorkspaceId::parse(self.workspace_id)?,
            title: Title::normalize(self.title)?,
            expected_workspace_sequence: self.expected_workspace_sequence,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NormalizedCreateWorkspace {
    command_id: CommandId,
    workspace_id: WorkspaceId,
    title: Title,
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
