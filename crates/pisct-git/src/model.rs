use std::{fmt, path::PathBuf, str::FromStr};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

const MAX_INTRINSIC_PATH_BYTES: usize = u16::MAX as usize;

/// Git object hash format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObjectFormat {
    Sha1,
    Sha256,
}

impl ObjectFormat {
    pub const fn hex_len(self) -> usize {
        match self {
            Self::Sha1 => 40,
            Self::Sha256 => 64,
        }
    }

    pub(crate) fn from_gix(kind: gix::hash::Kind) -> Result<Self, String> {
        match kind {
            gix::hash::Kind::Sha1 => Ok(Self::Sha1),
            gix::hash::Kind::Sha256 => Ok(Self::Sha256),
            _ => Err(format!("unsupported Git object format '{kind}'")),
        }
    }
}

/// A complete, canonical Git object ID.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ObjectId {
    format: ObjectFormat,
    hex: String,
}

impl ObjectId {
    pub fn parse(value: impl Into<String>) -> Result<Self, String> {
        let hex = value.into();
        let format = match hex.len() {
            40 => ObjectFormat::Sha1,
            64 => ObjectFormat::Sha256,
            length => {
                return Err(format!(
                    "object ID has {length} hexadecimal characters, expected 40 or 64"
                ));
            }
        };
        if !hex
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return Err("object ID must be complete lowercase hexadecimal".to_owned());
        }
        if hex.bytes().all(|byte| byte == b'0') {
            return Err("null object IDs are not evidence".to_owned());
        }
        gix::hash::ObjectId::from_hex(hex.as_bytes()).map_err(|error| error.to_string())?;
        Ok(Self { format, hex })
    }

    pub const fn format(&self) -> ObjectFormat {
        self.format
    }
    pub fn as_str(&self) -> &str {
        &self.hex
    }

    pub(crate) fn from_gix(value: gix::hash::ObjectId) -> Result<Self, String> {
        Self::parse(value.to_string())
    }

    pub(crate) fn to_gix(&self) -> Result<gix::hash::ObjectId, String> {
        gix::hash::ObjectId::from_hex(self.hex.as_bytes()).map_err(|error| error.to_string())
    }
}

impl fmt::Display for ObjectId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.hex)
    }
}

impl FromStr for ObjectId {
    type Err = String;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value)
    }
}

impl Serialize for ObjectId {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ObjectId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        Self::parse(String::deserialize(deserializer)?).map_err(de::Error::custom)
    }
}

/// A canonical SHA-256 evidence digest.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EvidenceDigest(String);

