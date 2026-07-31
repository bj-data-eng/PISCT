use super::transaction_boundary::StoreSql as _;

use std::{
    fmt,
    path::{Path, PathBuf},
    process::Command,
};

use serde::{Deserialize, Serialize};
use turso::{Connection, Error as TursoError, Value};

use super::sha256;

use super::{
    domain::{
        AssignmentId, ContentDigest, GitObjectId, GitOperationId, GitReference, ModelError,
        WorkspaceId,
    },
    git_adapter::{GitAdapterError, inspect_worktree},
    git_journal::{GitJournalError, append_checkpoint},
    path::{EntityKind, HierarchyPath},
    store::CoordinationStore,
    transaction_boundary::{MutationClassification, MutationProcedure},
};

#[derive(Debug)]
pub(super) enum PublicationError {
    Backend(TursoError),
    Serialize(serde_json::Error),
    Adapter(GitAdapterError),
    Join(tokio::task::JoinError),
    Model(ModelError),
    InvalidRemote,
    InvalidTarget,
    AssignmentNotReserved,
    UnknownOperation(GitOperationId),
    MissingAttestation,
    AttestationMismatch,
    AttestationUnavailable(String),
    Stale,
    GitFailed(String),
    ExternalOutcomeUnknown(String),
    Interrupted(&'static str),
    Journal(GitJournalError),
}

impl fmt::Display for PublicationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Backend(error) => write!(formatter, "publication store failed: {error}"),
            Self::Serialize(error) => write!(formatter, "publication data is invalid: {error}"),
            Self::Adapter(error) => error.fmt(formatter),
            Self::Join(error) => write!(formatter, "blocking publication failed: {error}"),
            Self::Model(error) => error.fmt(formatter),
            Self::InvalidRemote => formatter.write_str("publication remote name is invalid"),
            Self::InvalidTarget => formatter.write_str("publication target is invalid"),
            Self::AssignmentNotReserved => {
                formatter.write_str("publication requires a reserved assignment worktree")
            }
            Self::UnknownOperation(id) => {
                write!(formatter, "publication operation '{id}' does not exist")
            }
            Self::MissingAttestation => {
                formatter.write_str("publication requires an exact one-use attestation")
            }
            Self::AttestationMismatch => {
                formatter.write_str("publication attestation does not match the prepared operation")
            }
            Self::AttestationUnavailable(state) => {
                write!(formatter, "publication attestation is {state}")
            }
            Self::Stale => formatter.write_str("publication scope or Git HEAD is stale"),
            Self::GitFailed(output) => {
                write!(formatter, "canonical Git publication failed: {output}")
            }
            Self::ExternalOutcomeUnknown(output) => {
                write!(
                    formatter,
                    "publication outcome requires reconciliation: {output}"
                )
            }
            Self::Interrupted(boundary) => {
                write!(
                    formatter,
                    "simulated publication interruption at {boundary}"
                )
            }
            Self::Journal(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for PublicationError {}

impl From<TursoError> for PublicationError {
    fn from(error: TursoError) -> Self {
        Self::Backend(error)
    }
}

impl From<serde_json::Error> for PublicationError {
    fn from(error: serde_json::Error) -> Self {
        Self::Serialize(error)
    }
}

impl From<GitAdapterError> for PublicationError {
    fn from(error: GitAdapterError) -> Self {
        Self::Adapter(error)
    }
}

impl From<GitJournalError> for PublicationError {
    fn from(error: GitJournalError) -> Self {
        Self::Journal(error)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub(super) struct RemoteName(String);

impl RemoteName {
    pub(super) fn new(value: impl Into<String>) -> Result<Self, PublicationError> {
        let value = value.into();
        if value.is_empty()
            || value.starts_with(['-', '.'])
            || value.ends_with('.')
            || !value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
        {
            return Err(PublicationError::InvalidRemote);
        }
        Ok(Self(value))
    }

    fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "target", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum PublicationTarget {
    Push {
        remote: RemoteName,
        destination: GitReference,
    },
    Fsck,
}

impl PublicationTarget {
    const fn mutation_classification(&self) -> MutationClassification {
        match self {
            Self::Push { .. } => MutationClassification::PublicationPreparePush,
            Self::Fsck => MutationClassification::PublicationPrepareFsck,
        }
    }

    pub(super) fn push(
        remote: RemoteName,
        destination: impl Into<String>,
    ) -> Result<Self, PublicationError> {
        let destination = GitReference::normalize(destination).map_err(PublicationError::Model)?;
        if !valid_publication_ref(destination.as_str()) {
            return Err(PublicationError::InvalidTarget);
        }
        Ok(Self::Push {
            remote,
            destination,
        })
    }

    const fn kind(&self) -> &'static str {
        match self {
            Self::Push { .. } => "push",
            Self::Fsck => "fsck",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PreparedPublication {
    operation_id: GitOperationId,
    prepared_digest: ContentDigest,
    project_path: HierarchyPath,
    target: PublicationTarget,
    snapshot_digest: ContentDigest,
    expected_head: GitObjectId,
}

impl PreparedPublication {
    pub(super) const fn operation_id(&self) -> &GitOperationId {
        &self.operation_id
    }

    pub(super) const fn prepared_digest(&self) -> &ContentDigest {
        &self.prepared_digest
    }

    pub(super) const fn expected_head(&self) -> &GitObjectId {
        &self.expected_head
    }

    pub(super) fn attest(
        &self,
        one_use_proof: impl Into<String>,
    ) -> Result<PublicationAttestation, PublicationError> {
        PublicationAttestation::new(
            self.project_path.clone(),
            self.target.clone(),
            self.snapshot_digest.clone(),
            self.expected_head.clone(),
            self.prepared_digest.clone(),
            one_use_proof.into(),
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PublicationAttestation {
    project_path: HierarchyPath,
    target: PublicationTarget,
    snapshot_digest: ContentDigest,
    expected_head: GitObjectId,
    prepared_operation_digest: ContentDigest,
    one_use_proof: String,
}

impl PublicationAttestation {
    fn new(
        project_path: HierarchyPath,
        target: PublicationTarget,
        snapshot_digest: ContentDigest,
        expected_head: GitObjectId,
        prepared_operation_digest: ContentDigest,
        one_use_proof: String,
    ) -> Result<Self, PublicationError> {
        if project_path.kind() != EntityKind::Project
            || one_use_proof.len() < 16
            || one_use_proof.len() > 512
            || one_use_proof.chars().any(char::is_control)
        {
            return Err(PublicationError::AttestationMismatch);
        }
        Ok(Self {
            project_path,
            target,
            snapshot_digest,
            expected_head,
            prepared_operation_digest,
            one_use_proof,
        })
    }

    fn digest(&self) -> Result<ContentDigest, PublicationError> {
        let mut framed = b"surgeist-agent:coordination:publication-attestation:v1".to_vec();
        for value in [
            self.project_path.to_string(),
            self.target.kind().to_owned(),
            serde_json::to_string(&self.target)?,
            self.snapshot_digest.as_str().to_owned(),
            self.expected_head.as_str().to_owned(),
            self.prepared_operation_digest.as_str().to_owned(),
            self.one_use_proof.clone(),
        ] {
            append_part(&mut framed, value.as_bytes());
        }
        ContentDigest::parse(sha256::digest_hex(&framed)).map_err(PublicationError::Model)
    }
}

#[derive(Debug, Clone)]
struct StoredPublication {
    operation_id: GitOperationId,
    workspace_id: WorkspaceId,
    project_path: HierarchyPath,
    state: String,
    prepared_digest: ContentDigest,
    expected_head: GitObjectId,
    worktree_root: PathBuf,
    git_directory: PathBuf,
    repository_directory: PathBuf,
    head_reference: String,
    snapshot_digest: ContentDigest,
    target: PublicationTarget,
    external_before: Option<ExternalObservation>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "external", rename_all = "snake_case", deny_unknown_fields)]
enum ExternalObservation {
    Push { object: Option<GitObjectId> },
    Fsck,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PublicationStop {
    Continue,
    AfterConsuming,
    AfterExternalBeforeApplied,
    AfterExternalApplied,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PublicationAdvanceDecision {
    CompleteRecordedPush,
    CompleteRecordedFsck,
    RecordExternalAppliedPush,
    RecordExternalAppliedFsck,
    InspectExternalPush,
    InspectExternalFsck,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StoredPublicationState {
    Prepared,
    GitCommitted,
    ExternalApplied,
    FailedNoMutation,
    Recorded,
    Cancelled,
}

impl StoredPublicationState {
    fn parse(state: &str) -> Result<Self, PublicationError> {
        match state {
            "prepared" => Ok(Self::Prepared),
            "git_committed" => Ok(Self::GitCommitted),
            "external_applied" => Ok(Self::ExternalApplied),
            "failed_no_mutation" => Ok(Self::FailedNoMutation),
            "recorded" => Ok(Self::Recorded),
            "cancelled" => Ok(Self::Cancelled),
            other => Err(PublicationError::AttestationUnavailable(other.to_owned())),
        }
    }
}

impl PublicationAdvanceDecision {
    fn select(state: &str, target: &PublicationTarget) -> Result<Self, PublicationError> {
        match (StoredPublicationState::parse(state)?, target) {
            (StoredPublicationState::Recorded, PublicationTarget::Push { .. }) => {
                Ok(Self::CompleteRecordedPush)
            }
            (StoredPublicationState::Recorded, PublicationTarget::Fsck) => {
                Ok(Self::CompleteRecordedFsck)
            }
            (StoredPublicationState::ExternalApplied, PublicationTarget::Push { .. }) => {
                Ok(Self::RecordExternalAppliedPush)
            }
            (StoredPublicationState::ExternalApplied, PublicationTarget::Fsck) => {
                Ok(Self::RecordExternalAppliedFsck)
            }
            (
                StoredPublicationState::Prepared
                | StoredPublicationState::GitCommitted
                | StoredPublicationState::FailedNoMutation
                | StoredPublicationState::Cancelled,
                PublicationTarget::Push { .. },
            ) => Ok(Self::InspectExternalPush),
            (
                StoredPublicationState::Prepared
                | StoredPublicationState::GitCommitted
                | StoredPublicationState::FailedNoMutation
                | StoredPublicationState::Cancelled,
                PublicationTarget::Fsck,
            ) => Ok(Self::InspectExternalFsck),
        }
    }
}

#[cfg(test)]
define_stateful_decision_catalog!(
    PublicationAdvanceDecision,
    {
        PublicationAdvanceDecision::CompleteRecordedPush => (
                "git_publication.advance",
                "complete_recorded_push",
                "coordinator_publish.publication_attestation_push",
            ),
        PublicationAdvanceDecision::CompleteRecordedFsck => (
                "git_publication.advance",
                "complete_recorded_fsck",
                "coordinator_publish.publication_attestation_fsck",
            ),
        PublicationAdvanceDecision::RecordExternalAppliedPush => (
                "git_publication.advance",
                "record_external_applied_push",
                "coordinator_publish.publication_attestation_push",
            ),
        PublicationAdvanceDecision::RecordExternalAppliedFsck => (
                "git_publication.advance",
                "record_external_applied_fsck",
                "coordinator_publish.publication_attestation_fsck",
            ),
        PublicationAdvanceDecision::InspectExternalPush => (
                "git_publication.advance",
                "inspect_external_push",
                "coordinator_publish.publication_attestation_push",
            ),
        PublicationAdvanceDecision::InspectExternalFsck => (
                "git_publication.advance",
                "inspect_external_fsck",
                "coordinator_publish.publication_attestation_fsck",
            ),
    }
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PublicationExternalDecision {
    RecordObservedPush,
    RejectChangedPush,
    RejectChangedFsck,
    ExecutePush,
    ExecuteFsck,
}

impl PublicationExternalDecision {
    const fn select(target: &PublicationTarget, contains_expected: bool, changed: bool) -> Self {
        match target {
            PublicationTarget::Push { .. } => match (contains_expected, changed) {
                (true, true | false) => Self::RecordObservedPush,
                (false, true) => Self::RejectChangedPush,
                (false, false) => Self::ExecutePush,
            },
            PublicationTarget::Fsck => match changed {
                true => Self::RejectChangedFsck,
                false => Self::ExecuteFsck,
            },
        }
    }
}

#[cfg(test)]
define_stateful_decision_catalog!(
    PublicationExternalDecision,
    {
        PublicationExternalDecision::RecordObservedPush => (
                "git_publication.external",
                "record_observed_push",
                "coordinator_publish.publication_attestation_push",
            ),
        PublicationExternalDecision::RejectChangedPush => (
                "git_publication.external",
                "reject_changed_push",
                "coordinator_publish.publication_attestation_push",
            ),
        PublicationExternalDecision::RejectChangedFsck => (
                "git_publication.external",
                "reject_changed_fsck",
                "coordinator_publish.publication_attestation_fsck",
            ),
        PublicationExternalDecision::ExecutePush => (
                "git_publication.external",
                "execute_push",
                "coordinator_publish.publication_attestation_push",
            ),
        PublicationExternalDecision::ExecuteFsck => (
                "git_publication.external",
                "execute_fsck",
                "coordinator_publish.publication_attestation_fsck",
            ),
    }
);

impl CoordinationStore {
    pub(super) async fn require_recorded_publication_operation(
        &self,
        assignment_id: &AssignmentId,
    ) -> Result<(), PublicationError> {
        let connection = self.database.connect()?;
        let mut rows = connection
            .sql_query(
                "SELECT operation.state, attestation.state
                 FROM coordination_git_operations operation
                 LEFT JOIN coordination_publication_attestations attestation
                   ON attestation.operation_id = operation.operation_id
                 WHERE operation.assignment_id = ?
                   AND operation.operation_kind = 'publication'
                   AND NOT EXISTS (
                       SELECT 1 FROM coordination_publication_attestations unavailable
                       WHERE unavailable.operation_id = operation.operation_id
                         AND unavailable.state IN ('cancelled', 'superseded')
                   )
                 ORDER BY operation.rowid DESC LIMIT 1",
                vec![Value::Text(assignment_id.to_string())],
            )
            .await?;
        let row = rows
            .next()
            .await?
            .ok_or(PublicationError::MissingAttestation)?;
        let state = row.get::<String>(0)?;
        let attestation_state = row.get::<Option<String>>(1)?;
        if state != "recorded" {
            return Err(PublicationError::AttestationUnavailable(state));
        }
        match attestation_state.as_deref() {
            Some("consumed") => Ok(()),
            Some(state) => Err(PublicationError::AttestationUnavailable(state.to_owned())),
            None => Err(PublicationError::MissingAttestation),
        }
    }

    pub(super) async fn prepare_publication_operation(
        &self,
        assignment_id: &AssignmentId,
        project_path: &HierarchyPath,
        snapshot_digest: ContentDigest,
        target: PublicationTarget,
    ) -> Result<PreparedPublication, PublicationError> {
        if project_path.kind() != EntityKind::Project {
            return Err(PublicationError::InvalidTarget);
        }
        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction = super::transaction_boundary::begin_mutation(
            &mut connection,
            MutationProcedure::PreparePublicationOperation,
            target.mutation_classification(),
        )
        .await?;
        let basis = publication_basis(&transaction, assignment_id).await?;
        if let Some(existing) = matching_publication_operation(
            &transaction,
            assignment_id,
            project_path,
            &snapshot_digest,
            &target,
        )
        .await?
        {
            return Ok(existing);
        }
        if basis.active_assignment.as_ref() != Some(assignment_id) {
            return Err(PublicationError::AssignmentNotReserved);
        }
        let _repository = self
            .repository_mutation_guard(
                basis
                    .repository_directory
                    .to_str()
                    .ok_or(PublicationError::InvalidTarget)?,
            )
            .await;
        let observation = inspect_worktree(&basis.worktree_root).await?;
        if observation.git_directory().as_str() != basis.git_directory.to_string_lossy()
            || observation.head_reference() != basis.head_reference
            || observation.head_commit() != &basis.expected_head
        {
            return Err(PublicationError::Stale);
        }
        let operation_id = GitOperationId::generate();
        let target_json = serde_json::to_string(&target)?;
        let prepared_digest = publication_prepared_digest(
            &operation_id,
            project_path,
            &target_json,
            &snapshot_digest,
            &basis.expected_head,
        )?;
        transaction
            .sql_execute(
                "INSERT INTO coordination_git_operations (
                    operation_id, workspace_id, assignment_id, project_path, operation_kind,
                    state, prepared_digest, expected_head, resulting_commit, worktree_root,
                    git_directory, head_reference, snapshot_digest, project_folder,
                    target_json, failure
                 ) VALUES (?, ?, ?, ?, 'publication', 'prepared', ?, ?, NULL, ?, ?, ?, ?, NULL, ?, NULL)",
                vec![
                    Value::Text(operation_id.to_string()),
                    Value::Text(basis.workspace_id.to_string()),
                    Value::Text(assignment_id.to_string()),
                    Value::Text(project_path.to_string()),
                    Value::Text(prepared_digest.as_str().to_owned()),
                    Value::Text(basis.expected_head.as_str().to_owned()),
                    Value::Text(basis.worktree_root.to_string_lossy().into_owned()),
                    Value::Text(basis.git_directory.to_string_lossy().into_owned()),
                    Value::Text(basis.head_reference),
                    Value::Text(snapshot_digest.as_str().to_owned()),
                    Value::Text(target_json),
                ],
            )
            .await?;
        append_checkpoint(
            &transaction,
            operation_id.as_str(),
            &basis.workspace_id,
            project_path,
            "publication_prepared",
        )
        .await?;
        transaction.commit().await?;
        Ok(PreparedPublication {
            operation_id,
            prepared_digest,
            project_path: project_path.clone(),
            target,
            snapshot_digest,
            expected_head: basis.expected_head,
        })
    }

    pub(super) async fn register_publication_attestation(
        &self,
        operation_id: &GitOperationId,
        attestation: &PublicationAttestation,
    ) -> Result<(), PublicationError> {
        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction = super::transaction_boundary::begin_mutation(
            &mut connection,
            MutationProcedure::RegisterPublicationAttestation,
            MutationClassification::PublicationRegisterAttestation,
        )
        .await?;
        let operation = read_publication(&transaction, operation_id).await?;
        validate_attestation_scope(&operation, attestation)?;
        let digest = attestation.digest()?;
        let mut existing = transaction
            .sql_query(
                "SELECT attestation_digest FROM coordination_publication_attestations
                 WHERE operation_id = ? LIMIT 1",
                vec![Value::Text(operation_id.to_string())],
            )
            .await?;
        if let Some(row) = existing.next().await? {
            if row.get::<String>(0)? != digest.as_str() {
                return Err(PublicationError::AttestationMismatch);
            }
            drop(existing);
            validate_stored_attestation(&transaction, &operation, &digest).await?;
            return Ok(());
        }
        drop(existing);
        if operation.state != "prepared" {
            return Err(PublicationError::AttestationMismatch);
        }
        transaction
            .sql_execute(
                "INSERT INTO coordination_publication_attestations (
                    attestation_digest, operation_id, project_path, publication_kind,
                    target_json, snapshot_digest, expected_head, prepared_operation_digest, state
                 ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'available')",
                vec![
                    Value::Text(digest.as_str().to_owned()),
                    Value::Text(operation_id.to_string()),
                    Value::Text(attestation.project_path.to_string()),
                    Value::Text(attestation.target.kind().to_owned()),
                    Value::Text(serde_json::to_string(&attestation.target)?),
                    Value::Text(attestation.snapshot_digest.as_str().to_owned()),
                    Value::Text(attestation.expected_head.as_str().to_owned()),
                    Value::Text(attestation.prepared_operation_digest.as_str().to_owned()),
                ],
            )
            .await?;
        append_checkpoint(
            &transaction,
            operation_id.as_str(),
            &operation.workspace_id,
            &operation.project_path,
            "attestation_registered",
        )
        .await?;
        transaction.commit().await?;
        Ok(())
    }

    pub(super) async fn execute_publication(
        &self,
        operation_id: &GitOperationId,
        attestation: Option<&PublicationAttestation>,
    ) -> Result<(), PublicationError> {
        let attestation = attestation.ok_or(PublicationError::MissingAttestation)?;
        let digest = attestation.digest()?;
        self.advance_publication(
            operation_id,
            &digest,
            Some(attestation),
            PublicationStop::Continue,
        )
        .await
    }

    #[cfg(test)]
    pub(super) async fn execute_publication_until(
        &self,
        operation_id: &GitOperationId,
        attestation: &PublicationAttestation,
        stop: PublicationStop,
    ) -> Result<(), PublicationError> {
        let digest = attestation.digest()?;
        self.advance_publication(operation_id, &digest, Some(attestation), stop)
            .await
    }

    #[cfg(test)]
    pub(super) async fn reconcile_publication_operation(
        &self,
        operation_id: &GitOperationId,
    ) -> Result<(), PublicationError> {
        let connection = self.database.connect()?;
        let operation = read_publication(&connection, operation_id).await?;
        if operation.state == "recorded" {
            return Ok(());
        }
        let digest = read_operation_attestation_digest(&connection, operation_id).await?;
        self.advance_publication(operation_id, &digest, None, PublicationStop::Continue)
            .await
    }

    async fn advance_publication(
        &self,
        operation_id: &GitOperationId,
        digest: &ContentDigest,
        attestation: Option<&PublicationAttestation>,
        stop: PublicationStop,
    ) -> Result<(), PublicationError> {
        let _writer = self.writer.lock().await;
        let connection = self.database.connect()?;
        let mut operation = read_publication(&connection, operation_id).await?;
        let _repository = self
            .repository_mutation_guard(
                operation
                    .repository_directory
                    .to_str()
                    .ok_or(PublicationError::InvalidTarget)?,
            )
            .await;
        match PublicationAdvanceDecision::select(&operation.state, &operation.target)? {
            PublicationAdvanceDecision::CompleteRecordedPush
            | PublicationAdvanceDecision::CompleteRecordedFsck => {
                if attestation.is_some() {
                    validate_stored_attestation(&connection, &operation, digest).await?;
                }
                return Ok(());
            }
            PublicationAdvanceDecision::RecordExternalAppliedPush
            | PublicationAdvanceDecision::RecordExternalAppliedFsck => {
                if let Some(attestation) = attestation {
                    validate_attestation_scope(&operation, attestation)?;
                }
                validate_stored_attestation(&connection, &operation, digest).await?;
                let observation = inspect_worktree(&operation.worktree_root).await?;
                if observation.git_directory().as_str() != operation.git_directory.to_string_lossy()
                    || observation.head_reference() != operation.head_reference
                    || (attestation.is_some()
                        && observation.head_commit() != &operation.expected_head)
                    || !object_is_commit(&operation.worktree_root, &operation.expected_head)?
                {
                    return Err(PublicationError::Stale);
                }
                return record_publication(&connection, &operation, digest).await;
            }
            PublicationAdvanceDecision::InspectExternalPush
            | PublicationAdvanceDecision::InspectExternalFsck => {}
        }
        if let Some(attestation) = attestation {
            validate_attestation_scope(&operation, attestation)?;
        }
        validate_stored_attestation(&connection, &operation, digest).await?;
        let observation = inspect_worktree(&operation.worktree_root).await?;
        if observation.git_directory().as_str() != operation.git_directory.to_string_lossy()
            || observation.head_reference() != operation.head_reference
            || (attestation.is_some() && observation.head_commit() != &operation.expected_head)
            || !object_is_commit(&operation.worktree_root, &operation.expected_head)?
        {
            return Err(PublicationError::Stale);
        }
        let current_external = observe_external(&operation.worktree_root, &operation.target)?;
        let changed = operation
            .external_before
            .as_ref()
            .is_some_and(|before| before != &current_external);
        match PublicationExternalDecision::select(
            &operation.target,
            external_contains_expected(&current_external, &operation.expected_head),
            changed,
        ) {
            PublicationExternalDecision::RecordObservedPush => {
                mark_external_applied(&connection, &operation, digest).await?;
                if stop == PublicationStop::AfterExternalApplied {
                    return Err(PublicationError::Interrupted("external_applied"));
                }
                record_publication(&connection, &operation, digest).await
            }
            PublicationExternalDecision::RejectChangedPush
            | PublicationExternalDecision::RejectChangedFsck => {
                Err(PublicationError::ExternalOutcomeUnknown(
                    "external destination differs from the durable pre-execution observation"
                        .to_owned(),
                ))
            }
            PublicationExternalDecision::ExecutePush | PublicationExternalDecision::ExecuteFsck => {
                execute_external_attempt(
                    &connection,
                    operation_id,
                    &mut operation,
                    digest,
                    current_external,
                    stop,
                )
                .await
            }
        }
    }

    #[cfg(test)]
    pub(super) async fn cancel_publication_attestation(
        &self,
        operation_id: &GitOperationId,
    ) -> Result<(), PublicationError> {
        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction = super::transaction_boundary::begin_mutation(
            &mut connection,
            MutationProcedure::CancelPublicationAttestation,
            MutationClassification::PublicationCancelAttestation,
        )
        .await?;
        let operation = read_publication(&transaction, operation_id).await?;
        transaction
            .sql_execute(
                "UPDATE coordination_publication_attestations SET state = 'cancelled'
                 WHERE operation_id = ? AND state = 'available'",
                vec![Value::Text(operation_id.to_string())],
            )
            .await?;
        append_checkpoint(
            &transaction,
            operation_id.as_str(),
            &operation.workspace_id,
            &operation.project_path,
            "attestation_cancelled",
        )
        .await?;
        transaction.commit().await?;
        Ok(())
    }

    #[cfg(test)]
    pub(super) async fn supersede_publication_attestations(
        &self,
        project_path: &HierarchyPath,
    ) -> Result<(), PublicationError> {
        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction = super::transaction_boundary::begin_mutation(
            &mut connection,
            MutationProcedure::SupersedePublicationAttestations,
            MutationClassification::PublicationSupersedeAttestations,
        )
        .await?;
        let mut rows = transaction
            .sql_query(
                "SELECT operation.operation_id, operation.workspace_id
                 FROM coordination_publication_attestations attestation
                 JOIN coordination_git_operations operation
                   ON operation.operation_id = attestation.operation_id
                 WHERE attestation.project_path = ? AND attestation.state = 'available'",
                vec![Value::Text(project_path.to_string())],
            )
            .await?;
        let mut affected = Vec::new();
        while let Some(row) = rows.next().await? {
            affected.push((
                row.get::<String>(0)?,
                WorkspaceId::parse(row.get::<String>(1)?).map_err(PublicationError::Model)?,
            ));
        }
        drop(rows);
        transaction
            .sql_execute(
                "UPDATE coordination_publication_attestations SET state = 'superseded'
                 WHERE project_path = ? AND state = 'available'",
                vec![Value::Text(project_path.to_string())],
            )
            .await?;
        for (operation_id, workspace_id) in affected {
            append_checkpoint(
                &transaction,
                &operation_id,
                &workspace_id,
                project_path,
                "attestation_superseded",
            )
            .await?;
        }
        transaction.commit().await?;
        Ok(())
    }
}

#[cfg(test)]
pub(super) fn p04_c02_t05_stateful_decision_mappings()
-> Vec<(&'static str, &'static str, &'static str)> {
    PublicationAdvanceDecision::CATALOG_MAPPINGS
        .iter()
        .chain(PublicationExternalDecision::CATALOG_MAPPINGS)
        .copied()
        .collect()
}

async fn execute_external_attempt(
    connection: &Connection,
    operation_id: &GitOperationId,
    operation: &mut StoredPublication,
    digest: &ContentDigest,
    current_external: ExternalObservation,
    stop: PublicationStop,
) -> Result<(), PublicationError> {
    persist_consuming_attempt(
        connection,
        operation_id,
        operation,
        digest,
        &current_external,
    )
    .await?;
    operation.external_before = Some(current_external.clone());
    "prepared".clone_into(&mut operation.state);
    if stop == PublicationStop::AfterConsuming {
        return Err(PublicationError::Interrupted("consuming"));
    }
    let worktree = operation.worktree_root.clone();
    let target = operation.target.clone();
    let expected = operation.expected_head.clone();
    let command_result =
        tokio::task::spawn_blocking(move || canonical_publication(&worktree, &target, &expected))
            .await
            .map_err(PublicationError::Join)?;
    if stop == PublicationStop::AfterExternalBeforeApplied {
        return Err(PublicationError::Interrupted(
            "external command before durable external_applied",
        ));
    }
    match command_result {
        Ok(()) => mark_external_applied(connection, operation, digest).await?,
        Err(failure) => {
            let observed = observe_external(&operation.worktree_root, &operation.target)?;
            if external_contains_expected(&observed, &operation.expected_head) {
                mark_external_applied(connection, operation, digest).await?;
            } else if observed == current_external {
                mark_known_no_mutation(connection, operation, digest, &failure).await?;
                return Err(PublicationError::GitFailed(failure));
            } else {
                return Err(PublicationError::ExternalOutcomeUnknown(failure));
            }
        }
    }
    if stop == PublicationStop::AfterExternalApplied {
        return Err(PublicationError::Interrupted("external_applied"));
    }
    record_publication(connection, operation, digest).await
}

async fn persist_consuming_attempt(
    connection: &Connection,
    operation_id: &GitOperationId,
    operation: &StoredPublication,
    digest: &ContentDigest,
    current_external: &ExternalObservation,
) -> Result<(), PublicationError> {
    let mut transaction_connection = connection.clone();
    let transaction = super::transaction_boundary::begin_mutation(
        &mut transaction_connection,
        MutationProcedure::BeginPublicationAttempt,
        MutationClassification::PublicationBeginAttempt,
    )
    .await?;
    transaction
        .sql_execute(
            "UPDATE coordination_publication_attestations SET state = 'consuming'
             WHERE attestation_digest = ? AND state IN ('available', 'retryable', 'consuming')",
            vec![Value::Text(digest.as_str().to_owned())],
        )
        .await?;
    transaction
        .sql_execute(
            "UPDATE coordination_git_operations
             SET state = 'prepared', external_before = ?, failure = NULL
             WHERE operation_id = ? AND state IN ('prepared', 'failed_no_mutation')",
            vec![
                Value::Text(serde_json::to_string(current_external)?),
                Value::Text(operation_id.to_string()),
            ],
        )
        .await?;
    append_checkpoint(
        &transaction,
        operation_id.as_str(),
        &operation.workspace_id,
        &operation.project_path,
        "attestation_consuming",
    )
    .await?;
    transaction.commit().await?;
    Ok(())
}

#[derive(Debug)]
struct PublicationBasis {
    workspace_id: WorkspaceId,
    active_assignment: Option<AssignmentId>,
    expected_head: GitObjectId,
    worktree_root: PathBuf,
    git_directory: PathBuf,
    repository_directory: PathBuf,
    head_reference: String,
}

async fn matching_publication_operation(
    connection: &Connection,
    assignment_id: &AssignmentId,
    project_path: &HierarchyPath,
    snapshot_digest: &ContentDigest,
    target: &PublicationTarget,
) -> Result<Option<PreparedPublication>, PublicationError> {
    let target_json = serde_json::to_string(target)?;
    let mut rows = connection
        .sql_query(
            "SELECT operation_id FROM coordination_git_operations
             WHERE assignment_id = ? AND operation_kind = 'publication'
               AND project_path = ? AND snapshot_digest = ? AND target_json = ?
               AND state IN (
                   'prepared', 'external_applied', 'failed_no_mutation', 'recorded'
               )
               AND NOT EXISTS (
                   SELECT 1 FROM coordination_publication_attestations attestation
                   WHERE attestation.operation_id = coordination_git_operations.operation_id
                     AND attestation.state IN ('cancelled', 'superseded')
                 )
             ORDER BY rowid DESC LIMIT 2",
            vec![
                Value::Text(assignment_id.to_string()),
                Value::Text(project_path.to_string()),
                Value::Text(snapshot_digest.as_str().to_owned()),
                Value::Text(target_json),
            ],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    let operation_id =
        GitOperationId::parse(row.get::<String>(0)?).map_err(PublicationError::Model)?;
    if rows.next().await?.is_some() {
        return Err(PublicationError::AttestationMismatch);
    }
    let operation = read_publication(connection, &operation_id).await?;
    Ok(Some(PreparedPublication {
        operation_id: operation.operation_id,
        prepared_digest: operation.prepared_digest,
        project_path: operation.project_path,
        target: operation.target,
        snapshot_digest: operation.snapshot_digest,
        expected_head: operation.expected_head,
    }))
}

async fn publication_basis(
    connection: &Connection,
    assignment_id: &AssignmentId,
) -> Result<PublicationBasis, PublicationError> {
    let mut rows = connection
        .sql_query(
            "SELECT assignment.workspace_id, worktree.active_assignment_id,
                    basis.base_commit, worktree.canonical_root, worktree.git_directory,
                    basis.head_reference, repository.common_directory
             FROM coordination_assignments assignment
             JOIN coordination_git_bases basis ON basis.git_basis_id = assignment.git_basis_id
             JOIN coordination_git_worktrees worktree ON worktree.worktree_id = basis.worktree_id
             JOIN coordination_repository_projection repository
               ON repository.repository_id = basis.repository_id
             WHERE assignment.assignment_id = ? LIMIT 1",
            vec![Value::Text(assignment_id.to_string())],
        )
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or(PublicationError::AssignmentNotReserved)?;
    Ok(PublicationBasis {
        workspace_id: WorkspaceId::parse(row.get::<String>(0)?).map_err(PublicationError::Model)?,
        active_assignment: row
            .get::<Option<String>>(1)?
            .map(AssignmentId::parse)
            .transpose()
            .map_err(PublicationError::Model)?,
        expected_head: GitObjectId::parse(row.get::<String>(2)?)
            .map_err(PublicationError::Model)?,
        worktree_root: PathBuf::from(row.get::<String>(3)?),
        git_directory: PathBuf::from(row.get::<String>(4)?),
        head_reference: row.get::<String>(5)?,
        repository_directory: PathBuf::from(row.get::<String>(6)?),
    })
}

async fn read_publication(
    connection: &Connection,
    operation_id: &GitOperationId,
) -> Result<StoredPublication, PublicationError> {
    let mut rows = connection
        .sql_query(
            "SELECT operation.workspace_id, operation.assignment_id, operation.project_path,
                    operation.state, operation.prepared_digest, operation.expected_head,
                    operation.worktree_root, operation.git_directory, operation.head_reference,
                    operation.snapshot_digest, operation.target_json,
                    repository.common_directory, operation.external_before
             FROM coordination_git_operations operation
             JOIN coordination_assignments assignment
               ON assignment.assignment_id = operation.assignment_id
             JOIN coordination_git_bases basis ON basis.git_basis_id = assignment.git_basis_id
             JOIN coordination_repository_projection repository
               ON repository.repository_id = basis.repository_id
             WHERE operation.operation_id = ?
               AND operation.operation_kind = 'publication' LIMIT 1",
            vec![Value::Text(operation_id.to_string())],
        )
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or_else(|| PublicationError::UnknownOperation(operation_id.clone()))?;
    Ok(StoredPublication {
        operation_id: operation_id.clone(),
        workspace_id: WorkspaceId::parse(row.get::<String>(0)?).map_err(PublicationError::Model)?,
        project_path: HierarchyPath::parse(&row.get::<String>(2)?)
            .map_err(|_| PublicationError::InvalidTarget)?,
        state: row.get::<String>(3)?,
        prepared_digest: ContentDigest::parse(row.get::<String>(4)?)
            .map_err(PublicationError::Model)?,
        expected_head: GitObjectId::parse(row.get::<String>(5)?)
            .map_err(PublicationError::Model)?,
        worktree_root: PathBuf::from(row.get::<String>(6)?),
        git_directory: PathBuf::from(row.get::<String>(7)?),
        head_reference: row.get::<String>(8)?,
        snapshot_digest: ContentDigest::parse(row.get::<String>(9)?)
            .map_err(PublicationError::Model)?,
        target: serde_json::from_str(&row.get::<String>(10)?)?,
        repository_directory: PathBuf::from(row.get::<String>(11)?),
        external_before: row
            .get::<Option<String>>(12)?
            .map(|value| serde_json::from_str(&value))
            .transpose()?,
    })
}

fn validate_attestation_scope(
    operation: &StoredPublication,
    attestation: &PublicationAttestation,
) -> Result<(), PublicationError> {
    if operation.project_path != attestation.project_path
        || operation.target != attestation.target
        || operation.snapshot_digest != attestation.snapshot_digest
        || operation.expected_head != attestation.expected_head
        || operation.prepared_digest != attestation.prepared_operation_digest
    {
        return Err(PublicationError::AttestationMismatch);
    }
    Ok(())
}

fn canonical_publication(
    worktree: &Path,
    target: &PublicationTarget,
    expected: &GitObjectId,
) -> Result<(), String> {
    let mut command = Command::new("git");
    command
        .current_dir(worktree)
        .env("GIT_CONFIG_NOSYSTEM", "1");
    match target {
        PublicationTarget::Push {
            remote,
            destination,
        } => {
            let refspec = format!("{}:{}", expected.as_str(), destination.as_str());
            command.args(["push", "--porcelain", "--", remote.as_str(), &refspec]);
        }
        PublicationTarget::Fsck => {
            command.args(["fsck", "--full", "--strict"]);
        }
    }
    let output = command.output().map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    Ok(())
}

fn object_is_commit(worktree: &Path, expected: &GitObjectId) -> Result<bool, PublicationError> {
    let object = format!("{}^{{commit}}", expected.as_str());
    let output = Command::new("git")
        .args(["cat-file", "-e", "--", &object])
        .current_dir(worktree)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .map_err(|error| PublicationError::GitFailed(error.to_string()))?;
    Ok(output.status.success())
}

fn observe_external(
    worktree: &Path,
    target: &PublicationTarget,
) -> Result<ExternalObservation, PublicationError> {
    match target {
        PublicationTarget::Push {
            remote,
            destination,
        } => {
            let output = Command::new("git")
                .args([
                    "ls-remote",
                    "--refs",
                    "--exit-code",
                    "--",
                    remote.as_str(),
                    destination.as_str(),
                ])
                .current_dir(worktree)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .output()
                .map_err(|error| PublicationError::ExternalOutcomeUnknown(error.to_string()))?;
            if output.status.success() {
                let text = String::from_utf8_lossy(&output.stdout);
                let object = text
                    .split_ascii_whitespace()
                    .next()
                    .ok_or_else(|| {
                        PublicationError::ExternalOutcomeUnknown(
                            "ls-remote returned no object".to_owned(),
                        )
                    })
                    .and_then(|value| {
                        GitObjectId::parse(value.to_owned()).map_err(PublicationError::Model)
                    })?;
                Ok(ExternalObservation::Push {
                    object: Some(object),
                })
            } else if output.status.code() == Some(2) {
                Ok(ExternalObservation::Push { object: None })
            } else {
                Err(PublicationError::ExternalOutcomeUnknown(
                    String::from_utf8_lossy(&output.stderr).into_owned(),
                ))
            }
        }
        PublicationTarget::Fsck => Ok(ExternalObservation::Fsck),
    }
}

fn external_contains_expected(observation: &ExternalObservation, expected: &GitObjectId) -> bool {
    matches!(
        observation,
        ExternalObservation::Push {
            object: Some(object)
        } if object == expected
    )
}

#[cfg(test)]
async fn read_operation_attestation_digest(
    connection: &Connection,
    operation_id: &GitOperationId,
) -> Result<ContentDigest, PublicationError> {
    let mut rows = connection
        .sql_query(
            "SELECT attestation_digest FROM coordination_publication_attestations
             WHERE operation_id = ? LIMIT 1",
            vec![Value::Text(operation_id.to_string())],
        )
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or(PublicationError::MissingAttestation)?;
    ContentDigest::parse(row.get::<String>(0)?).map_err(PublicationError::Model)
}

async fn validate_stored_attestation(
    connection: &Connection,
    operation: &StoredPublication,
    digest: &ContentDigest,
) -> Result<(), PublicationError> {
    let mut rows = connection
        .sql_query(
            "SELECT state, project_path, publication_kind, target_json,
                    snapshot_digest, expected_head, prepared_operation_digest
             FROM coordination_publication_attestations
             WHERE attestation_digest = ? AND operation_id = ? LIMIT 1",
            vec![
                Value::Text(digest.as_str().to_owned()),
                Value::Text(operation.operation_id.to_string()),
            ],
        )
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or(PublicationError::AttestationMismatch)?;
    let state = row.get::<String>(0)?;
    if !matches!(state.as_str(), "available" | "consuming" | "retryable") {
        return Err(PublicationError::AttestationUnavailable(state));
    }
    if row.get::<String>(1)? != operation.project_path.to_string()
        || row.get::<String>(2)? != operation.target.kind()
        || row.get::<String>(3)? != serde_json::to_string(&operation.target)?
        || row.get::<String>(4)? != operation.snapshot_digest.as_str()
        || row.get::<String>(5)? != operation.expected_head.as_str()
        || row.get::<String>(6)? != operation.prepared_digest.as_str()
    {
        return Err(PublicationError::AttestationMismatch);
    }
    Ok(())
}

async fn mark_external_applied(
    connection: &Connection,
    operation: &StoredPublication,
    digest: &ContentDigest,
) -> Result<(), PublicationError> {
    let mut transaction_connection = connection.clone();
    let transaction = super::transaction_boundary::begin_mutation(
        &mut transaction_connection,
        MutationProcedure::MarkPublicationExternalApplied,
        MutationClassification::PublicationMarkExternalApplied,
    )
    .await?;
    transaction
        .sql_execute(
            "UPDATE coordination_git_operations
             SET state = 'external_applied', resulting_commit = ?, failure = NULL
             WHERE operation_id = ? AND state IN ('prepared', 'failed_no_mutation', 'external_applied')",
            vec![
                Value::Text(operation.expected_head.as_str().to_owned()),
                Value::Text(operation.operation_id.to_string()),
            ],
        )
        .await?;
    transaction
        .sql_execute(
            "UPDATE coordination_publication_attestations SET state = 'consuming'
             WHERE attestation_digest = ? AND state IN ('available', 'retryable', 'consuming')",
            vec![Value::Text(digest.as_str().to_owned())],
        )
        .await?;
    append_checkpoint(
        &transaction,
        operation.operation_id.as_str(),
        &operation.workspace_id,
        &operation.project_path,
        "publication_external_applied",
    )
    .await?;
    transaction.commit().await?;
    Ok(())
}

async fn mark_known_no_mutation(
    connection: &Connection,
    operation: &StoredPublication,
    digest: &ContentDigest,
    failure: &str,
) -> Result<(), PublicationError> {
    let mut transaction_connection = connection.clone();
    let transaction = super::transaction_boundary::begin_mutation(
        &mut transaction_connection,
        MutationProcedure::MarkPublicationKnownNoMutation,
        MutationClassification::PublicationMarkKnownNoMutation,
    )
    .await?;
    transaction
        .sql_execute(
            "UPDATE coordination_git_operations SET state = 'failed_no_mutation', failure = ?
             WHERE operation_id = ? AND state = 'prepared'",
            vec![
                Value::Text(failure.to_owned()),
                Value::Text(operation.operation_id.to_string()),
            ],
        )
        .await?;
    transaction
        .sql_execute(
            "UPDATE coordination_publication_attestations SET state = 'retryable'
             WHERE attestation_digest = ? AND state = 'consuming'",
            vec![Value::Text(digest.as_str().to_owned())],
        )
        .await?;
    append_checkpoint(
        &transaction,
        operation.operation_id.as_str(),
        &operation.workspace_id,
        &operation.project_path,
        "publication_failed_no_mutation",
    )
    .await?;
    transaction.commit().await?;
    Ok(())
}

async fn record_publication(
    connection: &Connection,
    operation: &StoredPublication,
    digest: &ContentDigest,
) -> Result<(), PublicationError> {
    let mut transaction_connection = connection.clone();
    let transaction = super::transaction_boundary::begin_mutation(
        &mut transaction_connection,
        MutationProcedure::RecordPublication,
        MutationClassification::PublicationRecord,
    )
    .await?;
    transaction
        .sql_execute(
            "UPDATE coordination_git_operations SET state = 'recorded'
             WHERE operation_id = ? AND state = 'external_applied'",
            vec![Value::Text(operation.operation_id.to_string())],
        )
        .await?;
    transaction
        .sql_execute(
            "UPDATE coordination_publication_attestations SET state = 'consumed'
             WHERE attestation_digest = ? AND state = 'consuming'",
            vec![Value::Text(digest.as_str().to_owned())],
        )
        .await?;
    append_checkpoint(
        &transaction,
        operation.operation_id.as_str(),
        &operation.workspace_id,
        &operation.project_path,
        "publication_recorded",
    )
    .await?;
    transaction.commit().await?;
    Ok(())
}

fn valid_publication_ref(value: &str) -> bool {
    ["refs/heads/", "refs/tags/"].iter().any(|prefix| {
        value
            .strip_prefix(prefix)
            .is_some_and(|suffix| !suffix.is_empty())
    })
}

fn publication_prepared_digest(
    operation_id: &GitOperationId,
    project_path: &HierarchyPath,
    target_json: &str,
    snapshot_digest: &ContentDigest,
    expected_head: &GitObjectId,
) -> Result<ContentDigest, PublicationError> {
    let mut framed = b"surgeist-agent:coordination:publication-operation:v1".to_vec();
    for value in [
        operation_id.as_str(),
        &project_path.to_string(),
        target_json,
        snapshot_digest.as_str(),
        expected_head.as_str(),
    ] {
        append_part(&mut framed, value.as_bytes());
    }
    ContentDigest::parse(sha256::digest_hex(&framed)).map_err(PublicationError::Model)
}

fn append_part(output: &mut Vec<u8>, value: &[u8]) {
    output.extend_from_slice(&u64::try_from(value.len()).unwrap_or(u64::MAX).to_be_bytes());
    output.extend_from_slice(value);
}
