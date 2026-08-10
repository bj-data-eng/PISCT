use std::{collections::BTreeSet, fmt};

use serde::{Deserialize, Deserializer, Serialize, de};
use uuid::Uuid;

use super::{
    domain::{
        ActionKind, AssignmentId, ContentDigest, ContextDigest, DocumentRevisionId, EntityId,
        LifecycleStage, PlanningSnapshotId, WorkspaceAllocationCursor, WorkspaceId,
        WorkspaceIncarnationId,
    },
    path::{EntityKind, HierarchyPath, PathError},
    sha256,
};

const MAX_SIGNED_STORAGE_VALUE: u64 = i64::MAX as u64;
const MAX_REASON_BYTES: usize = 2_048;

fn zero_workspace_allocation_cursor() -> WorkspaceAllocationCursor {
    WorkspaceAllocationCursor::new(0).expect("zero is a valid workspace allocation cursor")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ParentReauthoringModelError {
    InvalidSessionIdentity,
    InvalidGeneration,
    InvalidGenerationCursor,
    InvalidActionGeneration,
    GenerationExhausted,
    InvalidSequence,
    EmptyReason,
    ReasonTooLong { observed: usize },
    InvalidReasonControl,
    InvalidParentKind,
    InvalidInterruptedStage,
    InvalidRequestKey,
    InvalidCompletionEvidence,
    InvalidReconciliationScope,
    Path(PathError),
}

impl fmt::Display for ParentReauthoringModelError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSessionIdentity => formatter
                .write_str("parent reauthoring session identity must be a canonical UUIDv7"),
            Self::InvalidGeneration => formatter.write_str(
                "parent reauthoring generation must be positive and fit the signed 64-bit storage domain",
            ),
            Self::InvalidGenerationCursor => formatter.write_str(
                "parent reauthoring expected/readback generation must fit the signed 64-bit storage domain",
            ),
            Self::InvalidActionGeneration => formatter.write_str(
                "parent reauthoring author-action generation must be positive and fit the signed 64-bit storage domain",
            ),
            Self::GenerationExhausted => {
                formatter.write_str("parent reauthoring generation is exhausted")
            }
            Self::InvalidSequence => formatter.write_str(
                "parent reauthoring sequence must be positive and fit the signed 64-bit storage domain",
            ),
            Self::EmptyReason => formatter.write_str("parent reauthoring reason must not be empty"),
            Self::ReasonTooLong { observed } => write!(
                formatter,
                "parent reauthoring reason exceeds its {MAX_REASON_BYTES}-byte limit (observed {observed} bytes)"
            ),
            Self::InvalidReasonControl => formatter
                .write_str("parent reauthoring reason contains a disallowed control character"),
            Self::InvalidParentKind => {
                formatter.write_str("parent reauthoring scope must be a project, initiative, sequence, or cycle")
            }
            Self::InvalidInterruptedStage => formatter
                .write_str("reauthoring cannot be stored as an interrupted or resume stage"),
            Self::InvalidRequestKey => formatter
                .write_str("parent reauthoring request key must be a canonical sha256 digest"),
            Self::InvalidCompletionEvidence => {
                formatter.write_str("parent completion evidence is inconsistent")
            }
            Self::InvalidReconciliationScope => formatter.write_str(
                "parent reauthoring reconciliation scope is inconsistent with the accepted replacement",
            ),
            Self::Path(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for ParentReauthoringModelError {}

impl From<PathError> for ParentReauthoringModelError {
    fn from(error: PathError) -> Self {
        Self::Path(error)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub(super) struct ParentReauthoringSessionId(String);

impl ParentReauthoringSessionId {
    pub(super) fn generate() -> Self {
        Self(Uuid::now_v7().to_string())
    }

    pub(super) fn parse(authored: impl Into<String>) -> Result<Self, ParentReauthoringModelError> {
        let authored = authored.into();
        let parsed = Uuid::parse_str(&authored)
            .map_err(|_| ParentReauthoringModelError::InvalidSessionIdentity)?;
        if parsed.get_version_num() != 7 || parsed.to_string() != authored {
            return Err(ParentReauthoringModelError::InvalidSessionIdentity);
        }
        Ok(Self(authored))
    }

    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for ParentReauthoringSessionId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        Self::parse(String::deserialize(deserializer)?).map_err(de::Error::custom)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub(super) struct ParentReauthoringGeneration(u64);

impl ParentReauthoringGeneration {
    pub(super) fn new(value: u64) -> Result<Self, ParentReauthoringModelError> {
        if !(1..=MAX_SIGNED_STORAGE_VALUE).contains(&value) {
            Err(ParentReauthoringModelError::InvalidGeneration)
        } else {
            Ok(Self(value))
        }
    }

    pub(super) const fn get(self) -> u64 {
        self.0
    }
}

impl<'de> Deserialize<'de> for ParentReauthoringGeneration {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        Self::new(u64::deserialize(deserializer)?).map_err(de::Error::custom)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub(super) struct ParentReauthoringGenerationCursor(u64);

impl ParentReauthoringGenerationCursor {
    pub(super) fn new(value: u64) -> Result<Self, ParentReauthoringModelError> {
        if value > MAX_SIGNED_STORAGE_VALUE {
            Err(ParentReauthoringModelError::InvalidGenerationCursor)
        } else {
            Ok(Self(value))
        }
    }

    pub(super) const fn get(self) -> u64 {
        self.0
    }

    pub(super) fn advance(
        self,
    ) -> Result<ParentReauthoringGeneration, ParentReauthoringModelError> {
        self.0
            .checked_add(1)
            .filter(|value| *value <= MAX_SIGNED_STORAGE_VALUE)
            .map(ParentReauthoringGeneration)
            .ok_or(ParentReauthoringModelError::GenerationExhausted)
    }
}

impl From<ParentReauthoringGeneration> for ParentReauthoringGenerationCursor {
    fn from(value: ParentReauthoringGeneration) -> Self {
        Self(value.get())
    }
}

impl<'de> Deserialize<'de> for ParentReauthoringGenerationCursor {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        Self::new(u64::deserialize(deserializer)?).map_err(de::Error::custom)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub(super) struct ParentReauthoringActionGeneration(u64);

impl ParentReauthoringActionGeneration {
    pub(super) fn new(value: u64) -> Result<Self, ParentReauthoringModelError> {
        if !(1..=MAX_SIGNED_STORAGE_VALUE).contains(&value) {
            Err(ParentReauthoringModelError::InvalidActionGeneration)
        } else {
            Ok(Self(value))
        }
    }

    pub(super) const fn get(self) -> u64 {
        self.0
    }
}

impl<'de> Deserialize<'de> for ParentReauthoringActionGeneration {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        Self::new(u64::deserialize(deserializer)?).map_err(de::Error::custom)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub(super) struct ParentReauthoringSequence(u64);

impl ParentReauthoringSequence {
    pub(super) fn new(value: u64) -> Result<Self, ParentReauthoringModelError> {
        if !(1..=MAX_SIGNED_STORAGE_VALUE).contains(&value) {
            Err(ParentReauthoringModelError::InvalidSequence)
        } else {
            Ok(Self(value))
        }
    }

    pub(super) const fn get(self) -> u64 {
        self.0
    }
}

impl<'de> Deserialize<'de> for ParentReauthoringSequence {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        Self::new(u64::deserialize(deserializer)?).map_err(de::Error::custom)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub(super) struct ParentReauthoringReason(String);

impl ParentReauthoringReason {
    pub(super) fn normalize(
        authored: impl Into<String>,
    ) -> Result<Self, ParentReauthoringModelError> {
        let normalized = authored.into().trim().to_owned();
        if normalized.is_empty() {
            return Err(ParentReauthoringModelError::EmptyReason);
        }
        if normalized.chars().any(char::is_control) {
            return Err(ParentReauthoringModelError::InvalidReasonControl);
        }
        if normalized.len() > MAX_REASON_BYTES {
            return Err(ParentReauthoringModelError::ReasonTooLong {
                observed: normalized.len(),
            });
        }
        Ok(Self(normalized))
    }

    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for ParentReauthoringReason {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let authored = String::deserialize(deserializer)?;
        let normalized = Self::normalize(authored.clone()).map_err(de::Error::custom)?;
        if normalized.as_str() != authored {
            return Err(de::Error::custom(
                "parent reauthoring reason is not normalized",
            ));
        }
        Ok(normalized)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub(super) struct ParentReauthoringScope(HierarchyPath);

impl ParentReauthoringScope {
    pub(super) fn parse(authored: &str) -> Result<Self, ParentReauthoringModelError> {
        Self::new(HierarchyPath::parse(authored)?)
    }

    pub(super) fn new(parent: HierarchyPath) -> Result<Self, ParentReauthoringModelError> {
        if parent.kind() == EntityKind::Task {
            Err(ParentReauthoringModelError::InvalidParentKind)
        } else {
            Ok(Self(parent))
        }
    }

    pub(super) const fn parent(&self) -> &HierarchyPath {
        &self.0
    }

    pub(super) fn project(&self) -> HierarchyPath {
        let mut project = self.0.clone();
        while let Some(parent) = project.parent() {
            project = parent;
        }
        project
    }

    pub(super) fn contains_exact(&self, candidate: &HierarchyPath) -> bool {
        candidate == &self.0
    }
}

impl<'de> Deserialize<'de> for ParentReauthoringScope {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        Self::new(HierarchyPath::deserialize(deserializer)?).map_err(de::Error::custom)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub(super) struct ParentInterruptedStage(LifecycleStage);

impl ParentInterruptedStage {
    pub(super) fn new(stage: LifecycleStage) -> Result<Self, ParentReauthoringModelError> {
        if stage == LifecycleStage::Reauthoring {
            Err(ParentReauthoringModelError::InvalidInterruptedStage)
        } else {
            Ok(Self(stage))
        }
    }

    pub(super) const fn get(self) -> LifecycleStage {
        self.0
    }
}

impl<'de> Deserialize<'de> for ParentInterruptedStage {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        Self::new(LifecycleStage::deserialize(deserializer)?).map_err(de::Error::custom)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct FrozenParentReauthoringAuthority {
    session_id: ParentReauthoringSessionId,
    generation: ParentReauthoringGeneration,
    base_snapshot_id: PlanningSnapshotId,
    base_snapshot_digest: ContentDigest,
    interrupted_stage: ParentInterruptedStage,
    scope: ParentReauthoringScope,
    parent_entity_id: EntityId,
}

impl FrozenParentReauthoringAuthority {
    pub(super) fn new(
        session_id: ParentReauthoringSessionId,
        generation: ParentReauthoringGeneration,
        base_snapshot_id: PlanningSnapshotId,
        base_snapshot_digest: ContentDigest,
        interrupted_stage: ParentInterruptedStage,
        scope: ParentReauthoringScope,
        parent_entity_id: EntityId,
    ) -> Self {
        Self {
            session_id,
            generation,
            base_snapshot_id,
            base_snapshot_digest,
            interrupted_stage,
            scope,
            parent_entity_id,
        }
    }

    pub(super) const fn session_id(&self) -> &ParentReauthoringSessionId {
        &self.session_id
    }

    pub(super) const fn generation(&self) -> ParentReauthoringGeneration {
        self.generation
    }

    pub(super) const fn base_snapshot_id(&self) -> &PlanningSnapshotId {
        &self.base_snapshot_id
    }

    pub(super) const fn base_snapshot_digest(&self) -> &ContentDigest {
        &self.base_snapshot_digest
    }

    pub(super) const fn interrupted_stage(&self) -> ParentInterruptedStage {
        self.interrupted_stage
    }

    pub(super) const fn scope(&self) -> &ParentReauthoringScope {
        &self.scope
    }

    pub(super) const fn parent_entity_id(&self) -> &EntityId {
        &self.parent_entity_id
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ParentReauthoringReconciliation {
    authority: FrozenParentReauthoringAuthority,
    affected_cycle_paths: Vec<HierarchyPath>,
    affected_initiative_paths: Vec<HierarchyPath>,
}

impl ParentReauthoringReconciliation {
    pub(super) fn derive(
        authority: FrozenParentReauthoringAuthority,
        prior_paths: &BTreeSet<HierarchyPath>,
        replacement_paths: &BTreeSet<HierarchyPath>,
    ) -> Result<Self, ParentReauthoringModelError> {
        if !prior_paths.is_subset(replacement_paths) {
            return Err(ParentReauthoringModelError::InvalidReconciliationScope);
        }
        let parent = authority.scope().parent();
        let mut affected_cycle_paths = replacement_paths
            .iter()
            .filter(|path| {
                path.kind() == EntityKind::Cycle
                    && !prior_paths.contains(*path)
                    && path.is_descendant_of(parent)
            })
            .cloned()
            .collect::<BTreeSet<_>>();
        if parent.kind() == EntityKind::Cycle {
            affected_cycle_paths.insert(parent.clone());
        }
        let affected_cycle_paths = affected_cycle_paths.into_iter().collect::<Vec<_>>();
        if affected_cycle_paths.is_empty() {
            return Err(ParentReauthoringModelError::InvalidReconciliationScope);
        }
        let affected_initiative_paths = affected_cycle_paths
            .iter()
            .filter_map(|cycle| cycle.parent().and_then(|sequence| sequence.parent()))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        if affected_initiative_paths.is_empty() {
            return Err(ParentReauthoringModelError::InvalidReconciliationScope);
        }
        Ok(Self {
            authority,
            affected_cycle_paths,
            affected_initiative_paths,
        })
    }

    pub(super) const fn authority(&self) -> &FrozenParentReauthoringAuthority {
        &self.authority
    }

    pub(super) fn affected_cycle_paths(&self) -> &[HierarchyPath] {
        &self.affected_cycle_paths
    }

    pub(super) fn affected_initiative_paths(&self) -> &[HierarchyPath] {
        &self.affected_initiative_paths
    }
}

pub(super) struct ParentReauthoringCandidateFacts<'a> {
    pub(super) project_path: &'a HierarchyPath,
    pub(super) accepted_snapshot_id: &'a PlanningSnapshotId,
    pub(super) accepted_snapshot_digest: &'a ContentDigest,
    pub(super) candidate_snapshot_id: &'a PlanningSnapshotId,
    pub(super) candidate_snapshot_digest: &'a ContentDigest,
    pub(super) authority: &'a FrozenParentReauthoringAuthority,
    pub(super) created: &'a BTreeSet<HierarchyPath>,
    pub(super) base: &'a std::collections::BTreeMap<HierarchyPath, DocumentRevisionId>,
    pub(super) candidate: &'a std::collections::BTreeMap<HierarchyPath, DocumentRevisionId>,
    pub(super) base_edges: &'a BTreeSet<(HierarchyPath, HierarchyPath)>,
    pub(super) candidate_edges: &'a BTreeSet<(HierarchyPath, HierarchyPath)>,
}

pub(super) struct ValidatedParentReauthoringCandidate;

impl ValidatedParentReauthoringCandidate {
    pub(super) fn validate(facts: ParentReauthoringCandidateFacts<'_>) -> Result<Self, String> {
        if facts.accepted_snapshot_id != facts.authority.base_snapshot_id()
            || facts.accepted_snapshot_digest != facts.authority.base_snapshot_digest()
            || facts.candidate_snapshot_id == facts.accepted_snapshot_id
            || facts.candidate_snapshot_digest == facts.accepted_snapshot_digest
            || facts.authority.scope().project() != *facts.project_path
        {
            return Err(
                "candidate, base, or project binding disagrees with the active session".into(),
            );
        }
        if facts.created.is_empty()
            || !facts
                .created
                .iter()
                .any(|path| path.parent().as_ref() == Some(facts.authority.scope().parent()))
        {
            return Err("the session has no direct child of the reopened parent".into());
        }
        for branch in facts
            .created
            .iter()
            .filter(|path| path.kind() != EntityKind::Task)
        {
            if !facts.created.iter().any(|candidate| {
                candidate.kind() == EntityKind::Task && candidate.is_descendant_of(branch)
            }) {
                return Err(format!("new branch '{branch}' has no task descendant"));
            }
        }
        let expected_paths = facts
            .base
            .keys()
            .chain(facts.created.iter())
            .cloned()
            .collect::<BTreeSet<_>>();
        if facts.candidate.keys().cloned().collect::<BTreeSet<_>>() != expected_paths {
            return Err(
                "candidate selection does not contain exactly the accepted base and session entities"
                    .into(),
            );
        }
        for (path, revision) in facts.base {
            if path != facts.authority.scope().parent()
                && facts.candidate.get(path) != Some(revision)
            {
                return Err(format!(
                    "pre-existing document '{path}' changed outside the reopened parent"
                ));
            }
        }
        if !facts.base_edges.is_subset(facts.candidate_edges) {
            return Err("candidate removed a pre-existing dependency edge".into());
        }
        let created_tasks = facts
            .created
            .iter()
            .filter(|path| path.kind() == EntityKind::Task)
            .collect::<BTreeSet<_>>();
        let task_set = facts
            .candidate
            .keys()
            .filter(|path| path.kind() == EntityKind::Task)
            .collect::<BTreeSet<_>>();
        for (target, dependency) in facts.candidate_edges.difference(facts.base_edges) {
            if !created_tasks.contains(target)
                || !task_set.contains(dependency)
                || facts.authority.scope().project() != project_of_path(target)
                || facts.authority.scope().project() != project_of_path(dependency)
            {
                return Err(format!(
                    "new dependency '{target} -> {dependency}' is outside additive task authority"
                ));
            }
        }
        Ok(Self)
    }
}

fn project_of_path(path: &HierarchyPath) -> HierarchyPath {
    let mut project = path.clone();
    while let Some(parent) = project.parent() {
        project = parent;
    }
    project
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub(super) struct ParentReauthoringRequestKey(String);

impl ParentReauthoringRequestKey {
    fn for_command(command: &ParentReauthoringOpenCommand) -> Self {
        let mut material = RequestKeyMaterial::new();
        material.field("contract", b"surgeist.parent-reauthoring.open.v1");
        material.field(
            "actor_workspace_id",
            command.actor_workspace_id.as_str().as_bytes(),
        );
        material.field(
            "actor_incarnation",
            command.actor_incarnation.as_str().as_bytes(),
        );
        material.field("parent_path", command.scope.parent().to_string().as_bytes());
        material.number("expected_generation", command.expected_generation.get());
        material.field("reason", command.reason.as_str().as_bytes());
        Self(sha256::digest_hex(&material.0))
    }

    pub(super) fn parse(authored: impl Into<String>) -> Result<Self, ParentReauthoringModelError> {
        let authored = authored.into();
        let Some(hex) = authored.strip_prefix("sha256:") else {
            return Err(ParentReauthoringModelError::InvalidRequestKey);
        };
        if hex.len() != 64
            || !hex
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return Err(ParentReauthoringModelError::InvalidRequestKey);
        }
        Ok(Self(authored))
    }

    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for ParentReauthoringRequestKey {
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
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ParentReauthoringOpenCommand {
    actor_workspace_id: WorkspaceId,
    actor_incarnation: WorkspaceIncarnationId,
    scope: ParentReauthoringScope,
    expected_generation: ParentReauthoringGenerationCursor,
    reason: ParentReauthoringReason,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ParentReauthoringReturnCommand {
    workspace_id: WorkspaceId,
    parent_path: HierarchyPath,
    generation: ParentReauthoringActionGeneration,
    context_digest: ContextDigest,
}

impl ParentReauthoringReturnCommand {
    pub(super) fn new(
        workspace_id: WorkspaceId,
        parent_path: HierarchyPath,
        generation: u64,
        context_digest: ContextDigest,
    ) -> Result<Self, ParentReauthoringModelError> {
        Ok(Self {
            workspace_id,
            parent_path,
            generation: ParentReauthoringActionGeneration::new(generation)?,
            context_digest,
        })
    }

    pub(super) const fn workspace_id(&self) -> &WorkspaceId {
        &self.workspace_id
    }

    pub(super) const fn parent_path(&self) -> &HierarchyPath {
        &self.parent_path
    }

    pub(super) const fn generation(&self) -> ParentReauthoringActionGeneration {
        self.generation
    }

    pub(super) const fn context_digest(&self) -> &ContextDigest {
        &self.context_digest
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ParentReauthoringCreatedEntity {
    entity_id: EntityId,
    path: HierarchyPath,
    creation_sequence: ParentReauthoringSequence,
}

impl ParentReauthoringCreatedEntity {
    pub(super) const fn new(
        entity_id: EntityId,
        path: HierarchyPath,
        creation_sequence: ParentReauthoringSequence,
    ) -> Self {
        Self {
            entity_id,
            path,
            creation_sequence,
        }
    }

    pub(super) const fn entity_id(&self) -> &EntityId {
        &self.entity_id
    }

    pub(super) const fn path(&self) -> &HierarchyPath {
        &self.path
    }

    pub(super) const fn creation_sequence(&self) -> ParentReauthoringSequence {
        self.creation_sequence
    }
}

impl ParentReauthoringOpenCommand {
    pub(super) fn normalize(
        actor_workspace_id: WorkspaceId,
        actor_incarnation: WorkspaceIncarnationId,
        authored_path: &str,
        expected_generation: u64,
        authored_reason: impl Into<String>,
    ) -> Result<Self, ParentReauthoringModelError> {
        Ok(Self {
            actor_workspace_id,
            actor_incarnation,
            scope: ParentReauthoringScope::parse(authored_path)?,
            expected_generation: ParentReauthoringGenerationCursor::new(expected_generation)?,
            reason: ParentReauthoringReason::normalize(authored_reason)?,
        })
    }

    pub(super) const fn actor_workspace_id(&self) -> &WorkspaceId {
        &self.actor_workspace_id
    }

    pub(super) const fn actor_incarnation(&self) -> &WorkspaceIncarnationId {
        &self.actor_incarnation
    }

    pub(super) const fn scope(&self) -> &ParentReauthoringScope {
        &self.scope
    }

    pub(super) const fn expected_generation(&self) -> ParentReauthoringGenerationCursor {
        self.expected_generation
    }

    pub(super) const fn reason(&self) -> &ParentReauthoringReason {
        &self.reason
    }

    pub(super) fn request_key(&self) -> ParentReauthoringRequestKey {
        ParentReauthoringRequestKey::for_command(self)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ParentReauthoringSessionState {
    Authoring,
    CandidateReview,
    Resumed,
    Returned,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ParentReauthoringReadbackState {
    Incomplete,
    Eligible,
    Reauthoring,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ParentReauthoringReadback {
    state: ParentReauthoringReadbackState,
    generation: ParentReauthoringGenerationCursor,
    session_id: Option<ParentReauthoringSessionId>,
    interrupted_stage: Option<ParentInterruptedStage>,
    opened_sequence: Option<ParentReauthoringSequence>,
}

impl ParentReauthoringReadback {
    pub(super) const fn incomplete(generation: ParentReauthoringGenerationCursor) -> Self {
        Self {
            state: ParentReauthoringReadbackState::Incomplete,
            generation,
            session_id: None,
            interrupted_stage: None,
            opened_sequence: None,
        }
    }

    pub(super) const fn eligible(generation: ParentReauthoringGenerationCursor) -> Self {
        Self {
            state: ParentReauthoringReadbackState::Eligible,
            generation,
            session_id: None,
            interrupted_stage: None,
            opened_sequence: None,
        }
    }

    pub(super) fn reauthoring(
        generation: ParentReauthoringGeneration,
        session_id: ParentReauthoringSessionId,
        interrupted_stage: ParentInterruptedStage,
        opened_sequence: ParentReauthoringSequence,
    ) -> Self {
        Self {
            state: ParentReauthoringReadbackState::Reauthoring,
            generation: generation.into(),
            session_id: Some(session_id),
            interrupted_stage: Some(interrupted_stage),
            opened_sequence: Some(opened_sequence),
        }
    }

    pub(super) const fn state(&self) -> ParentReauthoringReadbackState {
        self.state
    }

    pub(super) const fn generation(&self) -> ParentReauthoringGenerationCursor {
        self.generation
    }
}

impl<'de> Deserialize<'de> for ParentReauthoringReadback {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Wire {
            state: ParentReauthoringReadbackState,
            generation: ParentReauthoringGenerationCursor,
            session_id: Option<ParentReauthoringSessionId>,
            interrupted_stage: Option<ParentInterruptedStage>,
            opened_sequence: Option<ParentReauthoringSequence>,
        }

        let wire = Wire::deserialize(deserializer)?;
        match (
            wire.state,
            wire.session_id,
            wire.interrupted_stage,
            wire.opened_sequence,
        ) {
            (ParentReauthoringReadbackState::Incomplete, None, None, None) => {
                Ok(Self::incomplete(wire.generation))
            }
            (ParentReauthoringReadbackState::Eligible, None, None, None) => {
                Ok(Self::eligible(wire.generation))
            }
            (
                ParentReauthoringReadbackState::Reauthoring,
                Some(session_id),
                Some(interrupted_stage),
                Some(opened_sequence),
            ) => Ok(Self::reauthoring(
                ParentReauthoringGeneration::new(wire.generation.get())
                    .map_err(de::Error::custom)?,
                session_id,
                interrupted_stage,
                opened_sequence,
            )),
            _ => Err(de::Error::custom(
                "parent reauthoring readback state and active-session fields disagree",
            )),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ParentReauthoringOpenResult {
    session_id: ParentReauthoringSessionId,
    parent_path: HierarchyPath,
    generation: ParentReauthoringGeneration,
    state: ParentReauthoringSessionState,
    interrupted_stage: ParentInterruptedStage,
    opened_sequence: ParentReauthoringSequence,
    #[serde(default = "zero_workspace_allocation_cursor")]
    workspace_cursor: WorkspaceAllocationCursor,
}

impl ParentReauthoringOpenResult {
    pub(super) fn opened(
        session_id: ParentReauthoringSessionId,
        scope: &ParentReauthoringScope,
        generation: ParentReauthoringGeneration,
        interrupted_stage: ParentInterruptedStage,
        opened_sequence: ParentReauthoringSequence,
        workspace_cursor: WorkspaceAllocationCursor,
    ) -> Self {
        Self {
            session_id,
            parent_path: scope.parent().clone(),
            generation,
            state: ParentReauthoringSessionState::Authoring,
            interrupted_stage,
            opened_sequence,
            workspace_cursor,
        }
    }

    pub(super) const fn session_id(&self) -> &ParentReauthoringSessionId {
        &self.session_id
    }

    pub(super) const fn parent_path(&self) -> &HierarchyPath {
        &self.parent_path
    }

    pub(super) const fn generation(&self) -> ParentReauthoringGeneration {
        self.generation
    }

    pub(super) const fn interrupted_stage(&self) -> ParentInterruptedStage {
        self.interrupted_stage
    }

    pub(super) const fn opened_sequence(&self) -> ParentReauthoringSequence {
        self.opened_sequence
    }

    pub(super) const fn workspace_cursor(&self) -> WorkspaceAllocationCursor {
        self.workspace_cursor
    }
}

impl<'de> Deserialize<'de> for ParentReauthoringOpenResult {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Wire {
            session_id: ParentReauthoringSessionId,
            parent_path: HierarchyPath,
            generation: ParentReauthoringGeneration,
            state: ParentReauthoringSessionState,
            interrupted_stage: ParentInterruptedStage,
            opened_sequence: ParentReauthoringSequence,
            #[serde(default = "zero_workspace_allocation_cursor")]
            workspace_cursor: WorkspaceAllocationCursor,
        }

        let wire = Wire::deserialize(deserializer)?;
        if wire.state != ParentReauthoringSessionState::Authoring {
            return Err(de::Error::custom(
                "parent reauthoring open result must have authoring state",
            ));
        }
        let scope = ParentReauthoringScope::new(wire.parent_path).map_err(de::Error::custom)?;
        Ok(Self {
            session_id: wire.session_id,
            parent_path: scope.parent().clone(),
            generation: wire.generation,
            state: ParentReauthoringSessionState::Authoring,
            interrupted_stage: wire.interrupted_stage,
            opened_sequence: wire.opened_sequence,
            workspace_cursor: wire.workspace_cursor,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ParentReauthoringSession {
    session_id: ParentReauthoringSessionId,
    workspace_id: WorkspaceId,
    project_entity_id: EntityId,
    parent_entity_id: EntityId,
    scope: ParentReauthoringScope,
    generation: ParentReauthoringGeneration,
    completion_basis: ParentCompletionBasis,
    interrupted_stage: ParentInterruptedStage,
    reason: ParentReauthoringReason,
    author_action_id: AssignmentId,
    author_action_generation: ParentReauthoringActionGeneration,
    opened_sequence: ParentReauthoringSequence,
    #[serde(default = "zero_workspace_allocation_cursor")]
    workspace_cursor: WorkspaceAllocationCursor,
    created_entity_ids: Vec<EntityId>,
    state: ParentReauthoringSessionState,
}

impl ParentReauthoringSession {
    #[expect(
        clippy::too_many_arguments,
        reason = "opening validates one complete immutable session definition"
    )]
    pub(super) fn open(
        session_id: ParentReauthoringSessionId,
        command: &ParentReauthoringOpenCommand,
        project_entity_id: EntityId,
        parent_entity_id: EntityId,
        completion_basis: ParentCompletionBasis,
        interrupted_stage: ParentInterruptedStage,
        author_action_id: AssignmentId,
        author_action_generation: ParentReauthoringActionGeneration,
        opened_sequence: ParentReauthoringSequence,
        workspace_cursor: WorkspaceAllocationCursor,
    ) -> Result<Self, ParentReauthoringModelError> {
        let generation = command.expected_generation.advance()?;
        if completion_basis.workspace_id != command.actor_workspace_id
            || completion_basis.parent_path != *command.scope.parent()
        {
            return Err(ParentReauthoringModelError::InvalidCompletionEvidence);
        }
        Ok(Self {
            session_id,
            workspace_id: command.actor_workspace_id.clone(),
            project_entity_id,
            parent_entity_id,
            scope: command.scope.clone(),
            generation,
            completion_basis,
            interrupted_stage,
            reason: command.reason.clone(),
            author_action_id,
            author_action_generation,
            opened_sequence,
            workspace_cursor,
            created_entity_ids: Vec::new(),
            state: ParentReauthoringSessionState::Authoring,
        })
    }

    pub(super) fn result(&self) -> ParentReauthoringOpenResult {
        ParentReauthoringOpenResult::opened(
            self.session_id.clone(),
            &self.scope,
            self.generation,
            self.interrupted_stage,
            self.opened_sequence,
            self.workspace_cursor,
        )
    }

    pub(super) const fn session_id(&self) -> &ParentReauthoringSessionId {
        &self.session_id
    }

    pub(super) const fn workspace_id(&self) -> &WorkspaceId {
        &self.workspace_id
    }

    pub(super) const fn project_entity_id(&self) -> &EntityId {
        &self.project_entity_id
    }

    pub(super) const fn parent_entity_id(&self) -> &EntityId {
        &self.parent_entity_id
    }

    pub(super) const fn scope(&self) -> &ParentReauthoringScope {
        &self.scope
    }

    pub(super) const fn generation(&self) -> ParentReauthoringGeneration {
        self.generation
    }

    pub(super) const fn completion_basis(&self) -> &ParentCompletionBasis {
        &self.completion_basis
    }

    pub(super) const fn interrupted_stage(&self) -> ParentInterruptedStage {
        self.interrupted_stage
    }

    pub(super) const fn reason(&self) -> &ParentReauthoringReason {
        &self.reason
    }

    pub(super) const fn author_action_id(&self) -> &AssignmentId {
        &self.author_action_id
    }

    pub(super) const fn author_action_generation(&self) -> ParentReauthoringActionGeneration {
        self.author_action_generation
    }

    pub(super) const fn opened_sequence(&self) -> ParentReauthoringSequence {
        self.opened_sequence
    }

    pub(super) const fn state(&self) -> ParentReauthoringSessionState {
        self.state
    }
}

impl<'de> Deserialize<'de> for ParentReauthoringSession {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Wire {
            session_id: ParentReauthoringSessionId,
            workspace_id: WorkspaceId,
            project_entity_id: EntityId,
            parent_entity_id: EntityId,
            scope: ParentReauthoringScope,
            generation: ParentReauthoringGeneration,
            completion_basis: ParentCompletionBasis,
            interrupted_stage: ParentInterruptedStage,
            reason: ParentReauthoringReason,
            author_action_id: AssignmentId,
            author_action_generation: ParentReauthoringActionGeneration,
            opened_sequence: ParentReauthoringSequence,
            #[serde(default = "zero_workspace_allocation_cursor")]
            workspace_cursor: WorkspaceAllocationCursor,
            created_entity_ids: Vec<EntityId>,
            state: ParentReauthoringSessionState,
        }

        let wire = Wire::deserialize(deserializer)?;
        if wire.state != ParentReauthoringSessionState::Authoring
            || !wire.created_entity_ids.is_empty()
            || wire.workspace_id != *wire.completion_basis.workspace_id()
            || wire.scope.parent() != wire.completion_basis.parent_path()
            || wire.author_action_generation.get() == 0
        {
            return Err(de::Error::custom(
                "opened parent reauthoring session fields disagree",
            ));
        }
        Ok(Self {
            session_id: wire.session_id,
            workspace_id: wire.workspace_id,
            project_entity_id: wire.project_entity_id,
            parent_entity_id: wire.parent_entity_id,
            scope: wire.scope,
            generation: wire.generation,
            completion_basis: wire.completion_basis,
            interrupted_stage: wire.interrupted_stage,
            reason: wire.reason,
            author_action_id: wire.author_action_id,
            author_action_generation: wire.author_action_generation,
            opened_sequence: wire.opened_sequence,
            workspace_cursor: wire.workspace_cursor,
            created_entity_ids: wire.created_entity_ids,
            state: wire.state,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ParentCompletionEntity {
    workspace_id: WorkspaceId,
    path: HierarchyPath,
    archived: bool,
}

impl ParentCompletionEntity {
    pub(super) const fn new(
        workspace_id: WorkspaceId,
        path: HierarchyPath,
        archived: bool,
    ) -> Self {
        Self {
            workspace_id,
            path,
            archived,
        }
    }

    pub(super) const fn path(&self) -> &HierarchyPath {
        &self.path
    }

    #[cfg(test)]
    pub(super) fn archive(&mut self) {
        self.archived = true;
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct AcceptedParentSnapshot {
    workspace_id: WorkspaceId,
    snapshot_id: PlanningSnapshotId,
    snapshot_digest: ContentDigest,
    members: BTreeSet<HierarchyPath>,
}

impl AcceptedParentSnapshot {
    pub(super) fn new(
        workspace_id: WorkspaceId,
        snapshot_id: PlanningSnapshotId,
        snapshot_digest: ContentDigest,
        members: impl IntoIterator<Item = HierarchyPath>,
    ) -> Result<Self, ParentReauthoringModelError> {
        let members = members.into_iter().collect::<BTreeSet<_>>();
        let projects = members.iter().map(project_of).collect::<BTreeSet<_>>();
        if members.is_empty() || projects.len() != 1 {
            return Err(ParentReauthoringModelError::InvalidCompletionEvidence);
        }
        Ok(Self {
            workspace_id,
            snapshot_id,
            snapshot_digest,
            members,
        })
    }
}

fn project_of(path: &HierarchyPath) -> HierarchyPath {
    let mut project = path.clone();
    while let Some(parent) = project.parent() {
        project = parent;
    }
    project
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CompletionActionEvidence {
    action_id: String,
    workspace_id: WorkspaceId,
    target_path: HierarchyPath,
    generation: u64,
    action: ActionKind,
    stage: LifecycleStage,
    accepted: bool,
    invalidated: bool,
    planning_snapshot_id: Option<PlanningSnapshotId>,
    planning_snapshot_digest: Option<ContentDigest>,
}

impl CompletionActionEvidence {
    pub(super) fn current(
        action_id: impl Into<String>,
        workspace_id: WorkspaceId,
        target_path: HierarchyPath,
        generation: u64,
        action: ActionKind,
        stage: LifecycleStage,
        accepted: bool,
    ) -> Result<Self, ParentReauthoringModelError> {
        let action_id = action_id.into();
        if action_id.is_empty()
            || !(1..=MAX_SIGNED_STORAGE_VALUE).contains(&generation)
            || stage == LifecycleStage::Reauthoring
        {
            return Err(ParentReauthoringModelError::InvalidCompletionEvidence);
        }
        Ok(Self {
            action_id,
            workspace_id,
            target_path,
            generation,
            action,
            stage,
            accepted,
            invalidated: false,
            planning_snapshot_id: None,
            planning_snapshot_digest: None,
        })
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "durable completion evidence retains one complete action projection"
    )]
    pub(super) fn persisted(
        action_id: impl Into<String>,
        workspace_id: WorkspaceId,
        target_path: HierarchyPath,
        generation: u64,
        action: ActionKind,
        stage: LifecycleStage,
        accepted: bool,
        invalidated: bool,
        planning_snapshot_id: Option<PlanningSnapshotId>,
        planning_snapshot_digest: Option<ContentDigest>,
    ) -> Result<Self, ParentReauthoringModelError> {
        if planning_snapshot_id.is_some() != planning_snapshot_digest.is_some() {
            return Err(ParentReauthoringModelError::InvalidCompletionEvidence);
        }
        let mut evidence = Self::current(
            action_id,
            workspace_id,
            target_path,
            generation,
            action,
            stage,
            accepted,
        )?;
        evidence.invalidated = invalidated;
        evidence.planning_snapshot_id = planning_snapshot_id;
        evidence.planning_snapshot_digest = planning_snapshot_digest;
        Ok(evidence)
    }

    pub(super) fn action_id(&self) -> &str {
        &self.action_id
    }

    #[cfg(test)]
    pub(super) fn set_accepted(&mut self, accepted: bool) {
        self.accepted = accepted;
    }

    #[cfg(test)]
    pub(super) fn invalidate(&mut self) {
        self.invalidated = true;
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ParentCompletionActionEvidence {
    action_id: String,
    target_path: HierarchyPath,
    action_kind: ActionKind,
    lifecycle_stage: LifecycleStage,
    generation: u64,
    accepted: bool,
    noninvalidated: bool,
    planning_snapshot_id: Option<PlanningSnapshotId>,
    planning_snapshot_digest: Option<ContentDigest>,
}

impl ParentCompletionActionEvidence {
    fn frozen(action: &CompletionActionEvidence) -> Self {
        Self {
            action_id: action.action_id.clone(),
            target_path: action.target_path.clone(),
            action_kind: action.action,
            lifecycle_stage: action.stage,
            generation: action.generation,
            accepted: action.accepted,
            noninvalidated: !action.invalidated,
            planning_snapshot_id: action.planning_snapshot_id.clone(),
            planning_snapshot_digest: action.planning_snapshot_digest.clone(),
        }
    }

    pub(super) fn action_id(&self) -> &str {
        &self.action_id
    }

    pub(super) const fn target_path(&self) -> &HierarchyPath {
        &self.target_path
    }

    pub(super) const fn action_kind(&self) -> ActionKind {
        self.action_kind
    }

    pub(super) const fn lifecycle_stage(&self) -> LifecycleStage {
        self.lifecycle_stage
    }

    pub(super) const fn generation(&self) -> u64 {
        self.generation
    }

    pub(super) const fn accepted(&self) -> bool {
        self.accepted
    }

    pub(super) const fn noninvalidated(&self) -> bool {
        self.noninvalidated
    }

    pub(super) const fn planning_snapshot_id(&self) -> Option<&PlanningSnapshotId> {
        self.planning_snapshot_id.as_ref()
    }

    pub(super) const fn planning_snapshot_digest(&self) -> Option<&ContentDigest> {
        self.planning_snapshot_digest.as_ref()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ParentCompletionBasis {
    workspace_id: WorkspaceId,
    parent_path: HierarchyPath,
    snapshot_id: PlanningSnapshotId,
    snapshot_digest: ContentDigest,
    required_member_paths: Vec<HierarchyPath>,
    required_actions: Vec<ParentCompletionActionEvidence>,
    required_actions_digest: ContextDigest,
}

impl<'de> Deserialize<'de> for ParentCompletionBasis {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Wire {
            workspace_id: WorkspaceId,
            parent_path: HierarchyPath,
            snapshot_id: PlanningSnapshotId,
            snapshot_digest: ContentDigest,
            required_member_paths: Vec<HierarchyPath>,
            required_actions: Vec<ParentCompletionActionEvidence>,
            required_actions_digest: ContextDigest,
        }

        let wire = Wire::deserialize(deserializer)?;
        let mut members = wire.required_member_paths.clone();
        members.sort();
        members.dedup();
        let mut actions = wire.required_actions.clone();
        sort_completion_actions(&mut actions);
        let mut action_ids = actions
            .iter()
            .map(|action| action.action_id.as_str())
            .collect::<Vec<_>>();
        action_ids.sort_unstable();
        action_ids.dedup();
        if ParentReauthoringScope::new(wire.parent_path.clone()).is_err()
            || members.is_empty()
            || actions.is_empty()
            || members != wire.required_member_paths
            || actions != wire.required_actions
            || action_ids.len() != actions.len()
            || completion_actions_digest(&actions) != wire.required_actions_digest
            || members.iter().any(|member| {
                member != &wire.parent_path && !member.is_descendant_of(&wire.parent_path)
            })
            || actions.iter().any(|action| {
                action.action_id.is_empty()
                    || !(1..=MAX_SIGNED_STORAGE_VALUE).contains(&action.generation)
                    || !action.accepted
                    || !action.noninvalidated
                    || action.lifecycle_stage == LifecycleStage::Reauthoring
                    || action.planning_snapshot_id.is_some()
                        != action.planning_snapshot_digest.is_some()
            })
        {
            return Err(de::Error::custom("invalid parent completion basis"));
        }
        Ok(Self {
            workspace_id: wire.workspace_id,
            parent_path: wire.parent_path,
            snapshot_id: wire.snapshot_id,
            snapshot_digest: wire.snapshot_digest,
            required_member_paths: wire.required_member_paths,
            required_actions: wire.required_actions,
            required_actions_digest: wire.required_actions_digest,
        })
    }
}

impl ParentCompletionBasis {
    pub(super) const fn workspace_id(&self) -> &WorkspaceId {
        &self.workspace_id
    }

    pub(super) const fn parent_path(&self) -> &HierarchyPath {
        &self.parent_path
    }

    pub(super) const fn snapshot_id(&self) -> &PlanningSnapshotId {
        &self.snapshot_id
    }

    pub(super) const fn snapshot_digest(&self) -> &ContentDigest {
        &self.snapshot_digest
    }

    pub(super) fn required_member_paths(&self) -> &[HierarchyPath] {
        &self.required_member_paths
    }

    pub(super) fn required_actions(&self) -> &[ParentCompletionActionEvidence] {
        &self.required_actions
    }

    pub(super) const fn required_actions_digest(&self) -> &ContextDigest {
        &self.required_actions_digest
    }
}

fn sort_completion_actions(actions: &mut [ParentCompletionActionEvidence]) {
    actions.sort_by(|left, right| {
        left.target_path
            .cmp(&right.target_path)
            .then_with(|| {
                action_kind_order(left.action_kind).cmp(&action_kind_order(right.action_kind))
            })
            .then_with(|| left.lifecycle_stage.cmp(&right.lifecycle_stage))
            .then_with(|| left.generation.cmp(&right.generation))
            .then_with(|| left.action_id.cmp(&right.action_id))
    });
}

const fn action_kind_order(action: ActionKind) -> u8 {
    match action {
        ActionKind::Author => 0,
        ActionKind::Implement => 1,
        ActionKind::Review => 2,
        ActionKind::Verify => 3,
        ActionKind::Generate => 4,
        ActionKind::Publish => 5,
    }
}

fn completion_actions_digest(actions: &[ParentCompletionActionEvidence]) -> ContextDigest {
    ContextDigest::parse(sha256::digest_hex(
        &serde_json::to_vec(actions).expect("completion action evidence is always serializable"),
    ))
    .expect("sha256 produces a canonical context digest")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ParentCompletionReason {
    UnknownParent,
    ForeignWorkspace,
    ArchivedParent,
    TaskNotEligible,
    AcceptedSnapshotAbsent,
    ParentAbsentFromAcceptedSnapshot,
    NoTaskBearingDescendant,
    ProjectStageNotComplete,
    TaskImplementationNotAccepted(HierarchyPath),
    TaskReviewNotAccepted(HierarchyPath),
    CycleHolisticReviewNotAccepted(HierarchyPath),
    InitiativeSprawlReviewNotAccepted(HierarchyPath),
    InitiativeSemverNotAccepted(HierarchyPath),
    AuthorizedPublicationNotAccepted(HierarchyPath),
}

impl ParentCompletionReason {
    pub(super) const fn code(&self) -> &'static str {
        match self {
            Self::UnknownParent => "unknown_parent",
            Self::ForeignWorkspace => "foreign_workspace",
            Self::ArchivedParent => "archived_parent",
            Self::TaskNotEligible => "task_not_eligible",
            Self::AcceptedSnapshotAbsent => "accepted_snapshot_absent",
            Self::ParentAbsentFromAcceptedSnapshot => "parent_absent_from_accepted_snapshot",
            Self::NoTaskBearingDescendant => "no_task_bearing_descendant",
            Self::ProjectStageNotComplete => "project_stage_not_complete",
            Self::TaskImplementationNotAccepted(_) => "task_implementation_not_accepted",
            Self::TaskReviewNotAccepted(_) => "task_review_not_accepted",
            Self::CycleHolisticReviewNotAccepted(_) => "cycle_holistic_review_not_accepted",
            Self::InitiativeSprawlReviewNotAccepted(_) => "initiative_sprawl_review_not_accepted",
            Self::InitiativeSemverNotAccepted(_) => "initiative_semver_not_accepted",
            Self::AuthorizedPublicationNotAccepted(_) => "authorized_publication_not_accepted",
        }
    }

    pub(super) const fn missing_action_path(&self) -> Option<&HierarchyPath> {
        match self {
            Self::TaskImplementationNotAccepted(path)
            | Self::TaskReviewNotAccepted(path)
            | Self::CycleHolisticReviewNotAccepted(path)
            | Self::InitiativeSprawlReviewNotAccepted(path)
            | Self::InitiativeSemverNotAccepted(path)
            | Self::AuthorizedPublicationNotAccepted(path) => Some(path),
            Self::UnknownParent
            | Self::ForeignWorkspace
            | Self::ArchivedParent
            | Self::TaskNotEligible
            | Self::AcceptedSnapshotAbsent
            | Self::ParentAbsentFromAcceptedSnapshot
            | Self::NoTaskBearingDescendant
            | Self::ProjectStageNotComplete => None,
        }
    }
}

pub(super) struct ParentCompletionEvaluator;

impl ParentCompletionEvaluator {
    pub(super) fn evaluate(
        workspace_id: &WorkspaceId,
        parent_path: &HierarchyPath,
        entity: Option<&ParentCompletionEntity>,
        accepted_snapshot: Option<&AcceptedParentSnapshot>,
        project_stage: Option<LifecycleStage>,
        actions: &[CompletionActionEvidence],
    ) -> Result<ParentCompletionBasis, ParentCompletionReason> {
        let entity = entity.ok_or(ParentCompletionReason::UnknownParent)?;
        if &entity.workspace_id != workspace_id || &entity.path != parent_path {
            return Err(ParentCompletionReason::ForeignWorkspace);
        }
        if entity.archived {
            return Err(ParentCompletionReason::ArchivedParent);
        }
        if parent_path.kind() == EntityKind::Task {
            return Err(ParentCompletionReason::TaskNotEligible);
        }
        let snapshot = accepted_snapshot.ok_or(ParentCompletionReason::AcceptedSnapshotAbsent)?;
        if &snapshot.workspace_id != workspace_id {
            return Err(ParentCompletionReason::ForeignWorkspace);
        }
        if !snapshot.members.contains(parent_path) {
            return Err(ParentCompletionReason::ParentAbsentFromAcceptedSnapshot);
        }

        let tasks = snapshot
            .members
            .iter()
            .filter(|member| {
                member.kind() == EntityKind::Task && member.is_descendant_of(parent_path)
            })
            .cloned()
            .collect::<Vec<_>>();
        if tasks.is_empty() {
            return Err(ParentCompletionReason::NoTaskBearingDescendant);
        }

        let cycles = snapshot
            .members
            .iter()
            .filter(|member| {
                member.kind() == EntityKind::Cycle
                    && (*member == parent_path || member.is_descendant_of(parent_path))
            })
            .cloned()
            .collect::<Vec<_>>();
        if matches!(parent_path.kind(), EntityKind::Sequence | EntityKind::Cycle)
            && !cycles.iter().any(|cycle| {
                tasks
                    .iter()
                    .any(|task| task.parent().as_ref() == Some(cycle))
            })
        {
            return Err(ParentCompletionReason::NoTaskBearingDescendant);
        }

        let mut required_actions = Vec::new();
        match parent_path.kind() {
            EntityKind::Project => {
                if project_stage != Some(LifecycleStage::Complete) {
                    return Err(ParentCompletionReason::ProjectStageNotComplete);
                }
                required_actions.push(
                    accepted_action_evidence(
                        actions,
                        workspace_id,
                        parent_path,
                        ActionKind::Publish,
                        LifecycleStage::AuthorizedPublication,
                    )
                    .ok_or_else(|| {
                        ParentCompletionReason::AuthorizedPublicationNotAccepted(
                            parent_path.clone(),
                        )
                    })?,
                );
            }
            EntityKind::Initiative | EntityKind::Sequence | EntityKind::Cycle => {
                for task in &tasks {
                    required_actions.push(
                        accepted_action_evidence(
                            actions,
                            workspace_id,
                            task,
                            ActionKind::Implement,
                            LifecycleStage::Implementation,
                        )
                        .ok_or_else(|| {
                            ParentCompletionReason::TaskImplementationNotAccepted(task.clone())
                        })?,
                    );
                    required_actions.push(
                        accepted_action_evidence(
                            actions,
                            workspace_id,
                            task,
                            ActionKind::Review,
                            LifecycleStage::TaskReview,
                        )
                        .ok_or_else(|| {
                            ParentCompletionReason::TaskReviewNotAccepted(task.clone())
                        })?,
                    );
                }
                for cycle in &cycles {
                    required_actions.push(
                        accepted_action_evidence(
                            actions,
                            workspace_id,
                            cycle,
                            ActionKind::Review,
                            LifecycleStage::HolisticCycleReview,
                        )
                        .ok_or_else(|| {
                            ParentCompletionReason::CycleHolisticReviewNotAccepted(cycle.clone())
                        })?,
                    );
                }
                if parent_path.kind() == EntityKind::Initiative {
                    required_actions.push(
                        accepted_action_evidence(
                            actions,
                            workspace_id,
                            parent_path,
                            ActionKind::Review,
                            LifecycleStage::InitiativeSprawlReview,
                        )
                        .ok_or_else(|| {
                            ParentCompletionReason::InitiativeSprawlReviewNotAccepted(
                                parent_path.clone(),
                            )
                        })?,
                    );
                    required_actions.push(
                        accepted_action_evidence(
                            actions,
                            workspace_id,
                            parent_path,
                            ActionKind::Verify,
                            LifecycleStage::SemverClassification,
                        )
                        .ok_or_else(|| {
                            ParentCompletionReason::InitiativeSemverNotAccepted(parent_path.clone())
                        })?,
                    );
                }
            }
            EntityKind::Task => return Err(ParentCompletionReason::TaskNotEligible),
        }
        sort_completion_actions(&mut required_actions);
        required_actions.dedup();
        let mut required_member_paths = tasks;
        if matches!(
            parent_path.kind(),
            EntityKind::Initiative | EntityKind::Sequence | EntityKind::Cycle
        ) {
            required_member_paths.extend(cycles);
        }
        required_member_paths.sort();
        required_member_paths.dedup();
        let required_actions_digest = completion_actions_digest(&required_actions);
        Ok(ParentCompletionBasis {
            workspace_id: workspace_id.clone(),
            parent_path: parent_path.clone(),
            snapshot_id: snapshot.snapshot_id.clone(),
            snapshot_digest: snapshot.snapshot_digest.clone(),
            required_member_paths,
            required_actions,
            required_actions_digest,
        })
    }
}

fn accepted_action_evidence(
    actions: &[CompletionActionEvidence],
    workspace_id: &WorkspaceId,
    target_path: &HierarchyPath,
    action_kind: ActionKind,
    stage: LifecycleStage,
) -> Option<ParentCompletionActionEvidence> {
    let current_generation = actions
        .iter()
        .filter(|action| {
            !action.invalidated
                && &action.workspace_id == workspace_id
                && &action.target_path == target_path
                && action.action == action_kind
                && action.stage == stage
        })
        .map(|action| action.generation)
        .max()?;
    let current = actions
        .iter()
        .filter(|action| {
            !action.invalidated
                && &action.workspace_id == workspace_id
                && &action.target_path == target_path
                && action.action == action_kind
                && action.stage == stage
                && action.generation == current_generation
        })
        .collect::<Vec<_>>();
    match current.as_slice() {
        [action] if action.accepted => Some(ParentCompletionActionEvidence::frozen(action)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coordination::{
        domain::{
            AssignmentId, ContentDigest, EntityId, LifecycleStage, PlanningSnapshotId, WorkspaceId,
            WorkspaceIncarnationId,
        },
        lifecycle::{parse_stage, stage_text},
        path::HierarchyPath,
        role::LifecycleStageInput,
    };

    #[test]
    fn parent_reauthoring_model_normalizes_reason_generation_and_request_keys() {
        let exact_ascii = "a".repeat(2_048);
        let exact_multibyte = "é".repeat(1_024);
        assert_eq!(
            ParentReauthoringReason::normalize(format!("  {exact_ascii}  "))
                .expect("trimmed exact ASCII reason")
                .as_str(),
            exact_ascii
        );
        assert_eq!(
            ParentReauthoringReason::normalize(exact_multibyte.clone())
                .expect("exact multibyte reason")
                .as_str(),
            exact_multibyte
        );
        assert!(ParentReauthoringReason::normalize("").is_err());
        assert!(ParentReauthoringReason::normalize(" \t ").is_err());
        assert!(ParentReauthoringReason::normalize(format!("{}a", "é".repeat(1_024))).is_err());
        assert!(ParentReauthoringReason::normalize("line one\r\nline two").is_err());
        assert!(ParentReauthoringReason::normalize("reason\0").is_err());

        assert!(ParentReauthoringGeneration::new(0).is_err());
        assert!(ParentReauthoringGeneration::new(i64::MAX as u64).is_ok());
        assert!(ParentReauthoringGeneration::new(i64::MAX as u64 + 1).is_err());
        let zero = ParentReauthoringGenerationCursor::new(0).expect("zero readback generation");
        assert_eq!(zero.advance().expect("first generation").get(), 1);
        assert!(
            ParentReauthoringGenerationCursor::new(i64::MAX as u64)
                .expect("maximum cursor")
                .advance()
                .is_err()
        );

        let workspace = WorkspaceId::generate();
        let incarnation = WorkspaceIncarnationId::generate();
        let base = ParentReauthoringOpenCommand::normalize(
            workspace.clone(),
            incarnation.clone(),
            "P01/I01/S01/C01",
            0,
            "  add follow-up coverage  ",
        )
        .expect("normalized command");
        assert_eq!(base.reason().as_str(), "add follow-up coverage");
        assert_eq!(base.scope().parent().to_string(), "P01/I01/S01/C01");
        assert_eq!(base.expected_generation().get(), 0);
        let base_json = serde_json::to_string(&base).expect("serialize normalized open command");
        let decoded_base = serde_json::from_str::<ParentReauthoringOpenCommand>(&base_json)
            .expect("deserialize normalized open command");
        assert_eq!(decoded_base, base);
        assert_eq!(decoded_base.request_key(), base.request_key());

        let changed_incarnation = ParentReauthoringOpenCommand::normalize(
            workspace.clone(),
            WorkspaceIncarnationId::generate(),
            "P01/I01/S01/C01",
            0,
            "add follow-up coverage",
        )
        .expect("changed incarnation");
        let changed_path = ParentReauthoringOpenCommand::normalize(
            workspace.clone(),
            incarnation.clone(),
            "P01/I01/S02",
            0,
            "add follow-up coverage",
        )
        .expect("changed path");
        let changed_generation = ParentReauthoringOpenCommand::normalize(
            workspace.clone(),
            incarnation.clone(),
            "P01/I01/S01/C01",
            1,
            "add follow-up coverage",
        )
        .expect("changed generation");
        let changed_reason = ParentReauthoringOpenCommand::normalize(
            workspace,
            incarnation,
            "P01/I01/S01/C01",
            0,
            "add another branch",
        )
        .expect("changed reason");
        let keys = [
            base.request_key(),
            changed_incarnation.request_key(),
            changed_path.request_key(),
            changed_generation.request_key(),
            changed_reason.request_key(),
        ];
        assert_eq!(
            keys.iter().collect::<std::collections::BTreeSet<_>>().len(),
            keys.len()
        );
        assert!(keys.iter().all(|key| key.as_str().starts_with("sha256:")));

        assert!(ParentReauthoringScope::parse("P01/I01/S01/C01/T01").is_err());
        assert!(serde_json::from_str::<ParentReauthoringScope>("\"P01/I01/S01/C01/T01\"").is_err());
        assert!(ParentInterruptedStage::new(LifecycleStage::Reauthoring).is_err());
        let scope = ParentReauthoringScope::parse("P01/I01").expect("parent scope");
        assert!(scope.contains_exact(&HierarchyPath::parse("P01/I01").unwrap()));
        assert!(!scope.contains_exact(&HierarchyPath::parse("P01/I01/S01").unwrap()));
    }

    #[test]
    fn session_identity_state_result_and_readback_round_trip_closed_values() {
        let session_id = ParentReauthoringSessionId::generate();
        assert_eq!(
            ParentReauthoringSessionId::parse(session_id.as_str()).expect("UUIDv7 round trip"),
            session_id
        );
        assert!(ParentReauthoringSessionId::parse(uuid::Uuid::new_v4().to_string()).is_err());
        assert_eq!(stage_text(LifecycleStage::Reauthoring), "reauthoring");
        assert_eq!(
            parse_stage("reauthoring").unwrap(),
            LifecycleStage::Reauthoring
        );
        assert_eq!(
            serde_json::to_string(&LifecycleStageInput::Reauthoring).unwrap(),
            "\"reauthoring\""
        );
        assert_eq!(
            LifecycleStageInput::from(LifecycleStage::Reauthoring),
            LifecycleStageInput::Reauthoring
        );

        for state in [
            ParentReauthoringSessionState::Authoring,
            ParentReauthoringSessionState::CandidateReview,
            ParentReauthoringSessionState::Resumed,
            ParentReauthoringSessionState::Returned,
        ] {
            let encoded = serde_json::to_string(&state).expect("serialize state");
            assert_eq!(
                serde_json::from_str::<ParentReauthoringSessionState>(&encoded)
                    .expect("deserialize state"),
                state
            );
        }

        let readback =
            ParentReauthoringReadback::eligible(ParentReauthoringGenerationCursor::new(7).unwrap());
        assert_eq!(readback.generation().get(), 7);
        assert_eq!(readback.state(), ParentReauthoringReadbackState::Eligible);
        let active = ParentReauthoringReadback::reauthoring(
            ParentReauthoringGeneration::new(8).unwrap(),
            session_id.clone(),
            ParentInterruptedStage::new(LifecycleStage::Complete).unwrap(),
            ParentReauthoringSequence::new(11).unwrap(),
        );
        let active_json = serde_json::to_string(&active).unwrap();
        assert_eq!(
            serde_json::from_str::<ParentReauthoringReadback>(&active_json).unwrap(),
            active
        );
        assert!(
            serde_json::from_value::<ParentReauthoringReadback>(serde_json::json!({
                "state": "eligible",
                "generation": 8,
                "session_id": session_id,
                "interrupted_stage": null,
                "opened_sequence": null
            }))
            .is_err()
        );

        let workspace = WorkspaceId::generate();
        let command = ParentReauthoringOpenCommand::normalize(
            workspace.clone(),
            WorkspaceIncarnationId::generate(),
            "P01/I01/S01/C01",
            7,
            "add one task",
        )
        .unwrap();
        let required_actions = vec![ParentCompletionActionEvidence::frozen(
            &CompletionActionEvidence::current(
                "accepted-action",
                workspace.clone(),
                HierarchyPath::parse("P01/I01/S01/C01/T01").unwrap(),
                1,
                ActionKind::Review,
                LifecycleStage::TaskReview,
                true,
            )
            .unwrap(),
        )];
        let required_actions_digest = completion_actions_digest(&required_actions);
        let basis = ParentCompletionBasis {
            workspace_id: workspace,
            parent_path: HierarchyPath::parse("P01/I01/S01/C01").unwrap(),
            snapshot_id: PlanningSnapshotId::generate(),
            snapshot_digest: ContentDigest::parse(format!("sha256:{}", "d".repeat(64))).unwrap(),
            required_member_paths: vec![HierarchyPath::parse("P01/I01/S01/C01/T01").unwrap()],
            required_actions,
            required_actions_digest,
        };
        let session = ParentReauthoringSession::open(
            ParentReauthoringSessionId::generate(),
            &command,
            EntityId::generate(),
            EntityId::generate(),
            basis,
            ParentInterruptedStage::new(LifecycleStage::Complete).unwrap(),
            AssignmentId::generate(),
            ParentReauthoringActionGeneration::new(1).unwrap(),
            ParentReauthoringSequence::new(11).unwrap(),
            WorkspaceAllocationCursor::new(1).unwrap(),
        )
        .unwrap();
        let result = session.result();
        let result_json = serde_json::to_value(&result).unwrap();
        assert_eq!(result_json["generation"], 8);
        assert_eq!(
            serde_json::from_value::<ParentReauthoringOpenResult>(result_json.clone()).unwrap(),
            result
        );
        let mut invalid_result = result_json;
        invalid_result["state"] = serde_json::json!("returned");
        assert!(serde_json::from_value::<ParentReauthoringOpenResult>(invalid_result).is_err());
    }
}