impl EvidenceDigest {
    pub fn parse(value: impl Into<String>) -> Result<Self, String> {
        let value = value.into();
        if value.len() != 64
            || !value
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return Err("evidence digest must be 64 lowercase hexadecimal characters".to_owned());
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub(crate) fn from_bytes(bytes: &[u8]) -> Self {
        let mut hasher = gix::hash::hasher(gix::hash::Kind::Sha256);
        hasher.update(bytes);
        let value = hasher
            .try_finalize()
            .expect("SHA-256 hashing is infallible");
        Self(value.to_string())
    }
}

impl fmt::Display for EvidenceDigest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl Serialize for EvidenceDigest {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for EvidenceDigest {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        Self::parse(String::deserialize(deserializer)?).map_err(de::Error::custom)
    }
}

/// An exact UTF-8 path relative to a repository worktree.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RepoPath(String);

impl RepoPath {
    pub fn parse(value: impl Into<String>) -> Result<Self, String> {
        let value = value.into();
        if value.is_empty() {
            return Err("repository path cannot be empty".to_owned());
        }
        if value.len() > MAX_INTRINSIC_PATH_BYTES {
            return Err("repository path is too long".to_owned());
        }
        if value.starts_with('/')
            || value.ends_with('/')
            || value.contains('\\')
            || value.contains('\0')
        {
            return Err(
                "repository path must be a canonical slash-separated relative path".to_owned(),
            );
        }
        for segment in value.split('/') {
            if segment.is_empty() || matches!(segment, "." | "..") {
                return Err("repository path contains a noncanonical component".to_owned());
            }
            let mut native_components = std::path::Path::new(segment).components();
            if !matches!(
                native_components.next(),
                Some(std::path::Component::Normal(_))
            ) || native_components.next().is_some()
            {
                return Err("repository path component changes native path authority".to_owned());
            }
            if segment.eq_ignore_ascii_case(".git") {
                return Err("repository path identifies Git administrative metadata".to_owned());
            }
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for RepoPath {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl FromStr for RepoPath {
    type Err = String;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value)
    }
}

impl Serialize for RepoPath {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for RepoPath {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        Self::parse(String::deserialize(deserializer)?).map_err(de::Error::custom)
    }
}

/// A complete, validated Git reference name.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ReferenceName(String);

impl ReferenceName {
    pub fn parse(value: impl Into<String>) -> Result<Self, String> {
        let value = value.into();
        if !value.starts_with("refs/") {
            return Err("reference name must be complete and start with 'refs/'".to_owned());
        }
        gix::refs::FullName::try_from(value.as_str()).map_err(|error| error.to_string())?;
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ReferenceName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl Serialize for ReferenceName {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ReferenceName {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        Self::parse(String::deserialize(deserializer)?).map_err(de::Error::custom)
    }
}

/// Stable repository and worktree identity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RepositoryIdentityWire")]
pub struct RepositoryIdentity {
    repository_directory: PathBuf,
    worktree_root: PathBuf,
    git_directory: PathBuf,
    object_format: ObjectFormat,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RepositoryIdentityWire {
    repository_directory: PathBuf,
    worktree_root: PathBuf,
    git_directory: PathBuf,
    object_format: ObjectFormat,
}

impl TryFrom<RepositoryIdentityWire> for RepositoryIdentity {
    type Error = String;
    fn try_from(value: RepositoryIdentityWire) -> Result<Self, Self::Error> {
        Self::new(
            value.repository_directory,
            value.worktree_root,
            value.git_directory,
            value.object_format,
        )
    }
}

impl RepositoryIdentity {
    pub(crate) fn new(
        repository_directory: PathBuf,
        worktree_root: PathBuf,
        git_directory: PathBuf,
        object_format: ObjectFormat,
    ) -> Result<Self, String> {
        validate_absolute_path(&repository_directory, "repository directory")?;
        validate_absolute_path(&worktree_root, "worktree root")?;
        validate_absolute_path(&git_directory, "Git directory")?;
        Ok(Self {
            repository_directory,
            worktree_root,
            git_directory,
            object_format,
        })
    }

    pub fn repository_directory(&self) -> &std::path::Path {
        &self.repository_directory
    }
    pub fn worktree_root(&self) -> &std::path::Path {
        &self.worktree_root
    }
    pub fn git_directory(&self) -> &std::path::Path {
        &self.git_directory
    }
    pub const fn object_format(&self) -> ObjectFormat {
        self.object_format
    }
}

/// Symbolic, commit-bearing HEAD evidence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "HeadObservationWire")]
pub struct HeadObservation {
    reference: ReferenceName,
    commit: ObjectId,
    tree: ObjectId,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HeadObservationWire {
    reference: ReferenceName,
    commit: ObjectId,
    tree: ObjectId,
}

impl TryFrom<HeadObservationWire> for HeadObservation {
    type Error = String;
    fn try_from(value: HeadObservationWire) -> Result<Self, Self::Error> {
        Self::new(value.reference, value.commit, value.tree)
    }
}

impl HeadObservation {
    pub(crate) fn new(
        reference: ReferenceName,
        commit: ObjectId,
        tree: ObjectId,
    ) -> Result<Self, String> {
        if commit.format() != tree.format() {
            return Err("HEAD commit and tree use different object formats".to_owned());
        }
        Ok(Self {
            reference,
            commit,
            tree,
        })
    }
    pub const fn reference(&self) -> &ReferenceName {
        &self.reference
    }
    pub const fn commit(&self) -> &ObjectId {
        &self.commit
    }
    pub const fn tree(&self) -> &ObjectId {
        &self.tree
    }
}

/// A stable status classification for either the index or worktree plane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatusState {
    Added,
    Modified,
    Removed,
    TypeChanged,
    Conflict,
    IntentToAdd,
}

/// One canonical dirty-status entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "StatusEntryWire")]
pub struct StatusEntry {
    path: RepoPath,
    index: Option<StatusState>,
    index_digest: Option<EvidenceDigest>,
    worktree: Option<StatusState>,
    worktree_digest: Option<EvidenceDigest>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StatusEntryWire {
    path: RepoPath,
    index: Option<StatusState>,
    index_digest: Option<EvidenceDigest>,
    worktree: Option<StatusState>,
    worktree_digest: Option<EvidenceDigest>,
}

impl TryFrom<StatusEntryWire> for StatusEntry {
    type Error = String;
    fn try_from(value: StatusEntryWire) -> Result<Self, Self::Error> {
        Self::new(
            value.path,
            value.index,
            value.index_digest,
            value.worktree,
            value.worktree_digest,
        )
    }
}

impl StatusEntry {
    pub(crate) fn new(
        path: RepoPath,
        index: Option<StatusState>,
        index_digest: Option<EvidenceDigest>,
        worktree: Option<StatusState>,
        worktree_digest: Option<EvidenceDigest>,
    ) -> Result<Self, String> {
        if index.is_none() && worktree.is_none() {
            return Err("status entry must identify a changed plane".to_owned());
        }
        if worktree == Some(StatusState::IntentToAdd) {
            return Err("intent-to-add is only an index-plane state".to_owned());
        }
        if index.is_some() != index_digest.is_some() {
            return Err("index state and index digest must be present together".to_owned());
        }
        if worktree.is_some() != worktree_digest.is_some() {
            return Err("worktree state and worktree digest must be present together".to_owned());
        }
        Ok(Self {
            path,
            index,
            index_digest,
            worktree,
            worktree_digest,
        })
    }
    pub const fn path(&self) -> &RepoPath {
        &self.path
    }
    pub const fn index(&self) -> Option<StatusState> {
        self.index
    }
    pub const fn index_digest(&self) -> Option<&EvidenceDigest> {
        self.index_digest.as_ref()
    }
    pub const fn worktree(&self) -> Option<StatusState> {
        self.worktree
    }
    pub const fn worktree_digest(&self) -> Option<&EvidenceDigest> {
        self.worktree_digest.as_ref()
    }
}

/// Canonically ordered complete dirty-status evidence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "StatusSnapshotWire")]
pub struct StatusSnapshot {
    entries: Vec<StatusEntry>,
    digest: EvidenceDigest,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StatusSnapshotWire {
    entries: Vec<StatusEntry>,
    digest: EvidenceDigest,
}

impl TryFrom<StatusSnapshotWire> for StatusSnapshot {
    type Error = String;
    fn try_from(value: StatusSnapshotWire) -> Result<Self, Self::Error> {
        Self::new(value.entries, value.digest)
    }
}

impl StatusSnapshot {
    pub(crate) fn new(entries: Vec<StatusEntry>, digest: EvidenceDigest) -> Result<Self, String> {
        if entries
            .windows(2)
            .any(|pair| pair[0].path() >= pair[1].path())
        {
            return Err("status entries must be strictly sorted by path".to_owned());
        }
        if compute_status_digest(&entries) != digest {
            return Err("status snapshot digest does not match its entries".to_owned());
        }
        Ok(Self { entries, digest })
    }
    pub fn entries(&self) -> &[StatusEntry] {
        &self.entries
    }
    pub const fn digest(&self) -> &EvidenceDigest {
        &self.digest
    }
    pub fn is_clean(&self) -> bool {
        self.entries.is_empty()
    }
}

/// A submodule gitlink in the observed HEAD tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "GitlinkObservationWire")]
pub struct GitlinkObservation {
    path: RepoPath,
    commit: ObjectId,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GitlinkObservationWire {
    path: RepoPath,
    commit: ObjectId,
}

impl TryFrom<GitlinkObservationWire> for GitlinkObservation {
    type Error = String;
    fn try_from(value: GitlinkObservationWire) -> Result<Self, Self::Error> {
        Ok(Self {
            path: value.path,
            commit: value.commit,
        })
    }
}

impl GitlinkObservation {
    pub(crate) fn new(path: RepoPath, commit: ObjectId) -> Self {
        Self { path, commit }
    }
    pub const fn path(&self) -> &RepoPath {
        &self.path
    }
    pub const fn commit(&self) -> &ObjectId {
        &self.commit
    }
}

/// Whether nested submodule worktrees contributed to an observation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubmoduleWorktrees {
    Uninspected,
}

/// Complete passive observation of one worktree root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RepositoryObservationWire")]
pub struct RepositoryObservation {
    identity: RepositoryIdentity,
    head: HeadObservation,
    status: StatusSnapshot,
    gitlinks: Vec<GitlinkObservation>,
    submodule_worktrees: SubmoduleWorktrees,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RepositoryObservationWire {
    identity: RepositoryIdentity,
    head: HeadObservation,
    status: StatusSnapshot,
    gitlinks: Vec<GitlinkObservation>,
    submodule_worktrees: SubmoduleWorktrees,
}

impl TryFrom<RepositoryObservationWire> for RepositoryObservation {
    type Error = String;
    fn try_from(value: RepositoryObservationWire) -> Result<Self, Self::Error> {
        Self::new(
            value.identity,
            value.head,
            value.status,
            value.gitlinks,
            value.submodule_worktrees,
        )
    }
}

impl RepositoryObservation {
    pub(crate) fn new(
        identity: RepositoryIdentity,
        head: HeadObservation,
        status: StatusSnapshot,
        gitlinks: Vec<GitlinkObservation>,
        submodule_worktrees: SubmoduleWorktrees,
    ) -> Result<Self, String> {
        if identity.object_format() != head.commit().format() {
            return Err("repository identity and HEAD use different object formats".to_owned());
        }
        if gitlinks
            .windows(2)
            .any(|pair| pair[0].path() >= pair[1].path())
        {
            return Err("gitlinks must be strictly sorted by path".to_owned());
        }
        if gitlinks
            .iter()
            .any(|link| link.commit().format() != identity.object_format())
        {
            return Err("gitlink and repository use different object formats".to_owned());
        }
        Ok(Self {
            identity,
            head,
            status,
            gitlinks,
            submodule_worktrees,
        })
    }
    pub const fn identity(&self) -> &RepositoryIdentity {
        &self.identity
    }
    pub const fn head(&self) -> &HeadObservation {
        &self.head
    }
    pub const fn status(&self) -> &StatusSnapshot {
        &self.status
    }
    pub fn gitlinks(&self) -> &[GitlinkObservation] {
        &self.gitlinks
    }
    pub const fn submodule_worktrees(&self) -> SubmoduleWorktrees {
        self.submodule_worktrees
    }
}

/// Tree mode accepted by blob retrieval.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlobMode {
    Regular,
    Executable,
    Symlink,
}

/// Required tree mode for blob retrieval.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlobRequirement {
    Any,
    Regular,
    Executable,
    Symlink,
}

impl BlobRequirement {
    pub(crate) const fn accepts(self, mode: BlobMode) -> bool {
        matches!(self, Self::Any)
            || matches!(
                (self, mode),
                (Self::Regular, BlobMode::Regular)
                    | (Self::Executable, BlobMode::Executable)
                    | (Self::Symlink, BlobMode::Symlink)
            )
    }
}

/// Bounded bytes read from an exact commit tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "BlobEvidenceWire")]
pub struct BlobEvidence {
    path: RepoPath,
    blob: ObjectId,
    mode: BlobMode,
    content: Vec<u8>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BlobEvidenceWire {
    path: RepoPath,
    blob: ObjectId,
    mode: BlobMode,
    content: BoundedBlobContent,
}

struct BoundedBlobContent(Vec<u8>);

impl<'de> Deserialize<'de> for BoundedBlobContent {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct Visitor;

        impl<'de> de::Visitor<'de> for Visitor {
            type Value = BoundedBlobContent;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(
                    formatter,
                    "at most {} blob bytes",
                    crate::limits::OBJECT_ALLOCATION_LIMIT
                )
            }

            fn visit_seq<A>(self, mut sequence: A) -> Result<Self::Value, A::Error>
            where
                A: de::SeqAccess<'de>,
            {
                let mut bytes = Vec::new();
                while let Some(byte) = sequence.next_element::<u8>()? {
                    if bytes.len() == crate::limits::OBJECT_ALLOCATION_LIMIT {
                        return Err(de::Error::custom(
                            "blob evidence exceeds the intrinsic allocation ceiling",
                        ));
                    }
                    bytes.push(byte);
                }
                Ok(BoundedBlobContent(bytes))
            }
        }

        deserializer.deserialize_seq(Visitor)
    }
}

impl TryFrom<BlobEvidenceWire> for BlobEvidence {
    type Error = String;

    fn try_from(value: BlobEvidenceWire) -> Result<Self, Self::Error> {
        Self::new(value.path, value.blob, value.mode, value.content.0)
    }
}

impl BlobEvidence {
    pub(crate) fn new(
        path: RepoPath,
        blob: ObjectId,
        mode: BlobMode,
        content: Vec<u8>,
    ) -> Result<Self, String> {
        if content.len() > crate::limits::OBJECT_ALLOCATION_LIMIT {
            return Err("blob evidence exceeds the intrinsic allocation ceiling".to_owned());
        }
        if mode == BlobMode::Symlink {
            if content.len() > MAX_INTRINSIC_PATH_BYTES {
                return Err("committed symlink target exceeds the intrinsic path limit".to_owned());
            }
            std::str::from_utf8(&content)
                .map_err(|_| "committed symlink target is not UTF-8".to_owned())?;
        }
        let hash_kind = match blob.format() {
            ObjectFormat::Sha1 => gix::hash::Kind::Sha1,
            ObjectFormat::Sha256 => gix::hash::Kind::Sha256,
        };
        let computed = gix::objs::compute_hash(hash_kind, gix::objs::Kind::Blob, &content)
            .map_err(|error| format!("cannot hash blob evidence: {error}"))?;
        let expected = blob.to_gix()?;
        if computed != expected {
            return Err("blob evidence object ID does not match its content".to_owned());
        }
        Ok(Self {
            path,
            blob,
            mode,
            content,
        })
    }
    pub const fn path(&self) -> &RepoPath {
        &self.path
    }
    pub const fn blob(&self) -> &ObjectId {
        &self.blob
    }
    pub const fn mode(&self) -> BlobMode {
        self.mode
    }
    pub fn content(&self) -> &[u8] {
        &self.content
    }
}

/// Policy for symbolic links encountered while resolving a live file reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SymlinkPolicy {
    Reject,
    AllowInternal,
}

/// A validated live-worktree file reference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "FileReferenceObservationWire")]
pub struct FileReferenceObservation {
    requested: RepoPath,
    resolved: RepoPath,
    followed_symlink: bool,
    bytes: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileReferenceObservationWire {
    requested: RepoPath,
    resolved: RepoPath,
    followed_symlink: bool,
    bytes: u64,
}

impl TryFrom<FileReferenceObservationWire> for FileReferenceObservation {
    type Error = String;

    fn try_from(value: FileReferenceObservationWire) -> Result<Self, Self::Error> {
        Self::new(
            value.requested,
            value.resolved,
            value.followed_symlink,
            value.bytes,
        )
    }
}

impl FileReferenceObservation {
    pub(crate) fn new(
        requested: RepoPath,
        resolved: RepoPath,
        followed_symlink: bool,
        bytes: u64,
    ) -> Result<Self, String> {
        if followed_symlink != (requested != resolved) {
            return Err(
                "file-reference symlink flag must match requested/resolved path identity"
                    .to_owned(),
            );
        }
        Ok(Self {
            requested,
            resolved,
            followed_symlink,
            bytes,
        })
    }
    pub const fn requested(&self) -> &RepoPath {
        &self.requested
    }
    pub const fn resolved(&self) -> &RepoPath {
        &self.resolved
    }
    pub const fn followed_symlink(&self) -> bool {
        self.followed_symlink
    }
    pub const fn bytes(&self) -> u64 {
        self.bytes
    }
}

fn validate_absolute_path(path: &std::path::Path, label: &str) -> Result<(), String> {
    if !path.is_absolute() {
        return Err(format!("{label} must be absolute"));
    }
    path.to_str()
        .ok_or_else(|| format!("{label} must be UTF-8"))?;
    if path.components().any(|component| {
        matches!(
            component,
            std::path::Component::CurDir | std::path::Component::ParentDir
        )
    }) {
        return Err(format!("{label} must be lexically normalized"));
    }
    Ok(())
}

pub(crate) fn compute_status_digest(entries: &[StatusEntry]) -> EvidenceDigest {
    let mut hasher = gix::hash::hasher(gix::hash::Kind::Sha256);
    update_digest_part(&mut hasher, b"pisct-git:status:v2");
    for entry in entries {
        update_digest_part(&mut hasher, entry.path().as_str().as_bytes());
        update_digest_part(&mut hasher, &[status_code(entry.index())]);
        update_digest_part(
            &mut hasher,
            entry
                .index_digest()
                .map_or(&[][..], |digest| digest.as_str().as_bytes()),
        );
        update_digest_part(&mut hasher, &[status_code(entry.worktree())]);
        update_digest_part(
            &mut hasher,
            entry
                .worktree_digest()
                .map_or(&[][..], |digest| digest.as_str().as_bytes()),
        );
    }
    let value = hasher
        .try_finalize()
        .expect("SHA-256 hashing is infallible");
    EvidenceDigest(value.to_string())
}

fn status_code(status: Option<StatusState>) -> u8 {
    match status {
        None => 0,
        Some(StatusState::Added) => 1,
        Some(StatusState::Modified) => 2,
        Some(StatusState::Removed) => 3,
        Some(StatusState::TypeChanged) => 4,
        Some(StatusState::Conflict) => 5,
        Some(StatusState::IntentToAdd) => 6,
    }
}

fn update_digest_part(hasher: &mut gix::hash::Hasher, value: &[u8]) {
    hasher.update(&u64::try_from(value.len()).unwrap_or(u64::MAX).to_be_bytes());
    hasher.update(value);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn object_ids_require_full_lowercase_non_null_hex() {
        assert!(ObjectId::parse("a".repeat(40)).is_ok());
        assert!(ObjectId::parse("a".repeat(64)).is_ok());
        assert!(ObjectId::parse("A".repeat(40)).is_err());
        assert!(ObjectId::parse("0".repeat(40)).is_err());
        assert!(ObjectId::parse("a".repeat(39)).is_err());
    }

    #[test]
    fn repository_paths_reject_authority_crossings() {
        for path in [
            "",
            "/root",
            "a//b",
            "a/../b",
            "a\\b",
            ".git/config",
            "a/.GIT/config",
        ] {
            assert!(RepoPath::parse(path).is_err(), "accepted {path:?}");
        }
        assert_eq!(
            RepoPath::parse("crates/one/src/lib.rs")
                .expect("valid")
                .as_str(),
            "crates/one/src/lib.rs"
        );
    }

    #[cfg(windows)]
    #[test]
    fn repository_paths_reject_drive_relative_native_prefixes() {
        assert!(RepoPath::parse("C:relative").is_err());
        assert!(RepoPath::parse("folder/C:relative").is_err());
    }

    #[test]
    fn deserialization_revalidates_leaf_models() {
        assert!(serde_json::from_str::<ObjectId>(&format!("\"{}\"", "A".repeat(40))).is_err());
        assert!(serde_json::from_str::<RepoPath>("\"a/../b\"").is_err());
        assert!(serde_json::from_str::<ReferenceName>("\"main\"").is_err());
    }

    #[test]
    fn blob_evidence_round_trips_only_with_its_exact_object_id() {
        let content = b"evidence".to_vec();
        let id = gix::objs::compute_hash(gix::hash::Kind::Sha1, gix::objs::Kind::Blob, &content)
            .expect("hash");
        let evidence = BlobEvidence::new(
            RepoPath::parse("value.txt").expect("path"),
            ObjectId::from_gix(id).expect("object ID"),
            BlobMode::Regular,
            content,
        )
        .expect("evidence");
        let encoded = serde_json::to_value(&evidence).expect("serialize");
        assert_eq!(
            serde_json::from_value::<BlobEvidence>(encoded.clone()).expect("round trip"),
            evidence
        );
        let mut tampered = encoded;
        tampered["content"] = serde_json::json!([0]);
        assert!(serde_json::from_value::<BlobEvidence>(tampered).is_err());
    }

    #[test]
    fn file_reference_deserialization_validates_symlink_identity() {
        let invalid = serde_json::json!({
            "requested": "same.txt",
            "resolved": "same.txt",
            "followed_symlink": true,
            "bytes": 0
        });
        assert!(serde_json::from_value::<FileReferenceObservation>(invalid).is_err());
    }
}
