use super::transaction_boundary::StoreSql as _;

use std::{
    collections::BTreeMap,
    fmt, fs,
    fs::OpenOptions,
    io::Write,
    path::{Component, Path, PathBuf},
    time::Duration,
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
    git_span::{
        AssignmentGitBasis, SpanError, derive_generated_recovery_span, validate_observation,
        validate_status,
    },
    path::HierarchyPath,
    process::StreamLimit,
    renderer::GeneratedProjectCandidate,
    role::GenerationApplyBasis,
    store::{CoordinationStore, RepositoryMutationGuard, RetainedRepositoryMutationDiagnostic},
    transaction_boundary::{MutationClassification, MutationProcedure},
};

mod generated_commit;

use generated_commit::{
    ExactGeneratedCandidateError, GeneratedCommitDisposition, GeneratedCommitExecution,
    GeneratedHeadDecision, align_generated_path_in_index, apply_and_commit,
    exact_generated_candidate_at_head, generated_swap_paths, validate_current_drift_basis,
};

const GIT_LOCAL_MUTATION_DEADLINE: Duration = Duration::from_secs(120);
const GIT_STREAM_LIMIT: StreamLimit = StreamLimit::new(64 * 1024);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::coordination) enum GeneratedMutationCleanupDisposition {
    IncompleteCleanup,
    ExecutorOwnerLost,
}

impl GeneratedMutationCleanupDisposition {
    pub(in crate::coordination) const fn as_str(self) -> &'static str {
        match self {
            Self::IncompleteCleanup => "incomplete cleanup",
            Self::ExecutorOwnerLost => "executor owner loss",
        }
    }
}

