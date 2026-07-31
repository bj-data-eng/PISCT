use super::transaction_boundary::StoreSql as _;

use std::{
    collections::BTreeMap,
    ffi::OsStr,
    fmt, fs,
    fs::OpenOptions,
    io::Write,
    path::{Component, Path, PathBuf},
    process::Command,
};

use serde::{Deserialize, Serialize};
use turso::{Connection, Error as TursoError, Value};

use super::sha256;

use super::{
    domain::{
        AssignmentId, ContentDigest, GitObjectId, GitOperationId, ModelError,
        RepositoryRelativePath, WorkspaceId,
    },
    drift::DriftError,
    git_adapter::{GitAdapterError, inspect_worktree},
    git_journal::{GitJournalError, append_checkpoint},
    git_span::{AssignmentGitBasis, SpanError, validate_observation, validate_status},
    path::HierarchyPath,
    renderer::GeneratedProjectCandidate,
    store::CoordinationStore,
    transaction_boundary::{MutationClassification, MutationProcedure},
};

#[derive(Debug)]
pub(super) enum GitOperationError {
    Backend(TursoError),
    Serialize(serde_json::Error),
    Adapter(GitAdapterError),
    Span(SpanError),
    Drift(DriftError),
    Join(tokio::task::JoinError),
    Model(ModelError),
    UnknownOperation(GitOperationId),
    AssignmentNotReserved,
    InvalidCandidate(&'static str),
    StaleHead,
    InvalidState(String),
    Filesystem {
        path: PathBuf,
        source: std::io::Error,
    },
    Symlink(PathBuf),
    GitFailed(String),
    InterruptedAfterGitCommit,
    Journal(GitJournalError),
}

impl fmt::Display for GitOperationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Backend(error) => write!(
                formatter,
                "coordination Git operation store failed: {error}"
            ),
            Self::Serialize(error) => {
                write!(formatter, "coordination Git operation is invalid: {error}")
            }
            Self::Adapter(error) => error.fmt(formatter),
            Self::Span(error) => error.fmt(formatter),
            Self::Drift(error) => error.fmt(formatter),
            Self::Join(error) => write!(formatter, "blocking Git operation failed: {error}"),
            Self::Model(error) => error.fmt(formatter),
            Self::UnknownOperation(id) => write!(formatter, "Git operation '{id}' does not exist"),
            Self::AssignmentNotReserved => {
                formatter.write_str("generated plans require the reserved assignment worktree")
            }
            Self::InvalidCandidate(reason) => {
                write!(formatter, "generated plans candidate is invalid: {reason}")
            }
            Self::StaleHead => formatter.write_str("generated plans expected HEAD changed"),
            Self::InvalidState(state) => {
                write!(formatter, "Git operation state '{state}' is invalid")
            }
            Self::Filesystem { path, source } => {
                write!(
                    formatter,
                    "Git operation path '{}' failed: {source}",
                    path.display()
                )
            }
            Self::Symlink(path) => {
                write!(
                    formatter,
                    "Git operation refuses symbolic link '{}'",
                    path.display()
                )
            }
            Self::GitFailed(output) => {
                write!(formatter, "canonical Git operation failed: {output}")
            }
            Self::InterruptedAfterGitCommit => {
                formatter.write_str("simulated interruption after canonical Git commit")
            }
            Self::Journal(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for GitOperationError {}

impl From<TursoError> for GitOperationError {
    fn from(error: TursoError) -> Self {
        Self::Backend(error)
    }
}

impl From<serde_json::Error> for GitOperationError {
    fn from(error: serde_json::Error) -> Self {
        Self::Serialize(error)
    }
}

impl From<GitAdapterError> for GitOperationError {
    fn from(error: GitAdapterError) -> Self {
        Self::Adapter(error)
    }
}

impl From<SpanError> for GitOperationError {
    fn from(error: SpanError) -> Self {
        Self::Span(error)
    }
}

impl From<DriftError> for GitOperationError {
    fn from(error: DriftError) -> Self {
        Self::Drift(error)
    }
}

impl From<GitJournalError> for GitOperationError {
    fn from(error: GitJournalError) -> Self {
        Self::Journal(error)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GeneratedOperationStop {
    Continue,
    AfterGitCommitBeforeJournal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GeneratedAdvanceDecision {
    AdvancePrepared,
    ReturnGitCommitted,
    ReturnRecorded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StoredGeneratedState {
    Prepared,
    GitCommitted,
    ExternalApplied,
    FailedNoMutation,
    Recorded,
    Cancelled,
}

impl StoredGeneratedState {
    fn parse(state: &str) -> Result<Self, GitOperationError> {
        match state {
            "prepared" => Ok(Self::Prepared),
            "git_committed" => Ok(Self::GitCommitted),
            "external_applied" => Ok(Self::ExternalApplied),
            "failed_no_mutation" => Ok(Self::FailedNoMutation),
            "recorded" => Ok(Self::Recorded),
            "cancelled" => Ok(Self::Cancelled),
            other => Err(GitOperationError::InvalidState(other.to_owned())),
        }
    }
}

impl GeneratedAdvanceDecision {
    fn select(state: &str) -> Result<Self, GitOperationError> {
        match StoredGeneratedState::parse(state)? {
            StoredGeneratedState::Prepared => Ok(Self::AdvancePrepared),
            StoredGeneratedState::GitCommitted => Ok(Self::ReturnGitCommitted),
            StoredGeneratedState::Recorded => Ok(Self::ReturnRecorded),
            StoredGeneratedState::ExternalApplied
            | StoredGeneratedState::FailedNoMutation
            | StoredGeneratedState::Cancelled => {
                Err(GitOperationError::InvalidState(state.to_owned()))
            }
        }
    }
}

#[cfg(test)]
define_stateful_decision_catalog!(
    GeneratedAdvanceDecision,
    {
        GeneratedAdvanceDecision::AdvancePrepared => (
            "git_operation.generated_advance",
            "advance_prepared",
            "coordinator_generate.apply",
        ),
        GeneratedAdvanceDecision::ReturnGitCommitted => (
            "git_operation.generated_advance",
            "return_git_committed",
            "coordinator_generate.apply",
        ),
        GeneratedAdvanceDecision::ReturnRecorded => (
            "git_operation.generated_advance",
            "return_recorded",
            "coordinator_generate.apply",
        ),
    }
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GeneratedHeadDecision {
    ApplyAtExpectedHead,
    RecoverCandidateTree,
}

impl GeneratedHeadDecision {
    const fn select(at_expected_head: bool) -> Self {
        match at_expected_head {
            true => Self::ApplyAtExpectedHead,
            false => Self::RecoverCandidateTree,
        }
    }
}

#[cfg(test)]
define_stateful_decision_catalog!(
    GeneratedHeadDecision,
    {
        GeneratedHeadDecision::ApplyAtExpectedHead => (
            "git_operation.generated_head",
            "apply_at_expected_head",
            "coordinator_generate.apply",
        ),
        GeneratedHeadDecision::RecoverCandidateTree => (
            "git_operation.generated_head",
            "recover_candidate_tree",
            "coordinator_generate.apply",
        ),
    }
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GeneratedReconcileDecision {
    AdvancePrepared,
    UseGitCommitted,
    UseRecorded,
}

impl GeneratedReconcileDecision {
    fn select(state: &str) -> Result<Self, GitOperationError> {
        match StoredGeneratedState::parse(state)? {
            StoredGeneratedState::Prepared => Ok(Self::AdvancePrepared),
            StoredGeneratedState::GitCommitted => Ok(Self::UseGitCommitted),
            StoredGeneratedState::Recorded => Ok(Self::UseRecorded),
            StoredGeneratedState::ExternalApplied
            | StoredGeneratedState::FailedNoMutation
            | StoredGeneratedState::Cancelled => {
                Err(GitOperationError::InvalidState(state.to_owned()))
            }
        }
    }
}

#[cfg(test)]
define_stateful_decision_catalog!(
    GeneratedReconcileDecision,
    {
        GeneratedReconcileDecision::AdvancePrepared => (
            "git_operation.generated_reconcile",
            "advance_prepared",
            "coordinator_generate.apply",
        ),
        GeneratedReconcileDecision::UseGitCommitted => (
            "git_operation.generated_reconcile",
            "use_git_committed",
            "coordinator_generate.apply",
        ),
        GeneratedReconcileDecision::UseRecorded => (
            "git_operation.generated_reconcile",
            "use_recorded",
            "coordinator_generate.apply",
        ),
    }
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GeneratedRecordDecision {
    RecordGitCommitted,
    AlreadyRecorded,
}

impl GeneratedRecordDecision {
    fn select(state: &str) -> Result<Self, GitOperationError> {
        match StoredGeneratedState::parse(state)? {
            StoredGeneratedState::GitCommitted => Ok(Self::RecordGitCommitted),
            StoredGeneratedState::Recorded => Ok(Self::AlreadyRecorded),
            StoredGeneratedState::Prepared
            | StoredGeneratedState::ExternalApplied
            | StoredGeneratedState::FailedNoMutation
            | StoredGeneratedState::Cancelled => {
                Err(GitOperationError::InvalidState(state.to_owned()))
            }
        }
    }
}

#[cfg(test)]
define_stateful_decision_catalog!(
    GeneratedRecordDecision,
    {
        GeneratedRecordDecision::RecordGitCommitted => (
            "git_operation.generated_record",
            "record_git_committed",
            "coordinator_generate.apply",
        ),
        GeneratedRecordDecision::AlreadyRecorded => (
            "git_operation.generated_record",
            "already_recorded",
            "coordinator_generate.apply",
        ),
    }
);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PreparedGeneratedOperation {
    id: GitOperationId,
    #[cfg(test)]
    digest: ContentDigest,
}

impl PreparedGeneratedOperation {
    pub(super) const fn id(&self) -> &GitOperationId {
        &self.id
    }

    #[cfg(test)]
    pub(super) const fn digest(&self) -> &ContentDigest {
        &self.digest
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ReconciledGeneratedOperation {
    commit: GitObjectId,
}

impl ReconciledGeneratedOperation {
    pub(super) const fn commit(&self) -> &GitObjectId {
        &self.commit
    }
}

#[derive(Debug, Clone)]
struct OperationBasis {
    workspace_id: WorkspaceId,
    basis: AssignmentGitBasis,
    active_assignment: Option<AssignmentId>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct GeneratedOperationMetadata {
    commit_message: String,
    candidate_digest: ContentDigest,
    prior_drift_digest: ContentDigest,
}

#[derive(Debug, Clone)]
struct PreparedFile {
    path: RepositoryRelativePath,
    bytes: Vec<u8>,
    digest: ContentDigest,
}

#[derive(Debug, Clone)]
struct StoredGeneratedOperation {
    id: GitOperationId,
    workspace_id: WorkspaceId,
    assignment_id: AssignmentId,
    project_path: HierarchyPath,
    state: String,
    prepared_digest: ContentDigest,
    expected_head: GitObjectId,
    snapshot_digest: ContentDigest,
    resulting_commit: Option<GitObjectId>,
    worktree_root: PathBuf,
    git_directory: PathBuf,
    head_reference: String,
    project_folder: RepositoryRelativePath,
    metadata: GeneratedOperationMetadata,
    files: Vec<PreparedFile>,
}

impl CoordinationStore {
    pub(super) async fn require_recorded_generated_operation(
        &self,
        assignment_id: &AssignmentId,
    ) -> Result<(), GitOperationError> {
        let connection = self.database.connect()?;
        let mut rows = connection
            .sql_query(
                "SELECT state FROM coordination_git_operations
                 WHERE assignment_id = ? AND operation_kind = 'generated_plans'
                 ORDER BY rowid DESC LIMIT 2",
                vec![Value::Text(assignment_id.to_string())],
            )
            .await?;
        let row = rows.next().await?.ok_or_else(|| {
            GitOperationError::InvalidState("generated plans were not applied".into())
        })?;
        if rows.next().await?.is_some() {
            return Err(GitOperationError::InvalidState(
                "multiple generated-plan operations exist for one assignment".into(),
            ));
        }
        let state = row.get::<String>(0)?;
        if state != "recorded" {
            return Err(GitOperationError::InvalidState(state));
        }
        Ok(())
    }

    pub(super) async fn prepare_generated_operation(
        &self,
        assignment_id: &AssignmentId,
        candidate: &GeneratedProjectCandidate,
    ) -> Result<PreparedGeneratedOperation, GitOperationError> {
        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction = super::transaction_boundary::begin_mutation(
            &mut connection,
            MutationProcedure::PrepareGeneratedOperation,
            MutationClassification::GitPrepareGeneratedOperation,
        )
        .await?;
        let basis = operation_basis(&transaction, assignment_id).await?;
        if let Some(existing) =
            matching_generated_operation(&transaction, assignment_id, candidate).await?
        {
            return Ok(PreparedGeneratedOperation {
                id: existing.id,
                #[cfg(test)]
                digest: existing.prepared_digest,
            });
        }
        if basis.active_assignment.as_ref() != Some(assignment_id) {
            return Err(GitOperationError::AssignmentNotReserved);
        }
        let project_folder =
            RepositoryRelativePath::normalize(candidate.project_folder().to_owned())
                .map_err(GitOperationError::Model)?;
        if !basis.basis.authorized_write_set().owns(&project_folder) {
            return Err(GitOperationError::InvalidCandidate(
                "project folder is outside the assignment write set",
            ));
        }
        let observation = inspect_worktree(Path::new(basis.basis.worktree_root().as_str())).await?;
        validate_observation(&basis.basis, &observation)?;
        validate_status(&basis.basis, observation.status())?;
        if observation.head_commit() != basis.basis.base_commit() {
            return Err(GitOperationError::StaleHead);
        }
        let candidate_clone = candidate.clone();
        let existing =
            Path::new(basis.basis.worktree_root().as_str()).join(project_folder.as_str());
        let preview = tokio::task::spawn_blocking(move || {
            candidate_clone.preview_drift(Some(existing.as_path()))
        })
        .await
        .map_err(GitOperationError::Join)??;
        let prior_drift_digest = drift_digest(&preview)?;
        let operation_id = GitOperationId::generate();
        let prepared_digest = prepared_digest(
            &operation_id,
            candidate.digest(),
            basis.basis.base_commit(),
            &prior_drift_digest,
        )?;
        let metadata = GeneratedOperationMetadata {
            commit_message: format!("chore(plans): generate {}", candidate.project_path()),
            candidate_digest: candidate.digest().clone(),
            prior_drift_digest,
        };
        transaction
            .sql_execute(
                "INSERT INTO coordination_git_operations (
                    operation_id, workspace_id, assignment_id, project_path, operation_kind,
                    state, prepared_digest, expected_head, resulting_commit, worktree_root,
                    git_directory, head_reference, snapshot_digest, project_folder,
                    target_json, failure
                 ) VALUES (?, ?, ?, ?, 'generated_plans', 'prepared', ?, ?, NULL, ?, ?, ?, ?, ?, ?, NULL)",
                vec![
                    Value::Text(operation_id.to_string()),
                    Value::Text(basis.workspace_id.to_string()),
                    Value::Text(assignment_id.to_string()),
                    Value::Text(candidate.project_path().to_string()),
                    Value::Text(prepared_digest.as_str().to_owned()),
                    Value::Text(basis.basis.base_commit().as_str().to_owned()),
                    Value::Text(basis.basis.worktree_root().as_str().to_owned()),
                    Value::Text(basis.basis.git_directory().as_str().to_owned()),
                    Value::Text(basis.basis.head_reference().as_str().to_owned()),
                    Value::Text(candidate.snapshot_digest().as_str().to_owned()),
                    Value::Text(project_folder.as_str().to_owned()),
                    Value::Text(serde_json::to_string(&metadata)?),
                ],
            )
            .await?;
        for (index, file) in candidate.files().iter().enumerate() {
            transaction
                .sql_execute(
                    "INSERT INTO coordination_git_operation_files (
                        operation_id, ordinal, relative_path, content, content_digest
                     ) VALUES (?, ?, ?, ?, ?)",
                    vec![
                        Value::Text(operation_id.to_string()),
                        Value::Integer(to_i64(u64::try_from(index + 1).map_err(|_| {
                            GitOperationError::InvalidCandidate("file ordinal overflow")
                        })?)?),
                        Value::Text(file.path().as_str().to_owned()),
                        Value::Blob(file.bytes().to_vec()),
                        Value::Text(file.digest().as_str().to_owned()),
                    ],
                )
                .await?;
        }
        checkpoint_generated_prepared(&transaction, &operation_id, &basis, candidate).await?;
        transaction.commit().await?;
        Ok(PreparedGeneratedOperation {
            id: operation_id,
            #[cfg(test)]
            digest: prepared_digest,
        })
    }

    pub(super) async fn advance_generated_operation(
        &self,
        operation_id: &GitOperationId,
        stop: GeneratedOperationStop,
    ) -> Result<GitObjectId, GitOperationError> {
        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction = super::transaction_boundary::begin_mutation(
            &mut connection,
            MutationProcedure::AdvanceGeneratedOperation,
            MutationClassification::GitAdvanceGeneratedOperation,
        )
        .await?;
        let operation = read_generated_operation(&transaction, operation_id).await?;
        let _repository = self
            .repository_mutation_guard(operation.git_directory.to_str().ok_or(
                GitOperationError::InvalidCandidate("Git directory is not UTF-8"),
            )?)
            .await;
        match GeneratedAdvanceDecision::select(&operation.state)? {
            GeneratedAdvanceDecision::ReturnGitCommitted
            | GeneratedAdvanceDecision::ReturnRecorded => {
                return operation.resulting_commit.ok_or_else(|| {
                    GitOperationError::InvalidState("commit state has no result".to_owned())
                });
            }
            GeneratedAdvanceDecision::AdvancePrepared => {}
        }
        let basis = operation_basis(&transaction, &operation.assignment_id).await?;
        if basis.active_assignment.as_ref() != Some(&operation.assignment_id) {
            return Err(GitOperationError::AssignmentNotReserved);
        }
        let observation = inspect_worktree(&operation.worktree_root).await?;
        validate_operation_identity(&operation, &basis.basis, &observation)?;

        let commit = match GeneratedHeadDecision::select(
            observation.head_commit() == &operation.expected_head,
        ) {
            GeneratedHeadDecision::ApplyAtExpectedHead => {
                validate_status(&basis.basis, observation.status())?;
                let operation_clone = operation.clone();
                tokio::task::spawn_blocking(move || apply_and_commit(&operation_clone))
                    .await
                    .map_err(GitOperationError::Join)??
            }
            GeneratedHeadDecision::RecoverCandidateTree => {
                let operation_clone = operation.clone();
                tokio::task::spawn_blocking(move || validate_candidate_tree(&operation_clone))
                    .await
                    .map_err(GitOperationError::Join)??;
                let stable =
                    super::git_span::derive_generated_submission_span(basis.basis.clone()).await?;
                if stable.span.head() != observation.head_commit() {
                    return Err(GitOperationError::StaleHead);
                }
                observation.head_commit().clone()
            }
        };
        if stop == GeneratedOperationStop::AfterGitCommitBeforeJournal {
            return Err(GitOperationError::InterruptedAfterGitCommit);
        }
        align_generated_path_in_index(&operation, &commit)?;
        transaction
            .sql_execute(
                "UPDATE coordination_git_operations
                 SET state = 'git_committed', resulting_commit = ?
                 WHERE operation_id = ? AND state = 'prepared'",
                vec![
                    Value::Text(commit.as_str().to_owned()),
                    Value::Text(operation_id.to_string()),
                ],
            )
            .await?;
        append_checkpoint(
            &transaction,
            operation_id.as_str(),
            &operation.workspace_id,
            &operation.project_path,
            "generated_git_committed",
        )
        .await?;
        transaction.commit().await?;
        Ok(commit)
    }

    pub(super) async fn reconcile_generated_operation(
        &self,
        operation_id: &GitOperationId,
    ) -> Result<ReconciledGeneratedOperation, GitOperationError> {
        let state = {
            let connection = self.database.connect()?;
            read_generated_operation(&connection, operation_id).await?
        };
        let commit = match GeneratedReconcileDecision::select(&state.state)? {
            GeneratedReconcileDecision::AdvancePrepared => {
                self.advance_generated_operation(operation_id, GeneratedOperationStop::Continue)
                    .await?
            }
            GeneratedReconcileDecision::UseGitCommitted
            | GeneratedReconcileDecision::UseRecorded => {
                state.resulting_commit.clone().ok_or_else(|| {
                    GitOperationError::InvalidState("commit state has no result".to_owned())
                })?
            }
        };
        let state = {
            let connection = self.database.connect()?;
            read_generated_operation(&connection, operation_id).await?
        };
        match GeneratedRecordDecision::select(&state.state)? {
            GeneratedRecordDecision::RecordGitCommitted => {
                let span = self
                    .submit_generated_git_assignment(&state.assignment_id)
                    .await
                    .map_err(|error| GitOperationError::GitFailed(error.to_string()))?;
                if span.head() != &commit {
                    return Err(GitOperationError::StaleHead);
                }
                let _writer = self.writer.lock().await;
                let mut connection = self.database.connect()?;
                let transaction = super::transaction_boundary::begin_mutation(
                    &mut connection,
                    MutationProcedure::RecordReconciledGeneratedOperation,
                    MutationClassification::GitRecordReconciledGeneratedOperation,
                )
                .await?;
                transaction
                    .sql_execute(
                        "UPDATE coordination_git_operations SET state = 'recorded'
                         WHERE operation_id = ? AND state = 'git_committed'",
                        vec![Value::Text(operation_id.to_string())],
                    )
                    .await?;
                append_checkpoint(
                    &transaction,
                    operation_id.as_str(),
                    &state.workspace_id,
                    &state.project_path,
                    "generated_recorded",
                )
                .await?;
                transaction.commit().await?;
            }
            GeneratedRecordDecision::AlreadyRecorded => {}
        }
        Ok(ReconciledGeneratedOperation { commit })
    }

    #[cfg(test)]
    pub(super) async fn cancel_generated_operation(
        &self,
        operation_id: &GitOperationId,
    ) -> Result<(), GitOperationError> {
        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction = super::transaction_boundary::begin_mutation(
            &mut connection,
            MutationProcedure::CancelGeneratedOperation,
            MutationClassification::GitCancelGeneratedOperation,
        )
        .await?;
        let operation = read_generated_operation(&transaction, operation_id).await?;
        transaction
            .sql_execute(
                "UPDATE coordination_git_operations SET state = 'cancelled'
                 WHERE operation_id = ? AND state = 'prepared'",
                vec![Value::Text(operation_id.to_string())],
            )
            .await?;
        append_checkpoint(
            &transaction,
            operation_id.as_str(),
            &operation.workspace_id,
            &operation.project_path,
            "generated_cancelled",
        )
        .await?;
        transaction.commit().await?;
        Ok(())
    }
}

#[cfg(test)]
pub(super) fn p04_c02_t05_stateful_decision_mappings()
-> Vec<(&'static str, &'static str, &'static str)> {
    GeneratedAdvanceDecision::CATALOG_MAPPINGS
        .iter()
        .chain(GeneratedHeadDecision::CATALOG_MAPPINGS)
        .chain(GeneratedReconcileDecision::CATALOG_MAPPINGS)
        .chain(GeneratedRecordDecision::CATALOG_MAPPINGS)
        .copied()
        .collect()
}

async fn checkpoint_generated_prepared(
    connection: &Connection,
    operation_id: &GitOperationId,
    basis: &OperationBasis,
    candidate: &GeneratedProjectCandidate,
) -> Result<(), GitOperationError> {
    append_checkpoint(
        connection,
        operation_id.as_str(),
        &basis.workspace_id,
        candidate.project_path(),
        "generated_prepared",
    )
    .await?;
    Ok(())
}

async fn matching_generated_operation(
    connection: &Connection,
    assignment_id: &AssignmentId,
    candidate: &GeneratedProjectCandidate,
) -> Result<Option<StoredGeneratedOperation>, GitOperationError> {
    let mut rows = connection
        .sql_query(
            "SELECT operation_id FROM coordination_git_operations
             WHERE assignment_id = ? AND operation_kind = 'generated_plans'
               AND state IN ('prepared', 'git_committed', 'recorded')
             ORDER BY rowid DESC LIMIT 2",
            vec![Value::Text(assignment_id.to_string())],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    let operation_id =
        GitOperationId::parse(row.get::<String>(0)?).map_err(GitOperationError::Model)?;
    if rows.next().await?.is_some() {
        return Err(GitOperationError::InvalidState(
            "multiple resumable generated-plan operations".into(),
        ));
    }
    let operation = read_generated_operation(connection, &operation_id).await?;
    if operation.project_path != *candidate.project_path()
        || operation.snapshot_digest != *candidate.snapshot_digest()
        || operation.metadata.candidate_digest != *candidate.digest()
        || operation.project_folder.as_str() != candidate.project_folder()
    {
        return Err(GitOperationError::InvalidState(
            "active generated-plan operation has a different candidate".into(),
        ));
    }
    Ok(Some(operation))
}

async fn operation_basis(
    connection: &Connection,
    assignment_id: &AssignmentId,
) -> Result<OperationBasis, GitOperationError> {
    let mut rows = connection
        .sql_query(
            "SELECT assignment.workspace_id, basis.basis_json, worktree.active_assignment_id
             FROM coordination_assignments assignment
             JOIN coordination_git_bases basis ON basis.git_basis_id = assignment.git_basis_id
             JOIN coordination_git_worktrees worktree ON worktree.worktree_id = basis.worktree_id
             WHERE assignment.assignment_id = ? LIMIT 1",
            vec![Value::Text(assignment_id.to_string())],
        )
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or(GitOperationError::AssignmentNotReserved)?;
    Ok(OperationBasis {
        workspace_id: WorkspaceId::parse(row.get::<String>(0)?)
            .map_err(GitOperationError::Model)?,
        basis: serde_json::from_str(&row.get::<String>(1)?)?,
        active_assignment: row
            .get::<Option<String>>(2)?
            .map(AssignmentId::parse)
            .transpose()
            .map_err(GitOperationError::Model)?,
    })
}

async fn read_generated_operation(
    connection: &Connection,
    operation_id: &GitOperationId,
) -> Result<StoredGeneratedOperation, GitOperationError> {
    let mut rows = connection
        .sql_query(
            "SELECT workspace_id, assignment_id, project_path, state, prepared_digest,
                    expected_head, resulting_commit, worktree_root, git_directory,
                    head_reference, snapshot_digest, project_folder, target_json
             FROM coordination_git_operations
             WHERE operation_id = ? AND operation_kind = 'generated_plans'
             LIMIT 1",
            vec![Value::Text(operation_id.to_string())],
        )
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or_else(|| GitOperationError::UnknownOperation(operation_id.clone()))?;
    let mut file_rows = connection
        .sql_query(
            "SELECT relative_path, content, content_digest
             FROM coordination_git_operation_files WHERE operation_id = ? ORDER BY ordinal",
            vec![Value::Text(operation_id.to_string())],
        )
        .await?;
    let mut files = Vec::new();
    while let Some(file) = file_rows.next().await? {
        files.push(PreparedFile {
            path: RepositoryRelativePath::normalize(file.get::<String>(0)?)
                .map_err(GitOperationError::Model)?,
            bytes: file.get::<Vec<u8>>(1)?,
            digest: ContentDigest::parse(file.get::<String>(2)?)
                .map_err(GitOperationError::Model)?,
        });
    }
    Ok(StoredGeneratedOperation {
        id: operation_id.clone(),
        workspace_id: WorkspaceId::parse(row.get::<String>(0)?)
            .map_err(GitOperationError::Model)?,
        assignment_id: AssignmentId::parse(row.get::<String>(1)?)
            .map_err(GitOperationError::Model)?,
        project_path: HierarchyPath::parse(&row.get::<String>(2)?)
            .map_err(|error| GitOperationError::InvalidState(error.to_string()))?,
        state: row.get::<String>(3)?,
        prepared_digest: ContentDigest::parse(row.get::<String>(4)?)
            .map_err(GitOperationError::Model)?,
        expected_head: GitObjectId::parse(row.get::<String>(5)?)
            .map_err(GitOperationError::Model)?,
        resulting_commit: row
            .get::<Option<String>>(6)?
            .map(GitObjectId::parse)
            .transpose()
            .map_err(GitOperationError::Model)?,
        worktree_root: PathBuf::from(row.get::<String>(7)?),
        git_directory: PathBuf::from(row.get::<String>(8)?),
        head_reference: row.get::<String>(9)?,
        snapshot_digest: ContentDigest::parse(row.get::<String>(10)?)
            .map_err(GitOperationError::Model)?,
        project_folder: RepositoryRelativePath::normalize(row.get::<Option<String>>(11)?.ok_or(
            GitOperationError::InvalidCandidate("missing project folder"),
        )?)
        .map_err(GitOperationError::Model)?,
        metadata: serde_json::from_str(
            &row.get::<Option<String>>(12)?
                .ok_or(GitOperationError::InvalidCandidate("missing metadata"))?,
        )?,
        files,
    })
}

fn validate_operation_identity(
    operation: &StoredGeneratedOperation,
    basis: &AssignmentGitBasis,
    observation: &super::git_adapter::RepositoryObservation,
) -> Result<(), GitOperationError> {
    validate_observation(basis, observation)?;
    if Path::new(observation.git_directory().as_str()) != operation.git_directory
        || observation.head_reference() != operation.head_reference
    {
        return Err(GitOperationError::StaleHead);
    }
    Ok(())
}

fn apply_and_commit(
    operation: &StoredGeneratedOperation,
) -> Result<GitObjectId, GitOperationError> {
    validate_prepared_operation(operation)?;
    let target = operation
        .worktree_root
        .join(operation.project_folder.as_str());
    let parent = target.parent().ok_or(GitOperationError::InvalidCandidate(
        "project folder has no parent",
    ))?;
    ensure_directory_chain(&operation.worktree_root, parent)?;
    let staging = parent.join(format!(".surgeist-stage-{}", operation.id));
    let backup = parent.join(format!(".surgeist-backup-{}", operation.id));
    ensure_absent(&staging)?;
    ensure_absent(&backup)?;
    fs::create_dir(&staging).map_err(|source| io_error(&staging, source))?;
    if let Err(error) = write_staging_tree(operation, &staging) {
        let _ = fs::remove_dir_all(&staging);
        return Err(error);
    }
    let had_target = match fs::symlink_metadata(&target) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() {
                let _ = fs::remove_dir_all(&staging);
                return Err(GitOperationError::Symlink(target));
            }
            validate_no_links(&target)?;
            fs::rename(&target, &backup).map_err(|source| io_error(&target, source))?;
            true
        }
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => false,
        Err(source) => return Err(io_error(&target, source)),
    };
    if let Err(source) = fs::rename(&staging, &target) {
        if had_target {
            let _ = fs::rename(&backup, &target);
        }
        return Err(io_error(&target, source));
    }
    let commit_result = canonical_generated_commit(
        &operation.worktree_root,
        &operation.git_directory,
        &operation.project_folder,
        &operation.expected_head,
        &operation.id,
        &operation.metadata.commit_message,
    );
    match commit_result {
        Ok(commit) => {
            if had_target {
                fs::remove_dir_all(&backup).map_err(|source| io_error(&backup, source))?;
            }
            Ok(commit)
        }
        Err(error) => {
            let restore = (|| {
                validate_no_links(&target)?;
                fs::remove_dir_all(&target).map_err(|source| io_error(&target, source))?;
                if had_target {
                    fs::rename(&backup, &target).map_err(|source| io_error(&backup, source))?;
                }
                Ok::<_, GitOperationError>(())
            })();
            restore?;
            Err(error)
        }
    }
}

fn validate_prepared_operation(
    operation: &StoredGeneratedOperation,
) -> Result<(), GitOperationError> {
    let digest = prepared_digest(
        &operation.id,
        &operation.metadata.candidate_digest,
        &operation.expected_head,
        &operation.metadata.prior_drift_digest,
    )?;
    if digest != operation.prepared_digest {
        return Err(GitOperationError::InvalidCandidate(
            "prepared operation digest does not match persisted content",
        ));
    }
    if operation.files.is_empty() {
        return Err(GitOperationError::InvalidCandidate(
            "candidate has no files",
        ));
    }
    for file in &operation.files {
        if !operation_path_owned(&operation.project_folder, &file.path) {
            return Err(GitOperationError::InvalidCandidate(
                "candidate file escapes the project folder",
            ));
        }
        if digest_bytes(&file.bytes)? != file.digest {
            return Err(GitOperationError::InvalidCandidate(
                "candidate file digest mismatch",
            ));
        }
    }
    Ok(())
}

fn write_staging_tree(
    operation: &StoredGeneratedOperation,
    staging: &Path,
) -> Result<(), GitOperationError> {
    let prefix = format!("{}/", operation.project_folder.as_str());
    for file in &operation.files {
        let relative = file
            .path
            .as_str()
            .strip_prefix(&prefix)
            .ok_or(GitOperationError::InvalidCandidate("file prefix mismatch"))?;
        let destination = staging.join(relative);
        let parent = destination
            .parent()
            .ok_or(GitOperationError::InvalidCandidate("file has no parent"))?;
        create_directories_without_links(staging, parent)?;
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&destination)
            .map_err(|source| io_error(&destination, source))?;
        output
            .write_all(&file.bytes)
            .map_err(|source| io_error(&destination, source))?;
        output
            .sync_all()
            .map_err(|source| io_error(&destination, source))?;
    }
    validate_candidate_tree_at(operation, staging)
}

fn validate_candidate_tree(operation: &StoredGeneratedOperation) -> Result<(), GitOperationError> {
    validate_candidate_tree_at(
        operation,
        &operation
            .worktree_root
            .join(operation.project_folder.as_str()),
    )
}

fn validate_candidate_tree_at(
    operation: &StoredGeneratedOperation,
    root: &Path,
) -> Result<(), GitOperationError> {
    validate_no_links(root)?;
    let prefix = format!("{}/", operation.project_folder.as_str());
    let expected = operation
        .files
        .iter()
        .map(|file| {
            let relative = file
                .path
                .as_str()
                .strip_prefix(&prefix)
                .ok_or(GitOperationError::InvalidCandidate("file prefix mismatch"))?;
            Ok((relative.to_owned(), file.digest.clone()))
        })
        .collect::<Result<BTreeMap<_, _>, GitOperationError>>()?;
    let mut observed = BTreeMap::new();
    collect_tree(root, root, &mut observed)?;
    if expected != observed {
        return Err(GitOperationError::InvalidCandidate(
            "worktree does not match the persisted candidate",
        ));
    }
    Ok(())
}

fn collect_tree(
    root: &Path,
    directory: &Path,
    output: &mut BTreeMap<String, ContentDigest>,
) -> Result<(), GitOperationError> {
    for entry in fs::read_dir(directory).map_err(|source| io_error(directory, source))? {
        let entry = entry.map_err(|source| io_error(directory, source))?;
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path).map_err(|source| io_error(&path, source))?;
        if metadata.file_type().is_symlink() {
            return Err(GitOperationError::Symlink(path));
        }
        if metadata.is_dir() {
            collect_tree(root, &path, output)?;
        } else if metadata.is_file() {
            let relative = path
                .strip_prefix(root)
                .map_err(|_| GitOperationError::InvalidCandidate("tree path escaped"))?;
            let relative = normalized_relative(relative)?;
            output.insert(
                relative,
                digest_bytes(&fs::read(&path).map_err(|source| io_error(&path, source))?)?,
            );
        } else {
            return Err(GitOperationError::InvalidCandidate(
                "candidate contains a special file",
            ));
        }
    }
    Ok(())
}

fn canonical_generated_commit(
    worktree: &Path,
    git_directory: &Path,
    project_folder: &RepositoryRelativePath,
    expected_head: &GitObjectId,
    operation_id: &GitOperationId,
    message: &str,
) -> Result<GitObjectId, GitOperationError> {
    if !message.starts_with("chore(plans): generate P") || message.contains(['\n', '\0']) {
        return Err(GitOperationError::InvalidCandidate(
            "commit message is not a fixed generated-plans message",
        ));
    }
    let index_path = git_directory.join(format!("surgeist-index-{}", operation_id.as_str()));
    let temporary_index = TemporaryIndex::create(index_path)?;
    run_indexed_git(
        worktree,
        temporary_index.path(),
        [OsStr::new("read-tree"), OsStr::new(expected_head.as_str())],
    )?;
    run_indexed_git(
        worktree,
        temporary_index.path(),
        [
            OsStr::new("add"),
            OsStr::new("-A"),
            OsStr::new("--"),
            OsStr::new(project_folder.as_str()),
        ],
    )?;
    let output = Command::new("git")
        .args([OsStr::new("commit"), OsStr::new("-m"), OsStr::new(message)])
        .current_dir(worktree)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_INDEX_FILE", temporary_index.path())
        .output()
        .map_err(|source| io_error(worktree, source))?;
    if !output.status.success() {
        return Err(GitOperationError::GitFailed(
            String::from_utf8_lossy(&output.stderr).into_owned(),
        ));
    }
    let output = Command::new("git")
        .args(["rev-parse", "--verify", "HEAD^{commit}"])
        .current_dir(worktree)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .map_err(|source| io_error(worktree, source))?;
    if !output.status.success() {
        return Err(GitOperationError::GitFailed(
            String::from_utf8_lossy(&output.stderr).into_owned(),
        ));
    }
    GitObjectId::parse(String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .map_err(GitOperationError::Model)
}

fn align_generated_path_in_index(
    operation: &StoredGeneratedOperation,
    commit: &GitObjectId,
) -> Result<(), GitOperationError> {
    let output = Command::new("git")
        .args([
            "reset",
            "--quiet",
            commit.as_str(),
            "--",
            operation.project_folder.as_str(),
        ])
        .current_dir(&operation.worktree_root)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .map_err(|source| io_error(&operation.worktree_root, source))?;
    if !output.status.success() {
        return Err(GitOperationError::GitFailed(
            String::from_utf8_lossy(&output.stderr).into_owned(),
        ));
    }
    Ok(())
}

struct TemporaryIndex {
    path: PathBuf,
}

impl TemporaryIndex {
    fn create(path: PathBuf) -> Result<Self, GitOperationError> {
        ensure_absent(&path)?;
        let lock_path = path.with_extension("lock");
        ensure_absent(&lock_path)?;
        Ok(Self { path })
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TemporaryIndex {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
        let _ = fs::remove_file(self.path.with_extension("lock"));
    }
}

fn run_indexed_git<'a>(
    worktree: &Path,
    index: &Path,
    args: impl IntoIterator<Item = &'a OsStr>,
) -> Result<(), GitOperationError> {
    let output = Command::new("git")
        .args(args)
        .current_dir(worktree)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_INDEX_FILE", index)
        .output()
        .map_err(|source| io_error(worktree, source))?;
    if !output.status.success() {
        return Err(GitOperationError::GitFailed(
            String::from_utf8_lossy(&output.stderr).into_owned(),
        ));
    }
    Ok(())
}

fn ensure_directory_chain(root: &Path, directory: &Path) -> Result<(), GitOperationError> {
    let relative = directory
        .strip_prefix(root)
        .map_err(|_| GitOperationError::InvalidCandidate("directory escaped worktree"))?;
    let mut current = root.to_path_buf();
    for component in relative.components() {
        let Component::Normal(component) = component else {
            return Err(GitOperationError::InvalidCandidate(
                "directory path is not normalized",
            ));
        };
        current.push(component);
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(GitOperationError::Symlink(current));
            }
            Ok(metadata) if metadata.is_dir() => {}
            Ok(_) => {
                return Err(GitOperationError::InvalidCandidate(
                    "directory path is not a directory",
                ));
            }
            Err(source) if source.kind() == std::io::ErrorKind::NotFound => {
                fs::create_dir(&current).map_err(|source| io_error(&current, source))?;
            }
            Err(source) => return Err(io_error(&current, source)),
        }
    }
    Ok(())
}

fn create_directories_without_links(
    root: &Path,
    directory: &Path,
) -> Result<(), GitOperationError> {
    ensure_directory_chain(root, directory)
}

fn validate_no_links(path: &Path) -> Result<(), GitOperationError> {
    let metadata = fs::symlink_metadata(path).map_err(|source| io_error(path, source))?;
    if metadata.file_type().is_symlink() {
        return Err(GitOperationError::Symlink(path.to_path_buf()));
    }
    if metadata.is_dir() {
        for entry in fs::read_dir(path).map_err(|source| io_error(path, source))? {
            let entry = entry.map_err(|source| io_error(path, source))?;
            validate_no_links(&entry.path())?;
        }
    } else if !metadata.is_file() {
        return Err(GitOperationError::InvalidCandidate(
            "owned tree contains a special file",
        ));
    }
    Ok(())
}

fn ensure_absent(path: &Path) -> Result<(), GitOperationError> {
    match fs::symlink_metadata(path) {
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Ok(_) => Err(GitOperationError::InvalidCandidate(
            "operation staging path already exists",
        )),
        Err(source) => Err(io_error(path, source)),
    }
}

fn operation_path_owned(folder: &RepositoryRelativePath, path: &RepositoryRelativePath) -> bool {
    path.as_str()
        .strip_prefix(folder.as_str())
        .is_some_and(|suffix| suffix.starts_with('/') && suffix.len() > 1)
}

fn normalized_relative(path: &Path) -> Result<String, GitOperationError> {
    let mut parts = Vec::new();
    for component in path.components() {
        let Component::Normal(component) = component else {
            return Err(GitOperationError::InvalidCandidate(
                "relative path is not normalized",
            ));
        };
        parts.push(
            component
                .to_str()
                .ok_or(GitOperationError::InvalidCandidate("path is not UTF-8"))?,
        );
    }
    if parts.is_empty() {
        return Err(GitOperationError::InvalidCandidate("path is empty"));
    }
    Ok(parts.join("/"))
}

fn prepared_digest(
    operation_id: &GitOperationId,
    candidate_digest: &ContentDigest,
    expected_head: &GitObjectId,
    drift_digest: &ContentDigest,
) -> Result<ContentDigest, GitOperationError> {
    let mut framed = b"surgeist-agent:coordination:generated-operation:v1".to_vec();
    for value in [
        operation_id.as_str(),
        candidate_digest.as_str(),
        expected_head.as_str(),
        drift_digest.as_str(),
    ] {
        append_part(&mut framed, value.as_bytes());
    }
    digest_bytes(&framed)
}

fn drift_digest(preview: &super::drift::DriftPreview) -> Result<ContentDigest, GitOperationError> {
    let mut framed = b"surgeist-agent:coordination:generated-drift:v1".to_vec();
    for (kind, entries) in [
        ("added", preview.added()),
        ("removed", preview.removed()),
        ("changed", preview.changed()),
        ("unexpected", preview.unexpected()),
    ] {
        for entry in entries {
            append_part(&mut framed, kind.as_bytes());
            append_part(&mut framed, entry.path().as_bytes());
            append_part(
                &mut framed,
                entry
                    .expected_digest()
                    .map_or("", ContentDigest::as_str)
                    .as_bytes(),
            );
            append_part(
                &mut framed,
                entry
                    .observed_digest()
                    .map_or("", ContentDigest::as_str)
                    .as_bytes(),
            );
        }
    }
    digest_bytes(&framed)
}

fn digest_bytes(bytes: &[u8]) -> Result<ContentDigest, GitOperationError> {
    ContentDigest::parse(sha256::digest_hex(bytes)).map_err(GitOperationError::Model)
}

fn append_part(output: &mut Vec<u8>, value: &[u8]) {
    output.extend_from_slice(&u64::try_from(value.len()).unwrap_or(u64::MAX).to_be_bytes());
    output.extend_from_slice(value);
}

fn io_error(path: &Path, source: std::io::Error) -> GitOperationError {
    GitOperationError::Filesystem {
        path: path.to_path_buf(),
        source,
    }
}

fn to_i64(value: u64) -> Result<i64, GitOperationError> {
    i64::try_from(value)
        .map_err(|_| GitOperationError::InvalidCandidate("value exceeds SQLite integer range"))
}
