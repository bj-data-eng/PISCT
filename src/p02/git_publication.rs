use std::{
    fmt,
    path::{Path, PathBuf},
    process::Command,
};

use serde::{Deserialize, Serialize};
use turso::{Connection, Error as TursoError, Value};

use crate::sha256;

use super::{
    domain::{
        AssignmentId, ContentDigest, GitObjectId, GitOperationId, GitReference, ModelError,
        WorkspaceId,
    },
    git_adapter::{GitAdapterError, inspect_worktree},
    path::{EntityKind, HierarchyPath},
    store::P02Store,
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
        source: GitReference,
        destination: GitReference,
    },
    Fsck,
}

impl PublicationTarget {
    pub(super) fn push(
        remote: RemoteName,
        source: impl Into<String>,
        destination: impl Into<String>,
    ) -> Result<Self, PublicationError> {
        let source = GitReference::normalize(source).map_err(PublicationError::Model)?;
        let destination = GitReference::normalize(destination).map_err(PublicationError::Model)?;
        if !valid_publication_ref(source.as_str()) || !valid_publication_ref(destination.as_str()) {
            return Err(PublicationError::InvalidTarget);
        }
        Ok(Self::Push {
            remote,
            source,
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
        let mut framed = b"surgeist-agent:p02:publication-attestation:v1".to_vec();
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
    assignment_id: AssignmentId,
    project_path: HierarchyPath,
    state: String,
    prepared_digest: ContentDigest,
    expected_head: GitObjectId,
    worktree_root: PathBuf,
    git_directory: PathBuf,
    head_reference: String,
    snapshot_digest: ContentDigest,
    target: PublicationTarget,
}

impl P02Store {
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
        let transaction = connection
            .transaction_with_behavior(turso::transaction::TransactionBehavior::Immediate)
            .await?;
        let basis = publication_basis(&transaction, assignment_id).await?;
        if basis.active_assignment.as_ref() != Some(assignment_id) {
            return Err(PublicationError::AssignmentNotReserved);
        }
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
            .execute(
                "INSERT INTO p02_git_operations (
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
        let transaction = connection
            .transaction_with_behavior(turso::transaction::TransactionBehavior::Immediate)
            .await?;
        let operation = read_publication(&transaction, operation_id).await?;
        if operation.state != "prepared" {
            return Err(PublicationError::AttestationMismatch);
        }
        validate_attestation_scope(&operation, attestation)?;
        let digest = attestation.digest()?;
        transaction
            .execute(
                "INSERT INTO p02_publication_attestations (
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
        let operation = {
            let _writer = self.writer.lock().await;
            let mut connection = self.database.connect()?;
            let transaction = connection
                .transaction_with_behavior(turso::transaction::TransactionBehavior::Immediate)
                .await?;
            let operation = read_publication(&transaction, operation_id).await?;
            validate_attestation_scope(&operation, attestation)?;
            let mut rows = transaction
                .query(
                    "SELECT state, project_path, publication_kind, target_json,
                            snapshot_digest, expected_head, prepared_operation_digest
                     FROM p02_publication_attestations
                     WHERE attestation_digest = ? AND operation_id = ?
                     LIMIT 1",
                    vec![
                        Value::Text(digest.as_str().to_owned()),
                        Value::Text(operation_id.to_string()),
                    ],
                )
                .await?;
            let row = rows
                .next()
                .await?
                .ok_or(PublicationError::AttestationMismatch)?;
            let state = row.get::<String>(0)?;
            if state != "available" {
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
            let observation = inspect_worktree(&operation.worktree_root).await?;
            if observation.head_commit() != &operation.expected_head
                || observation.git_directory().as_str() != operation.git_directory.to_string_lossy()
                || observation.head_reference() != operation.head_reference
            {
                return Err(PublicationError::Stale);
            }
            transaction
                .execute(
                    "UPDATE p02_publication_attestations SET state = 'consuming'
                     WHERE attestation_digest = ? AND state = 'available'",
                    vec![Value::Text(digest.as_str().to_owned())],
                )
                .await?;
            transaction.commit().await?;
            operation
        };

        let worktree = operation.worktree_root.clone();
        let target = operation.target.clone();
        let publication =
            tokio::task::spawn_blocking(move || canonical_publication(&worktree, &target))
                .await
                .map_err(PublicationError::Join)?;
        publication?;

        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction = connection
            .transaction_with_behavior(turso::transaction::TransactionBehavior::Immediate)
            .await?;
        transaction
            .execute(
                "UPDATE p02_publication_attestations SET state = 'consumed'
                 WHERE attestation_digest = ? AND state = 'consuming'",
                vec![Value::Text(digest.as_str().to_owned())],
            )
            .await?;
        transaction
            .execute(
                "UPDATE p02_git_operations
                 SET state = 'recorded', resulting_commit = ?
                 WHERE operation_id = ? AND state = 'prepared'",
                vec![
                    Value::Text(operation.expected_head.as_str().to_owned()),
                    Value::Text(operation_id.to_string()),
                ],
            )
            .await?;
        transaction.commit().await?;
        Ok(())
    }

    pub(super) async fn cancel_publication_attestation(
        &self,
        operation_id: &GitOperationId,
    ) -> Result<(), PublicationError> {
        let _writer = self.writer.lock().await;
        set_attestation_state(&self.database.connect()?, operation_id, "cancelled").await
    }

    pub(super) async fn supersede_publication_attestations(
        &self,
        project_path: &HierarchyPath,
    ) -> Result<(), PublicationError> {
        let _writer = self.writer.lock().await;
        let connection = self.database.connect()?;
        connection
            .execute(
                "UPDATE p02_publication_attestations SET state = 'superseded'
                 WHERE project_path = ? AND state = 'available'",
                vec![Value::Text(project_path.to_string())],
            )
            .await?;
        Ok(())
    }
}

#[derive(Debug)]
struct PublicationBasis {
    workspace_id: WorkspaceId,
    active_assignment: Option<AssignmentId>,
    expected_head: GitObjectId,
    worktree_root: PathBuf,
    git_directory: PathBuf,
    head_reference: String,
}

async fn publication_basis(
    connection: &Connection,
    assignment_id: &AssignmentId,
) -> Result<PublicationBasis, PublicationError> {
    let mut rows = connection
        .query(
            "SELECT assignment.workspace_id, worktree.active_assignment_id,
                    basis.base_commit, worktree.canonical_root, worktree.git_directory,
                    basis.head_reference
             FROM p02_assignments assignment
             JOIN p02_git_bases basis ON basis.git_basis_id = assignment.git_basis_id
             JOIN p02_git_worktrees worktree ON worktree.worktree_id = basis.worktree_id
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
    })
}

async fn read_publication(
    connection: &Connection,
    operation_id: &GitOperationId,
) -> Result<StoredPublication, PublicationError> {
    let mut rows = connection
        .query(
            "SELECT workspace_id, assignment_id, project_path, state, prepared_digest,
                    expected_head, worktree_root, git_directory, head_reference,
                    snapshot_digest, target_json
             FROM p02_git_operations
             WHERE operation_id = ? AND operation_kind = 'publication' LIMIT 1",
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
        assignment_id: AssignmentId::parse(row.get::<String>(1)?)
            .map_err(PublicationError::Model)?,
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

async fn set_attestation_state(
    connection: &Connection,
    operation_id: &GitOperationId,
    state: &str,
) -> Result<(), PublicationError> {
    connection
        .execute(
            "UPDATE p02_publication_attestations SET state = ?
             WHERE operation_id = ? AND state = 'available'",
            vec![
                Value::Text(state.to_owned()),
                Value::Text(operation_id.to_string()),
            ],
        )
        .await?;
    Ok(())
}

fn canonical_publication(
    worktree: &Path,
    target: &PublicationTarget,
) -> Result<(), PublicationError> {
    let mut command = Command::new("git");
    command
        .current_dir(worktree)
        .env("GIT_CONFIG_NOSYSTEM", "1");
    match target {
        PublicationTarget::Push {
            remote,
            source,
            destination,
        } => {
            let refspec = format!("{}:{}", source.as_str(), destination.as_str());
            command.args(["push", "--porcelain", "--", remote.as_str(), &refspec]);
        }
        PublicationTarget::Fsck => {
            command.args(["fsck", "--full", "--strict"]);
        }
    }
    let output = command
        .output()
        .map_err(|error| PublicationError::GitFailed(error.to_string()))?;
    if !output.status.success() {
        return Err(PublicationError::GitFailed(
            String::from_utf8_lossy(&output.stderr).into_owned(),
        ));
    }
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
    let mut framed = b"surgeist-agent:p02:publication-operation:v1".to_vec();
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