#[derive(Debug)]
pub(in crate::coordination) struct GeneratedCommitAmbiguity {
    pub(in crate::coordination) cleanup_disposition: Option<GeneratedMutationCleanupDisposition>,
    pub(in crate::coordination) expected_parent: GitObjectId,
    pub(in crate::coordination) observed_head: Option<GitObjectId>,
    pub(in crate::coordination) candidate_path: PathBuf,
    pub(in crate::coordination) backup_path: PathBuf,
    pub(in crate::coordination) reason: String,
}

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
    StaleGenerationBasis,
    UnexpectedGeneratedDrift(String),
    StaleHead,
    InvalidState(String),
    Filesystem {
        path: PathBuf,
        source: std::io::Error,
    },
    Symlink(PathBuf),
    GitFailed(String),
    AmbiguousGeneratedCommit(Box<GeneratedCommitAmbiguity>),
    ExternalOutcomeUnknown(Box<RetainedRepositoryMutationDiagnostic>),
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
            Self::StaleGenerationBasis => {
                formatter.write_str("generated plans preview basis changed")
            }
            Self::UnexpectedGeneratedDrift(path) => {
                write!(formatter, "generated plans refuse unexpected path '{path}'")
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
            Self::AmbiguousGeneratedCommit(ambiguity) => {
                let cleanup_context = match ambiguity.cleanup_disposition {
                    Some(GeneratedMutationCleanupDisposition::IncompleteCleanup) => {
                        " with incomplete cleanup"
                    }
                    Some(GeneratedMutationCleanupDisposition::ExecutorOwnerLost) => {
                        " after executor owner loss"
                    }
                    None => "",
                };
                write!(
                    formatter,
                    "generated Git commit is ambiguous{cleanup_context} after expected parent '{}' \
                 (observed HEAD '{}'); candidate '{}' and backup '{}' were preserved: {reason}",
                    ambiguity.expected_parent.as_str(),
                    ambiguity
                        .observed_head
                        .as_ref()
                        .map_or("unavailable", GitObjectId::as_str),
                    ambiguity.candidate_path.display(),
                    ambiguity.backup_path.display(),
                    reason = ambiguity.reason,
                )
            }
            Self::ExternalOutcomeUnknown(diagnostic) => {
                write!(
                    formatter,
                    "repository mutation outcome requires reconciliation: {diagnostic}"
                )
            }
            Self::InterruptedAfterGitCommit => {
                formatter.write_str("simulated interruption after canonical Git commit")
            }
            Self::Journal(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for GitOperationError {}

impl GitOperationError {
    fn ambiguous_generated_commit(
        expected_parent: GitObjectId,
        observed_head: Option<GitObjectId>,
        candidate_path: PathBuf,
        backup_path: PathBuf,
        reason: String,
    ) -> Self {
        Self::AmbiguousGeneratedCommit(Box::new(GeneratedCommitAmbiguity {
            cleanup_disposition: None,
            expected_parent,
            observed_head,
            candidate_path,
            backup_path,
            reason,
        }))
    }
}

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

impl GitOperationError {
    fn from_repository_mutation_admission(
        diagnostic: RetainedRepositoryMutationDiagnostic,
    ) -> Self {
        match diagnostic {
            RetainedRepositoryMutationDiagnostic::GeneratedCommit {
                cleanup_disposition,
                expected_parent,
                observed_head,
                candidate_path,
                backup_path,
                reason,
            } => Self::AmbiguousGeneratedCommit(Box::new(GeneratedCommitAmbiguity {
                cleanup_disposition: Some(cleanup_disposition),
                expected_parent,
                observed_head,
                candidate_path,
                backup_path,
                reason,
            })),
            diagnostic @ RetainedRepositoryMutationDiagnostic::Publication { .. } => {
                Self::ExternalOutcomeUnknown(Box::new(diagnostic))
            }
            #[cfg(test)]
            diagnostic @ RetainedRepositoryMutationDiagnostic::Synthetic { .. } => {
                Self::ExternalOutcomeUnknown(Box::new(diagnostic))
            }
        }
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    drift: Option<Vec<super::role::GenerationDriftFact>>,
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

    pub(super) async fn require_recorded_generated_operation_in_transaction(
        &self,
        connection: &Connection,
        assignment_id: &AssignmentId,
    ) -> Result<(), GitOperationError> {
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

    #[cfg(test)]
    pub(super) async fn prepare_generated_operation(
        &self,
        assignment_id: &AssignmentId,
        candidate: &GeneratedProjectCandidate,
    ) -> Result<PreparedGeneratedOperation, GitOperationError> {
        let operation = {
            let connection = self.database.connect()?;
            operation_basis(&connection, assignment_id).await?
        };
        let project_folder =
            Path::new(operation.basis.worktree_root().as_str()).join(candidate.project_folder());
        let preview = candidate.generation_preview(Some(&project_folder))?;
        self.prepare_generated_operation_against_basis(assignment_id, candidate, preview.basis())
            .await
    }

    pub(super) async fn prepare_generated_operation_against_basis(
        &self,
        assignment_id: &AssignmentId,
        candidate: &GeneratedProjectCandidate,
        expected_preview: &GenerationApplyBasis,
    ) -> Result<PreparedGeneratedOperation, GitOperationError> {
        let initial_basis = {
            let connection = self.database.connect()?;
            operation_basis(&connection, assignment_id).await?
        };
        let _repository = self
            .repository_mutation_guard(initial_basis.basis.repository_directory().as_str())
            .await
            .map_err(GitOperationError::from_repository_mutation_admission)?;
        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction = super::transaction_boundary::begin_mutation(
            &mut connection,
            MutationProcedure::PrepareGeneratedOperation,
            MutationClassification::GitPrepareGeneratedOperation,
        )
        .await?;
        let basis = operation_basis(&transaction, assignment_id).await?;
        if basis.basis.repository_directory() != initial_basis.basis.repository_directory() {
            return Err(GitOperationError::StaleHead);
        }
        if let Some(existing) =
            matching_generated_operation(&transaction, assignment_id, candidate, expected_preview)
                .await?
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
        let live_preview = candidate.generation_preview_from_drift(&preview);
        validate_expected_preview(expected_preview, &live_preview)?;
        validate_status(&basis.basis, observation.status())?;
        let prior_drift_digest = preview.digest();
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
            drift: Some(live_preview.drift().to_vec()),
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

    #[cfg(test)]
    pub(super) async fn advance_generated_operation(
        &self,
        operation_id: &GitOperationId,
        stop: GeneratedOperationStop,
    ) -> Result<GitObjectId, GitOperationError> {
        let repository_directory = self
            .generated_operation_repository_directory(operation_id)
            .await?;
        let repository = self
            .repository_mutation_guard(repository_directory.as_str())
            .await
            .map_err(GitOperationError::from_repository_mutation_admission)?;
        self.advance_generated_operation_while_repository_guarded(operation_id, stop, repository)
            .await
    }

    #[cfg(test)]
    pub(super) async fn advance_generated_operation_with_spawn_failure(
        &self,
        operation_id: &GitOperationId,
    ) -> Result<GitObjectId, GitOperationError> {
        let repository_directory = self
            .generated_operation_repository_directory(operation_id)
            .await?;
        let repository = self
            .repository_mutation_guard(repository_directory.as_str())
            .await
            .map_err(GitOperationError::from_repository_mutation_admission)?;
        self.advance_generated_operation_with_commit_execution(
            operation_id,
            GeneratedOperationStop::Continue,
            GeneratedCommitExecution::InjectSpawnFailure,
            repository,
        )
        .await
    }

    #[cfg(test)]
    pub(super) async fn advance_generated_operation_with_incomplete_cleanup(
        &self,
        operation_id: &GitOperationId,
    ) -> Result<GitObjectId, GitOperationError> {
        let repository_directory = self
            .generated_operation_repository_directory(operation_id)
            .await?;
        let repository = self
            .repository_mutation_guard(repository_directory.as_str())
            .await
            .map_err(GitOperationError::from_repository_mutation_admission)?;
        self.advance_generated_operation_with_commit_execution(
            operation_id,
            GeneratedOperationStop::Continue,
            GeneratedCommitExecution::InjectIncompleteCleanup,
            repository,
        )
        .await
    }

    #[cfg(test)]
    pub(super) async fn advance_generated_operation_with_owner_loss(
        &self,
        operation_id: &GitOperationId,
    ) -> Result<GitObjectId, GitOperationError> {
        let repository_directory = self
            .generated_operation_repository_directory(operation_id)
            .await?;
        let repository = self
            .repository_mutation_guard(repository_directory.as_str())
            .await
            .map_err(GitOperationError::from_repository_mutation_admission)?;
        self.advance_generated_operation_with_commit_execution(
            operation_id,
            GeneratedOperationStop::Continue,
            GeneratedCommitExecution::InjectOwnerLoss,
            repository,
        )
        .await
    }

    async fn advance_generated_operation_while_repository_guarded(
        &self,
        operation_id: &GitOperationId,
        stop: GeneratedOperationStop,
        repository: RepositoryMutationGuard,
    ) -> Result<GitObjectId, GitOperationError> {
        self.advance_generated_operation_with_commit_execution(
            operation_id,
            stop,
            GeneratedCommitExecution::Execute,
            repository,
        )
        .await
    }

    async fn advance_generated_operation_with_commit_execution(
        &self,
        operation_id: &GitOperationId,
        stop: GeneratedOperationStop,
        commit_execution: GeneratedCommitExecution,
        repository: RepositoryMutationGuard,
    ) -> Result<GitObjectId, GitOperationError> {
        let (operation, basis) = {
            let _writer = self.writer.lock().await;
            let connection = self.database.connect()?;
            let operation = read_generated_operation(&connection, operation_id).await?;
            match GeneratedAdvanceDecision::select(&operation.state)? {
                GeneratedAdvanceDecision::ReturnGitCommitted
                | GeneratedAdvanceDecision::ReturnRecorded => {
                    return operation.resulting_commit.ok_or_else(|| {
                        GitOperationError::InvalidState("commit state has no result".to_owned())
                    });
                }
                GeneratedAdvanceDecision::AdvancePrepared => {}
            }
            let basis = operation_basis(&connection, &operation.assignment_id).await?;
            if basis.active_assignment.as_ref() != Some(&operation.assignment_id) {
                return Err(GitOperationError::AssignmentNotReserved);
            }
            (operation, basis)
        };

        let observation = inspect_worktree(&operation.worktree_root).await?;
        validate_operation_identity(&operation, &basis.basis, &observation)?;

        let commit = match GeneratedHeadDecision::select(
            observation.head_commit() == &operation.expected_head,
        ) {
            GeneratedHeadDecision::ApplyAtExpectedHead => {
                validate_current_drift_basis(&operation)?;
                validate_status(&basis.basis, observation.status())?;
                match apply_and_commit(&operation, &basis.basis, commit_execution).await? {
                    GeneratedCommitDisposition::Committed(commit) => commit,
                    GeneratedCommitDisposition::Ambiguous {
                        observed_head,
                        candidate_path,
                        backup_path,
                        reason,
                    } => {
                        return Err(GitOperationError::ambiguous_generated_commit(
                            operation.expected_head.clone(),
                            observed_head,
                            candidate_path,
                            backup_path,
                            reason,
                        ));
                    }
                    GeneratedCommitDisposition::UnprovenMutation {
                        cleanup_disposition,
                        observed_head,
                        candidate_path,
                        backup_path,
                        reason,
                    } => {
                        let retained = RetainedRepositoryMutationDiagnostic::generated_commit(
                            cleanup_disposition,
                            operation.expected_head.clone(),
                            observed_head,
                            candidate_path,
                            backup_path,
                            reason,
                        );
                        let error =
                            GitOperationError::from_repository_mutation_admission(retained.clone());
                        repository.fail_closed(retained);
                        return Err(error);
                    }
                }
            }
            GeneratedHeadDecision::RecoverCandidateTree => {
                let (candidate_path, backup_path) = generated_swap_paths(&operation)?;
                if fs::symlink_metadata(&backup_path).is_ok() {
                    return Err(GitOperationError::ambiguous_generated_commit(
                        operation.expected_head.clone(),
                        Some(observation.head_commit().clone()),
                        candidate_path,
                        backup_path,
                        "a prior ambiguous commit attempt left preserved backup evidence"
                            .to_owned(),
                    ));
                }
                match exact_generated_candidate_at_head(&operation, &basis.basis, &observation)
                    .await
                {
                    Ok(()) => {}
                    Err(ExactGeneratedCandidateError::StaleGenerationBasis) => {
                        return Err(GitOperationError::StaleGenerationBasis);
                    }
                    Err(ExactGeneratedCandidateError::Ambiguous(reason)) => {
                        return Err(GitOperationError::ambiguous_generated_commit(
                            operation.expected_head.clone(),
                            Some(observation.head_commit().clone()),
                            candidate_path,
                            backup_path,
                            reason,
                        ));
                    }
                }
                observation.head_commit().clone()
            }
        };
        if stop == GeneratedOperationStop::AfterGitCommitBeforeJournal {
            return Err(GitOperationError::InterruptedAfterGitCommit);
        }
        align_generated_path_in_index(&operation, &commit).await?;

        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction = super::transaction_boundary::begin_mutation(
            &mut connection,
            MutationProcedure::AdvanceGeneratedOperation,
            MutationClassification::GitAdvanceGeneratedOperation,
        )
        .await?;
        let current = read_generated_operation(&transaction, operation_id).await?;
        match GeneratedAdvanceDecision::select(&current.state)? {
            GeneratedAdvanceDecision::ReturnGitCommitted
            | GeneratedAdvanceDecision::ReturnRecorded => {
                let recorded = current.resulting_commit.ok_or_else(|| {
                    GitOperationError::InvalidState("commit state has no result".to_owned())
                })?;
                if recorded != commit {
                    return Err(GitOperationError::StaleHead);
                }
                transaction.commit().await?;
                return Ok(recorded);
            }
            GeneratedAdvanceDecision::AdvancePrepared => {}
        }
        let current_basis = operation_basis(&transaction, &current.assignment_id).await?;
        if current_basis.active_assignment.as_ref() != Some(&current.assignment_id)
            || current_basis.basis != basis.basis
        {
            return Err(GitOperationError::AssignmentNotReserved);
        }
        let changed = transaction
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
        if changed != 1 {
            return Err(GitOperationError::InvalidState(current.state));
        }
        append_checkpoint(
            &transaction,
            operation_id.as_str(),
            &current.workspace_id,
            &current.project_path,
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
        let repository_directory = self
            .generated_operation_repository_directory(operation_id)
            .await?;
        let repository = self
            .repository_mutation_guard(repository_directory.as_str())
            .await
            .map_err(GitOperationError::from_repository_mutation_admission)?;
        let state = {
            let connection = self.database.connect()?;
            read_generated_operation(&connection, operation_id).await?
        };
        let commit = match GeneratedReconcileDecision::select(&state.state)? {
            GeneratedReconcileDecision::AdvancePrepared => {
                self.advance_generated_operation_while_repository_guarded(
                    operation_id,
                    GeneratedOperationStop::Continue,
                    repository,
                )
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
                    .submit_generated_git_assignment_while_repository_guarded(&state.assignment_id)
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
        let repository_directory = self
            .generated_operation_repository_directory(operation_id)
            .await?;
        let _repository = self
            .repository_mutation_guard(repository_directory.as_str())
            .await
            .map_err(GitOperationError::from_repository_mutation_admission)?;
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

    async fn generated_operation_repository_directory(
        &self,
        operation_id: &GitOperationId,
    ) -> Result<String, GitOperationError> {
        let connection = self.database.connect()?;
        let operation = read_generated_operation(&connection, operation_id).await?;
        let basis = operation_basis(&connection, &operation.assignment_id).await?;
        if Path::new(basis.basis.git_directory().as_str()) != operation.git_directory {
            return Err(GitOperationError::StaleHead);
        }
        Ok(basis.basis.repository_directory().as_str().to_owned())
    }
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
    expected_preview: &GenerationApplyBasis,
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
    let Some(persisted_drift) = operation.metadata.drift.as_ref() else {
        return Err(GitOperationError::StaleGenerationBasis);
    };
    if expected_preview.snapshot_digest != candidate.snapshot_digest().as_str()
        || expected_preview.candidate_digest != candidate.digest().as_str()
        || expected_preview.drift_digest != operation.metadata.prior_drift_digest.as_str()
        || persisted_drift != &expected_preview.drift
    {
        return Err(GitOperationError::StaleGenerationBasis);
    }
    Ok(Some(operation))
}

fn validate_expected_preview(
    expected: &GenerationApplyBasis,
    observed: &super::renderer::GenerationPreview,
) -> Result<(), GitOperationError> {
    if let Some(unexpected) = observed
        .drift()
        .iter()
        .find(|fact| fact.kind == super::role::GenerationDriftKind::Unexpected)
    {
        return Err(GitOperationError::UnexpectedGeneratedDrift(
            unexpected.path.clone(),
        ));
    }
    if expected != observed.basis() {
        return Err(GitOperationError::StaleGenerationBasis);
    }
    Ok(())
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
