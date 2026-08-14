use super::transaction_boundary::StoreSql as _;

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    io::{self, Write},
    path::{Path, PathBuf},
};

use turso::{Connection, Error as TursoError, Value};

use super::{
    domain::{
        ActionKind, AssignmentId, ContentDigest, ContextDigest, CoordinationRole, GitBasisId,
        GitObjectId, GitSpanId, PlanningSnapshotId, RepositoryId, WorkspaceId, WorktreeId,
    },
    git_adapter::{GitAdapterError, RepositoryObservation, inspect_worktree},
    git_journal::{GitJournalError, append_checkpoint},
    git_span::{
        AssignmentGitBasis, AuthorizedWriteSet, DerivedCommit, DerivedGitSpan, DerivedPathChange,
        SpanError, derive_generated_submission_span, derive_stable_submission_span,
    },
    lifecycle::project_of,
    path::HierarchyPath,
    role::{
        GitCommitView, GitEvidenceAggregation, GitEvidenceSetView, GitEvidenceView,
        GitPathChangeView, GitSpanView, RepositoryBasisView,
    },
    store::{CoordinationStore, RetainedRepositoryMutationDiagnostic},
    transaction_boundary::{MutationClassification, MutationProcedure},
};

#[cfg(test)]
use super::{
    domain::RepositoryRelativePath, git_journal::reduce_events, git_span::GitPathChangeKind,
};

#[derive(Debug)]
pub(super) enum GitStoreError {
    Backend(TursoError),
    Serialize(serde_json::Error),
    Adapter(GitAdapterError),
    Span(SpanError),
    UnknownProject(HierarchyPath),
    #[cfg(test)]
    UnknownWorktree(PathBuf),
    WorktreeReserved,
    WorktreeIdentityMismatch(&'static str),
    AssignmentNotReserved,
    DuplicateCommitOwnership(GitObjectId),
    EvidenceLimitExceeded {
        spans: usize,
        commits: usize,
    },
    EvidencePayloadLimitExceeded {
        component: &'static str,
        observed: usize,
        limit: usize,
    },
    ExternalOutcomeUnknown(Box<RetainedRepositoryMutationDiagnostic>),
    Corrupt(String),
    Journal(GitJournalError),
}

impl fmt::Display for GitStoreError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Backend(error) => write!(formatter, "coordination Git store failed: {error}"),
            Self::Serialize(error) => {
                write!(formatter, "coordination Git data is invalid: {error}")
            }
            Self::Adapter(error) => error.fmt(formatter),
            Self::Span(error) => error.fmt(formatter),
            Self::UnknownProject(path) => {
                write!(formatter, "Git project '{path}' is not registered")
            }
            #[cfg(test)]
            Self::UnknownWorktree(path) => {
                write!(
                    formatter,
                    "Git worktree '{}' is not registered",
                    path.display()
                )
            }
            Self::WorktreeReserved => {
                formatter.write_str("canonical Git worktree already has an active assignment")
            }
            Self::WorktreeIdentityMismatch(field) => {
                write!(formatter, "registered Git worktree {field} changed")
            }
            Self::AssignmentNotReserved => {
                formatter.write_str("assignment does not own the active worktree reservation")
            }
            Self::DuplicateCommitOwnership(commit) => {
                write!(
                    formatter,
                    "Git commit '{}' is already attributed",
                    commit.as_str()
                )
            }
            Self::EvidenceLimitExceeded { spans, commits } => {
                write!(
                    formatter,
                    "Git evidence exceeds the bounded review contract ({spans} spans, {commits} commits)"
                )
            }
            Self::EvidencePayloadLimitExceeded {
                component,
                observed,
                limit,
            } => {
                write!(
                    formatter,
                    "Git evidence {component} exceeds its bounded review contract \
                     ({observed} bytes or items, limit {limit})"
                )
            }
            Self::ExternalOutcomeUnknown(diagnostic) => {
                write!(
                    formatter,
                    "repository mutation outcome requires reconciliation: {diagnostic}"
                )
            }
            Self::Corrupt(reason) => {
                write!(formatter, "coordination Git state is corrupt: {reason}")
            }
            Self::Journal(error) => error.fmt(formatter),
        }
    }
}

const MAX_GIT_EVIDENCE_SPANS: usize = 128;
const MAX_GIT_EVIDENCE_COMMITS: usize = 512;
const MAX_GIT_COMMIT_PARENTS: usize = 64;
const MAX_GIT_COMMIT_CHANGED_PATHS: usize = 1_024;
const MAX_GIT_COMMIT_PARENTS_JSON_BYTES: usize = 8 * 1_024;
const MAX_GIT_COMMIT_CHANGED_PATHS_JSON_BYTES: usize = 128 * 1_024;
const MAX_GIT_BASIS_JSON_BYTES: usize = 512 * 1_024;
const MAX_GIT_EVIDENCE_INPUT_JSON_BYTES: usize = 1_024 * 1_024;
const MAX_GIT_EVIDENCE_OUTPUT_JSON_BYTES: usize = 1_024 * 1_024;
const GIT_EVIDENCE_SPAN_QUERY_LIMIT: i64 = 129;
const GIT_EVIDENCE_COMMIT_QUERY_LIMIT: i64 = 513;
const MAX_GIT_BASIS_JSON_BYTES_I64: i64 = 512 * 1_024;

#[derive(Debug, Default)]
struct EvidencePayloadBudget {
    input_json_bytes: usize,
}

impl EvidencePayloadBudget {
    fn consume(&mut self, bytes: usize) -> Result<(), GitStoreError> {
        self.input_json_bytes = self.input_json_bytes.saturating_add(bytes);
        require_payload_limit(
            "aggregate input JSON",
            self.input_json_bytes,
            MAX_GIT_EVIDENCE_INPUT_JSON_BYTES,
        )
    }
}

#[derive(Debug)]
struct BoundedJsonWriter {
    bytes: usize,
    limit: usize,
    exceeded: bool,
}

impl BoundedJsonWriter {
    const fn new(limit: usize) -> Self {
        Self {
            bytes: 0,
            limit,
            exceeded: false,
        }
    }
}

impl Write for BoundedJsonWriter {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        let observed = self.bytes.saturating_add(buffer.len());
        if observed > self.limit {
            self.bytes = observed;
            self.exceeded = true;
            return Err(io::Error::other("bounded JSON output exceeded"));
        }
        self.bytes = observed;
        Ok(buffer.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl std::error::Error for GitStoreError {}

impl From<TursoError> for GitStoreError {
    fn from(error: TursoError) -> Self {
        Self::Backend(error)
    }
}

impl From<serde_json::Error> for GitStoreError {
    fn from(error: serde_json::Error) -> Self {
        Self::Serialize(error)
    }
}

impl From<GitAdapterError> for GitStoreError {
    fn from(error: GitAdapterError) -> Self {
        Self::Adapter(error)
    }
}

impl From<SpanError> for GitStoreError {
    fn from(error: SpanError) -> Self {
        Self::Span(error)
    }
}

impl From<GitJournalError> for GitStoreError {
    fn from(error: GitJournalError) -> Self {
        Self::Journal(error)
    }
}

impl GitStoreError {
    fn from_repository_mutation_admission(
        diagnostic: RetainedRepositoryMutationDiagnostic,
    ) -> Self {
        match diagnostic {
            diagnostic @ RetainedRepositoryMutationDiagnostic::GeneratedCommit { .. }
            | diagnostic @ RetainedRepositoryMutationDiagnostic::Publication { .. } => {
                Self::ExternalOutcomeUnknown(Box::new(diagnostic))
            }
            #[cfg(test)]
            diagnostic @ RetainedRepositoryMutationDiagnostic::Synthetic { .. } => {
                Self::ExternalOutcomeUnknown(Box::new(diagnostic))
            }
        }
    }
}

fn require_payload_limit(
    component: &'static str,
    observed: usize,
    limit: usize,
) -> Result<(), GitStoreError> {
    if observed <= limit {
        Ok(())
    } else {
        Err(GitStoreError::EvidencePayloadLimitExceeded {
            component,
            observed,
            limit,
        })
    }
}

#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RegisteredWorktree {
    repository_id: RepositoryId,
    observation: RepositoryObservation,
}

#[derive(Debug, Clone)]
pub(super) struct GitCheckoutRequest {
    pub(super) assignment_id: AssignmentId,
    pub(super) workspace_id: WorkspaceId,
    pub(super) project_path: HierarchyPath,
    pub(super) target_path: HierarchyPath,
    pub(super) generation: u64,
    pub(super) role: CoordinationRole,
    pub(super) action: ActionKind,
    pub(super) context_digest: ContextDigest,
    pub(super) planning_snapshot_id: PlanningSnapshotId,
    pub(super) worktree_root: PathBuf,
    pub(super) check_policy_digest: ContentDigest,
    pub(super) authorized_write_set: AuthorizedWriteSet,
}

pub(super) async fn persist_preflighted_checkout_in_transaction(
    connection: &Connection,
    request: &GitCheckoutRequest,
    expected_basis: &AssignmentGitBasis,
    observation: &RepositoryObservation,
) -> Result<(), GitStoreError> {
    let repository_id =
        project_repository_id(connection, &request.workspace_id, &request.project_path).await?;
    validate_or_record_repository(connection, &repository_id, observation).await?;
    let canonical_root = observation.worktree_root().as_str();
    let registered = if let Some(existing) =
        read_registered_worktree(connection, &request.workspace_id, canonical_root).await?
    {
        validate_registered_observation(&existing, observation)?;
        existing
    } else {
        let registered = RegisteredRow {
            id: WorktreeId::generate(),
            repository_id: repository_id.clone(),
            canonical_root: canonical_root.to_owned(),
            git_directory: observation.git_directory().as_str().to_owned(),
        };
        connection
            .sql_execute(
                "INSERT INTO coordination_git_worktrees (
                    worktree_id, workspace_id, repository_id, canonical_root,
                    git_directory, active_assignment_id
                 ) VALUES (?, ?, ?, ?, ?, NULL)",
                vec![
                    Value::Text(registered.id.to_string()),
                    Value::Text(request.workspace_id.to_string()),
                    Value::Text(registered.repository_id.to_string()),
                    Value::Text(registered.canonical_root.clone()),
                    Value::Text(registered.git_directory.clone()),
                ],
            )
            .await?;
        append_checkpoint(
            connection,
            registered.id.as_str(),
            &request.workspace_id,
            &request.project_path,
            "repository_registered",
        )
        .await?;
        append_checkpoint(
            connection,
            registered.id.as_str(),
            &request.workspace_id,
            &request.project_path,
            "worktree_registered",
        )
        .await?;
        registered
    };
    if registered.repository_id != repository_id {
        return Err(GitStoreError::WorktreeIdentityMismatch("repository"));
    }
    let observed_basis = AssignmentGitBasis::capture(
        observation,
        request.check_policy_digest.clone(),
        request.authorized_write_set.clone(),
    )?;
    if &observed_basis != expected_basis {
        return Err(GitStoreError::WorktreeIdentityMismatch(
            "preflighted checkout basis",
        ));
    }
    let changed = connection
        .sql_execute(
            "UPDATE coordination_git_worktrees
             SET active_assignment_id = ?
             WHERE worktree_id = ? AND active_assignment_id IS NULL",
            vec![
                Value::Text(request.assignment_id.to_string()),
                Value::Text(registered.id.to_string()),
            ],
        )
        .await?;
    if changed != 1 {
        return Err(GitStoreError::WorktreeReserved);
    }
    persist_checkout(
        connection,
        request,
        &registered,
        &GitBasisId::generate(),
        &observed_basis,
    )
    .await
}

#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CheckedOutGitAssignment {
    assignment_id: AssignmentId,
}

#[cfg(test)]
impl CheckedOutGitAssignment {
    #[cfg(test)]
    pub(super) const fn assignment_id(&self) -> &AssignmentId {
        &self.assignment_id
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ReservationRelease {
    Completion,
    CheckIn,
    PlanningRevision,
    #[cfg(test)]
    CoordinatorRecovery,
}

impl ReservationRelease {
    const fn mutation_classification(self) -> MutationClassification {
        match self {
            Self::Completion => MutationClassification::GitReleaseCompletion,
            Self::CheckIn => MutationClassification::GitReleaseCheckIn,
            Self::PlanningRevision => MutationClassification::GitReleasePlanningRevision,
            #[cfg(test)]
            Self::CoordinatorRecovery => MutationClassification::GitReleaseCoordinatorRecovery,
        }
    }
}

#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ReviewGitEvidence {
    commits: Vec<DerivedCommit>,
}

#[derive(Debug, Clone)]
struct EvidenceSpan {
    span_id: String,
    path: HierarchyPath,
    basis: AssignmentGitBasis,
    head_commit: GitObjectId,
    commits: Vec<DerivedCommit>,
}

#[cfg(test)]
impl ReviewGitEvidence {
    pub(super) fn commits(&self) -> &[DerivedCommit] {
        &self.commits
    }
}

impl CoordinationStore {
    pub(super) async fn validate_frozen_git_basis(
        &self,
        assignment_id: &AssignmentId,
        frozen: &RepositoryBasisView,
    ) -> Result<(), GitStoreError> {
        let connection = self.database.connect()?;
        let stored = read_assignment_basis(&connection, assignment_id).await?;
        let basis = &stored.basis;
        if basis.repository_directory().as_str() != frozen.repository_root
            || basis.worktree_root().as_str() != frozen.worktree_root
            || basis.head_reference().as_str() != frozen.branch
            || basis.base_commit().as_str() != frozen.base_commit
            || basis.base_tree().as_str() != frozen.base_tree
            || basis.preexisting_status().digest().as_str() != frozen.status_digest
            || !basis
                .authorized_write_set()
                .paths()
                .map(|path| path.as_str())
                .eq(frozen.authorized_write_paths.iter().map(String::as_str))
        {
            return Err(GitStoreError::WorktreeIdentityMismatch(
                "frozen assignment basis",
            ));
        }
        Ok(())
    }

    #[cfg(test)]
    pub(super) async fn set_assignment_context_digest(
        &self,
        assignment_id: &AssignmentId,
        context_digest: &ContextDigest,
    ) -> Result<(), GitStoreError> {
        let _writer = self.writer.lock().await;
        let connection = self.database.connect()?;
        let changed = connection
            .sql_execute(
                "UPDATE coordination_assignments SET context_digest = ? WHERE assignment_id = ?",
                vec![
                    Value::Text(context_digest.as_str().to_owned()),
                    Value::Text(assignment_id.to_string()),
                ],
            )
            .await?;
        if changed != 1 {
            return Err(GitStoreError::AssignmentNotReserved);
        }
        Ok(())
    }

    #[cfg(test)]
    pub(super) async fn register_git_worktree(
        &self,
        workspace_id: &WorkspaceId,
        project_path: &HierarchyPath,
        worktree_root: impl AsRef<Path>,
    ) -> Result<RegisteredWorktree, GitStoreError> {
        // Registration ordering: workspace writer -> blocking inspection -> immediate Turso write.
        let _writer = self.writer.lock().await;
        let observation = inspect_worktree(worktree_root).await?;
        let mut connection = self.database.connect()?;
        let transaction = super::transaction_boundary::begin_mutation(
            &mut connection,
            MutationProcedure::RegisterGitWorktree,
            MutationClassification::GitRegisterWorktree,
        )
        .await?;
        let repository_id = project_repository_id(&transaction, workspace_id, project_path).await?;
        validate_or_record_repository(&transaction, &repository_id, &observation).await?;

        if let Some(existing) = read_registered_worktree(
            &transaction,
            workspace_id,
            observation.worktree_root().as_str(),
        )
        .await?
        {
            validate_registered_observation(&existing, &observation)?;
            transaction.commit().await?;
            return Ok(RegisteredWorktree {
                repository_id,
                observation,
            });
        }
        let worktree_id = WorktreeId::generate();
        transaction
            .sql_execute(
                "INSERT INTO coordination_git_worktrees (
                    worktree_id, workspace_id, repository_id, canonical_root,
                    git_directory, active_assignment_id
                 ) VALUES (?, ?, ?, ?, ?, NULL)",
                vec![
                    Value::Text(worktree_id.to_string()),
                    Value::Text(workspace_id.to_string()),
                    Value::Text(repository_id.to_string()),
                    Value::Text(observation.worktree_root().as_str().to_owned()),
                    Value::Text(observation.git_directory().as_str().to_owned()),
                ],
            )
            .await?;
        append_checkpoint(
            &transaction,
            worktree_id.as_str(),
            workspace_id,
            project_path,
            "repository_registered",
        )
        .await?;
        append_checkpoint(
            &transaction,
            worktree_id.as_str(),
            workspace_id,
            project_path,
            "worktree_registered",
        )
        .await?;
        transaction.commit().await?;
        Ok(RegisteredWorktree {
            repository_id,
            observation,
        })
    }

    #[cfg(test)]
    pub(super) async fn checkout_git_assignment(
        &self,
        request: GitCheckoutRequest,
    ) -> Result<CheckedOutGitAssignment, GitStoreError> {
        // Required lock order: workspace writer + immediate transaction, reservation, Git inspection.
        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction = super::transaction_boundary::begin_mutation(
            &mut connection,
            MutationProcedure::CheckoutGitAssignment,
            MutationClassification::GitCheckoutAssignment,
        )
        .await?;
        let canonical_root = request
            .worktree_root
            .to_str()
            .ok_or_else(|| GitStoreError::UnknownWorktree(request.worktree_root.clone()))?;
        let registered =
            read_registered_worktree(&transaction, &request.workspace_id, canonical_root)
                .await?
                .ok_or_else(|| GitStoreError::UnknownWorktree(request.worktree_root.clone()))?;
        let project_repository =
            project_repository_id(&transaction, &request.workspace_id, &request.project_path)
                .await?;
        if registered.repository_id != project_repository {
            return Err(GitStoreError::WorktreeIdentityMismatch("repository"));
        }
        let changed = transaction
            .sql_execute(
                "UPDATE coordination_git_worktrees
                 SET active_assignment_id = ?
                 WHERE worktree_id = ? AND active_assignment_id IS NULL",
                vec![
                    Value::Text(request.assignment_id.to_string()),
                    Value::Text(registered.id.to_string()),
                ],
            )
            .await?;
        if changed != 1 {
            return Err(GitStoreError::WorktreeReserved);
        }

        let observation = inspect_worktree(&request.worktree_root).await?;
        validate_registered_observation(&registered, &observation)?;
        let basis = AssignmentGitBasis::capture(
            &observation,
            request.check_policy_digest.clone(),
            request.authorized_write_set.clone(),
        )?;
        let basis_id = GitBasisId::generate();
        persist_checkout(&transaction, &request, &registered, &basis_id, &basis).await?;
        transaction.commit().await?;
        Ok(CheckedOutGitAssignment {
            assignment_id: request.assignment_id,
        })
    }

    #[cfg(test)]
    pub(super) async fn register_and_checkout_git_assignment(
        &self,
        request: GitCheckoutRequest,
    ) -> Result<CheckedOutGitAssignment, GitStoreError> {
        let _writer = self.writer.lock().await;
        let initial_observation = inspect_worktree(&request.worktree_root).await?;
        let mut connection = self.database.connect()?;
        let transaction = super::transaction_boundary::begin_mutation(
            &mut connection,
            MutationProcedure::RegisterAndCheckoutGitAssignment,
            MutationClassification::GitRegisterAndCheckoutAssignment,
        )
        .await?;
        let repository_id =
            project_repository_id(&transaction, &request.workspace_id, &request.project_path)
                .await?;
        validate_or_record_repository(&transaction, &repository_id, &initial_observation).await?;
        let canonical_root = initial_observation.worktree_root().as_str();
        let registered = if let Some(existing) =
            read_registered_worktree(&transaction, &request.workspace_id, canonical_root).await?
        {
            validate_registered_observation(&existing, &initial_observation)?;
            existing
        } else {
            let registered = RegisteredRow {
                id: WorktreeId::generate(),
                repository_id: repository_id.clone(),
                canonical_root: canonical_root.to_owned(),
                git_directory: initial_observation.git_directory().as_str().to_owned(),
            };
            transaction
                .sql_execute(
                    "INSERT INTO coordination_git_worktrees (
                        worktree_id, workspace_id, repository_id, canonical_root,
                        git_directory, active_assignment_id
                     ) VALUES (?, ?, ?, ?, ?, NULL)",
                    vec![
                        Value::Text(registered.id.to_string()),
                        Value::Text(request.workspace_id.to_string()),
                        Value::Text(registered.repository_id.to_string()),
                        Value::Text(registered.canonical_root.clone()),
                        Value::Text(registered.git_directory.clone()),
                    ],
                )
                .await?;
            append_checkpoint(
                &transaction,
                registered.id.as_str(),
                &request.workspace_id,
                &request.project_path,
                "repository_registered",
            )
            .await?;
            append_checkpoint(
                &transaction,
                registered.id.as_str(),
                &request.workspace_id,
                &request.project_path,
                "worktree_registered",
            )
            .await?;
            registered
        };
        if registered.repository_id != repository_id {
            return Err(GitStoreError::WorktreeIdentityMismatch("repository"));
        }
        let changed = transaction
            .sql_execute(
                "UPDATE coordination_git_worktrees
                 SET active_assignment_id = ?
                 WHERE worktree_id = ? AND active_assignment_id IS NULL",
                vec![
                    Value::Text(request.assignment_id.to_string()),
                    Value::Text(registered.id.to_string()),
                ],
            )
            .await?;
        if changed != 1 {
            return Err(GitStoreError::WorktreeReserved);
        }
        let observation = inspect_worktree(&request.worktree_root).await?;
        validate_registered_observation(&registered, &observation)?;
        let basis = AssignmentGitBasis::capture(
            &observation,
            request.check_policy_digest.clone(),
            request.authorized_write_set.clone(),
        )?;
        let basis_id = GitBasisId::generate();
        persist_checkout(&transaction, &request, &registered, &basis_id, &basis).await?;
        transaction.commit().await?;
        Ok(CheckedOutGitAssignment {
            assignment_id: request.assignment_id,
        })
    }

    pub(super) async fn release_git_reservation(
        &self,
        assignment_id: &AssignmentId,
        release: ReservationRelease,
    ) -> Result<(), GitStoreError> {
        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction = super::transaction_boundary::begin_mutation(
            &mut connection,
            MutationProcedure::ReleaseGitReservation,
            release.mutation_classification(),
        )
        .await?;
        release_git_reservation_in_transaction(&transaction, assignment_id, release).await?;
        transaction.commit().await?;
        Ok(())
    }

    #[cfg(test)]
    pub(super) async fn active_git_reservation(
        &self,
        workspace_id: &WorkspaceId,
        worktree_root: &Path,
    ) -> Result<Option<AssignmentId>, GitStoreError> {
        let canonical_root = worktree_root
            .to_str()
            .ok_or_else(|| GitStoreError::UnknownWorktree(worktree_root.to_path_buf()))?;
        let connection = self.database.connect()?;
        let mut rows = connection
            .sql_query(
                "SELECT active_assignment_id FROM coordination_git_worktrees
                 WHERE workspace_id = ? AND canonical_root = ? LIMIT 1",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(canonical_root.to_owned()),
                ],
            )
            .await?;
        let row = rows
            .next()
            .await?
            .ok_or_else(|| GitStoreError::UnknownWorktree(worktree_root.to_path_buf()))?;
        row.get::<Option<String>>(0)?
            .map(AssignmentId::parse)
            .transpose()
            .map_err(|error| GitStoreError::Corrupt(error.to_string()))
    }

    pub(super) async fn submit_git_assignment(
        &self,
        assignment_id: &AssignmentId,
        verification_observation: Option<&RepositoryObservation>,
    ) -> Result<DerivedGitSpan, GitStoreError> {
        self.submit_git_assignment_with_status_policy(
            assignment_id,
            false,
            verification_observation,
        )
        .await
    }

    pub(super) async fn submit_git_assignment_in_transaction(
        &self,
        connection: &Connection,
        assignment_id: &AssignmentId,
        verification_observation: Option<&RepositoryObservation>,
    ) -> Result<DerivedGitSpan, GitStoreError> {
        if let Some(span) = read_assignment_span(connection, assignment_id).await? {
            return Ok(span);
        }
        let stored = read_assignment_basis(connection, assignment_id).await?;
        if stored.active_assignment.as_ref() != Some(assignment_id) {
            return Err(GitStoreError::AssignmentNotReserved);
        }
        let _repository = self
            .repository_mutation_guard(stored.basis.repository_directory().as_str())
            .await
            .map_err(GitStoreError::from_repository_mutation_admission)?;
        let stable = derive_stable_submission_span(stored.basis.clone()).await?;
        if verification_observation
            .is_some_and(|observation| stable.final_observation != *observation)
        {
            return Err(GitStoreError::Span(SpanError::IdentityChanged(
                "ref, HEAD, tree, status, or worktree observation after verification",
            )));
        }
        let final_observation =
            inspect_worktree(Path::new(stored.basis.worktree_root().as_str())).await?;
        if final_observation != stable.final_observation {
            return Err(GitStoreError::Span(SpanError::IdentityChanged(
                "ref, HEAD, tree, status, or worktree observation before recording",
            )));
        }
        persist_submission_span(connection, assignment_id, &stored, &stable.span).await?;
        Ok(stable.span)
    }

    pub(super) async fn submit_generated_git_assignment_while_repository_guarded(
        &self,
        assignment_id: &AssignmentId,
    ) -> Result<DerivedGitSpan, GitStoreError> {
        self.derive_and_record_git_assignment(assignment_id, true, None)
            .await
    }

    async fn submit_git_assignment_with_status_policy(
        &self,
        assignment_id: &AssignmentId,
        generated_index: bool,
        verification_observation: Option<&RepositoryObservation>,
    ) -> Result<DerivedGitSpan, GitStoreError> {
        let connection = self.database.connect()?;
        if let Some(span) = read_assignment_span(&connection, assignment_id).await? {
            return Ok(span);
        }
        let stored = read_assignment_basis(&connection, assignment_id).await?;
        if stored.active_assignment.as_ref() != Some(assignment_id) {
            return Err(GitStoreError::AssignmentNotReserved);
        }
        let _repository = self
            .repository_mutation_guard(stored.basis.repository_directory().as_str())
            .await
            .map_err(GitStoreError::from_repository_mutation_admission)?;
        self.derive_and_record_git_assignment(
            assignment_id,
            generated_index,
            verification_observation,
        )
        .await
    }

    async fn derive_and_record_git_assignment(
        &self,
        assignment_id: &AssignmentId,
        generated_index: bool,
        verification_observation: Option<&RepositoryObservation>,
    ) -> Result<DerivedGitSpan, GitStoreError> {
        let connection = self.database.connect()?;
        if let Some(span) = read_assignment_span(&connection, assignment_id).await? {
            return Ok(span);
        }
        let stored = read_assignment_basis(&connection, assignment_id).await?;
        if stored.active_assignment.as_ref() != Some(assignment_id) {
            return Err(GitStoreError::AssignmentNotReserved);
        }
        let stable = if generated_index {
            derive_generated_submission_span(stored.basis.clone()).await?
        } else {
            derive_stable_submission_span(stored.basis.clone()).await?
        };
        if verification_observation.is_some_and(|verification_observation| {
            stable.final_observation != *verification_observation
        }) {
            return Err(GitStoreError::Span(SpanError::IdentityChanged(
                "ref, HEAD, tree, status, or worktree observation after verification",
            )));
        }
        let final_observation =
            inspect_worktree(Path::new(stored.basis.worktree_root().as_str())).await?;
        if final_observation != stable.final_observation {
            return Err(GitStoreError::Span(SpanError::IdentityChanged(
                "ref, HEAD, tree, status, or worktree observation before recording",
            )));
        }
        let span = stable.span;
        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction = super::transaction_boundary::begin_mutation(
            &mut connection,
            MutationProcedure::RecordGitSubmission,
            MutationClassification::GitRecordSubmission,
        )
        .await?;
        let revalidated = read_assignment_basis(&transaction, assignment_id).await?;
        if revalidated.active_assignment.as_ref() != Some(assignment_id)
            || revalidated.basis != stored.basis
        {
            return Err(GitStoreError::AssignmentNotReserved);
        }
        persist_submission_span(&transaction, assignment_id, &stored, &span).await?;
        transaction.commit().await?;
        Ok(span)
    }

    pub(super) async fn git_evidence(
        &self,
        workspace_id: &WorkspaceId,
        scope: &HierarchyPath,
    ) -> Result<GitEvidenceView, GitStoreError> {
        let connection = self.database.connect()?;
        let spans = read_current_evidence_spans(&connection, workspace_id, scope).await?;
        let direct = evidence_set(
            GitEvidenceAggregation::Direct,
            spans.iter().filter(|span| span.path == *scope),
        )?;
        let recursive = evidence_set(
            GitEvidenceAggregation::Recursive,
            spans
                .iter()
                .filter(|span| span.path == *scope || span.path.is_descendant_of(scope)),
        )?;
        let view = GitEvidenceView {
            path: scope.to_string(),
            direct,
            recursive,
        };
        require_evidence_output_bound(&view)?;
        Ok(view)
    }

    pub(super) async fn selected_git_evidence(
        &self,
        workspace_id: &WorkspaceId,
        scope: &HierarchyPath,
        aggregation: GitEvidenceAggregation,
        span_ids: Option<&[String]>,
    ) -> Result<(GitEvidenceSetView, Vec<String>), GitStoreError> {
        let connection = self.database.connect()?;
        let spans = match span_ids {
            Some(span_ids) => {
                read_exact_evidence_spans(&connection, workspace_id, scope, aggregation, span_ids)
                    .await?
            }
            None => read_current_evidence_spans(&connection, workspace_id, scope).await?,
        };
        let selected = spans
            .iter()
            .filter(|span| {
                span.path == *scope
                    || (aggregation == GitEvidenceAggregation::Recursive
                        && span.path.is_descendant_of(scope))
            })
            .collect::<Vec<_>>();
        let selected_ids = selected.iter().map(|span| span.span_id.clone()).collect();
        let evidence = evidence_set(aggregation, selected.into_iter())?;
        Ok((evidence, selected_ids))
    }

    #[cfg(test)]
    pub(super) async fn review_git_evidence(
        &self,
        workspace_id: &WorkspaceId,
        scope: &HierarchyPath,
        recursive: bool,
    ) -> Result<ReviewGitEvidence, GitStoreError> {
        let connection = self.database.connect()?;
        let mut rows = connection
            .sql_query(
                "SELECT span.git_span_id, span.target_path
                 FROM coordination_git_spans span
                 JOIN coordination_assignments assignment
                   ON assignment.assignment_id = span.assignment_id
                 WHERE span.workspace_id = ?
                   AND assignment.state = 'completed'
                   AND NOT EXISTS (
                       SELECT 1 FROM coordination_action_projection action
                       WHERE action.assignment_id = span.assignment_id
                         AND action.invalidated_sequence IS NOT NULL
                   )
                 ORDER BY span.target_path, span.git_span_id",
                vec![Value::Text(workspace_id.to_string())],
            )
            .await?;
        let mut spans = Vec::new();
        while let Some(row) = rows.next().await? {
            let target = HierarchyPath::parse(&row.get::<String>(1)?)
                .map_err(|error| GitStoreError::Corrupt(error.to_string()))?;
            if &target == scope || (recursive && target.is_descendant_of(scope)) {
                spans.push(row.get::<String>(0)?);
            }
        }
        let mut commits = BTreeMap::new();
        for span in spans {
            for commit in read_span_commits(&connection, &span).await? {
                commits.entry(commit.object_id().clone()).or_insert(commit);
            }
        }
        Ok(ReviewGitEvidence {
            commits: topology_order(commits)?,
        })
    }

    #[cfg(test)]
    pub(super) async fn validate_git_event_replay(&self) -> Result<(), GitStoreError> {
        let _ = reduce_events(&self.database).await?;
        Ok(())
    }
}

async fn read_current_evidence_spans(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    scope: &HierarchyPath,
) -> Result<Vec<EvidenceSpan>, GitStoreError> {
    let descendant_pattern = format!("{scope}/%");
    let mut rows = connection
        .sql_query(
            "SELECT span.target_path, span.head_commit, span.git_span_id,
                    length(CAST(basis.basis_json AS BLOB)),
                    CASE WHEN length(CAST(basis.basis_json AS BLOB)) <= ?
                         THEN basis.basis_json
                         ELSE NULL
                    END
             FROM coordination_git_spans span
             JOIN coordination_assignments assignment
               ON assignment.assignment_id = span.assignment_id
              AND assignment.workspace_id = span.workspace_id
             JOIN coordination_action_projection action
               ON action.assignment_id = assignment.assignment_id
              AND action.workspace_id = assignment.workspace_id
             JOIN coordination_git_bases basis
               ON basis.git_basis_id = span.git_basis_id
              AND basis.assignment_id = span.assignment_id
              AND basis.workspace_id = span.workspace_id
             WHERE span.workspace_id = ?
               AND action.project_path = ?
               AND (span.target_path = ? OR span.target_path LIKE ?)
               AND action.target_path = span.target_path
               AND assignment.state = 'completed'
               AND action.state IN ('completed', 'accepted')
               AND action.invalidated_sequence IS NULL
             ORDER BY span.target_path, action.generation, span.git_span_id
            LIMIT ?",
            vec![
                Value::Integer(MAX_GIT_BASIS_JSON_BYTES_I64),
                Value::Text(workspace_id.to_string()),
                Value::Text(project_of(scope).to_string()),
                Value::Text(scope.to_string()),
                Value::Text(descendant_pattern),
                Value::Integer(GIT_EVIDENCE_SPAN_QUERY_LIMIT),
            ],
        )
        .await?;
    let mut stored_spans = Vec::new();
    let mut payload_budget = EvidencePayloadBudget::default();
    while let Some(row) = rows.next().await? {
        let path = HierarchyPath::parse(&row.get::<String>(0)?)
            .map_err(|error| GitStoreError::Corrupt(error.to_string()))?;
        let basis_bytes = usize::try_from(row.get::<i64>(3)?)
            .map_err(|_| GitStoreError::Corrupt("negative Git basis length".to_owned()))?;
        require_payload_limit(
            "assignment basis JSON",
            basis_bytes,
            MAX_GIT_BASIS_JSON_BYTES,
        )?;
        payload_budget.consume(basis_bytes)?;
        let basis_json = row.get::<Option<String>>(4)?.ok_or_else(|| {
            GitStoreError::Corrupt("bounded Git basis payload is missing".to_owned())
        })?;
        stored_spans.push((
            path,
            GitObjectId::parse(row.get::<String>(1)?)
                .map_err(|error| GitStoreError::Corrupt(error.to_string()))?,
            row.get::<String>(2)?,
            serde_json::from_str(&basis_json)?,
        ));
    }
    if stored_spans.len() > MAX_GIT_EVIDENCE_SPANS {
        return Err(GitStoreError::EvidenceLimitExceeded {
            spans: stored_spans.len(),
            commits: 0,
        });
    }
    let mut spans = Vec::with_capacity(stored_spans.len());
    let mut commit_count = 0_usize;
    for (path, head_commit, span_id, basis) in stored_spans {
        let commits = read_bounded_span_commits(connection, &span_id, &mut payload_budget).await?;
        commit_count = commit_count.saturating_add(commits.len());
        if commit_count > MAX_GIT_EVIDENCE_COMMITS {
            return Err(GitStoreError::EvidenceLimitExceeded {
                spans: spans.len() + 1,
                commits: commit_count,
            });
        }
        spans.push(EvidenceSpan {
            span_id,
            path,
            basis,
            head_commit,
            commits,
        });
    }
    Ok(spans)
}

async fn read_exact_evidence_spans(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    scope: &HierarchyPath,
    aggregation: GitEvidenceAggregation,
    span_ids: &[String],
) -> Result<Vec<EvidenceSpan>, GitStoreError> {
    if span_ids.len() > MAX_GIT_EVIDENCE_SPANS
        || span_ids.iter().collect::<BTreeSet<_>>().len() != span_ids.len()
    {
        return Err(GitStoreError::Corrupt(
            "Git evidence continuation span identities are invalid".into(),
        ));
    }
    let mut spans = Vec::with_capacity(span_ids.len());
    let mut payload_budget = EvidencePayloadBudget::default();
    let mut commit_count = 0_usize;
    for span_id in span_ids {
        GitSpanId::parse(span_id.clone())
            .map_err(|error| GitStoreError::Corrupt(error.to_string()))?;
        let mut rows = connection
            .sql_query(
                "SELECT span.target_path, span.head_commit,
                        length(CAST(basis.basis_json AS BLOB)), basis.basis_json
                 FROM coordination_git_spans span
                 JOIN coordination_git_bases basis
                   ON basis.git_basis_id = span.git_basis_id
                  AND basis.assignment_id = span.assignment_id
                  AND basis.workspace_id = span.workspace_id
                 WHERE span.workspace_id = ? AND span.git_span_id = ? LIMIT 2",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(span_id.clone()),
                ],
            )
            .await?;
        let row = rows.next().await?.ok_or_else(|| {
            GitStoreError::Corrupt("captured Git evidence snapshot is unavailable".into())
        })?;
        if rows.next().await?.is_some() {
            return Err(GitStoreError::Corrupt(
                "captured Git evidence span identity is ambiguous".into(),
            ));
        }
        let path = HierarchyPath::parse(&row.get::<String>(0)?)
            .map_err(|error| GitStoreError::Corrupt(error.to_string()))?;
        let in_scope = path == *scope
            || (aggregation == GitEvidenceAggregation::Recursive && path.is_descendant_of(scope));
        if !in_scope {
            return Err(GitStoreError::Corrupt(
                "captured Git evidence continuation changes scope or aggregation".into(),
            ));
        }
        let basis_bytes = usize::try_from(row.get::<i64>(2)?)
            .map_err(|_| GitStoreError::Corrupt("negative Git basis length".into()))?;
        require_payload_limit(
            "assignment basis JSON",
            basis_bytes,
            MAX_GIT_BASIS_JSON_BYTES,
        )?;
        payload_budget.consume(basis_bytes)?;
        let commits = read_bounded_span_commits(connection, span_id, &mut payload_budget).await?;
        commit_count = commit_count.saturating_add(commits.len());
        if commit_count > MAX_GIT_EVIDENCE_COMMITS {
            return Err(GitStoreError::EvidenceLimitExceeded {
                spans: spans.len() + 1,
                commits: commit_count,
            });
        }
        spans.push(EvidenceSpan {
            span_id: span_id.clone(),
            path,
            basis: serde_json::from_str(&row.get::<String>(3)?)?,
            head_commit: GitObjectId::parse(row.get::<String>(1)?)
                .map_err(|error| GitStoreError::Corrupt(error.to_string()))?,
            commits,
        });
    }
    Ok(spans)
}

fn evidence_set<'a>(
    aggregation: GitEvidenceAggregation,
    spans: impl Iterator<Item = &'a EvidenceSpan>,
) -> Result<GitEvidenceSetView, GitStoreError> {
    let spans = spans.collect::<Vec<_>>();
    let mut commits = BTreeMap::new();
    for span in &spans {
        for commit in &span.commits {
            commits
                .entry(commit.object_id().clone())
                .or_insert_with(|| commit.clone());
        }
    }
    if spans.len() > MAX_GIT_EVIDENCE_SPANS || commits.len() > MAX_GIT_EVIDENCE_COMMITS {
        return Err(GitStoreError::EvidenceLimitExceeded {
            spans: spans.len(),
            commits: commits.len(),
        });
    }
    let commits = topology_order(commits)?;
    Ok(GitEvidenceSetView {
        aggregation,
        spans: spans
            .into_iter()
            .map(|span| GitSpanView {
                path: span.path.to_string(),
                repository_basis: repository_basis_view(&span.basis),
                head_commit: span.head_commit.as_str().to_owned(),
                commit_ids: span
                    .commits
                    .iter()
                    .map(|commit| commit.object_id().as_str().to_owned())
                    .collect(),
            })
            .collect(),
        commits: commits.iter().map(git_commit_view).collect(),
    })
}

fn require_evidence_output_bound(view: &GitEvidenceView) -> Result<(), GitStoreError> {
    let mut writer = BoundedJsonWriter::new(MAX_GIT_EVIDENCE_OUTPUT_JSON_BYTES);
    match serde_json::to_writer(&mut writer, view) {
        Ok(()) => Ok(()),
        Err(_) if writer.exceeded => Err(GitStoreError::EvidencePayloadLimitExceeded {
            component: "serialized output JSON",
            observed: writer.bytes,
            limit: writer.limit,
        }),
        Err(error) => Err(GitStoreError::Serialize(error)),
    }
}

fn git_commit_view(commit: &DerivedCommit) -> GitCommitView {
    GitCommitView {
        commit_id: commit.object_id().as_str().to_owned(),
        tree_id: commit.tree_id().as_str().to_owned(),
        parents: commit
            .parents()
            .iter()
            .map(|parent| parent.as_str().to_owned())
            .collect(),
        subject: commit.subject().to_owned(),
        changes: commit
            .changes()
            .iter()
            .map(|change| GitPathChangeView {
                kind: change.kind(),
                path: change.path().as_str().to_owned(),
            })
            .collect(),
    }
}

fn repository_basis_view(basis: &AssignmentGitBasis) -> RepositoryBasisView {
    RepositoryBasisView {
        repository_root: basis.repository_directory().as_str().to_owned(),
        worktree_root: basis.worktree_root().as_str().to_owned(),
        branch: basis.head_reference().as_str().to_owned(),
        base_commit: basis.base_commit().as_str().to_owned(),
        base_tree: basis.base_tree().as_str().to_owned(),
        status_digest: basis.preexisting_status().digest().as_str().to_owned(),
        authorized_write_paths: basis
            .authorized_write_set()
            .paths()
            .map(|path| path.as_str().to_owned())
            .collect(),
    }
}

pub(super) async fn release_git_reservation_in_transaction(
    connection: &Connection,
    assignment_id: &AssignmentId,
    release: ReservationRelease,
) -> Result<(), GitStoreError> {
    let state = match release {
        ReservationRelease::Completion => "completed",
        ReservationRelease::CheckIn | ReservationRelease::PlanningRevision => "returned",
        #[cfg(test)]
        ReservationRelease::CoordinatorRecovery => "returned",
    };
    connection
        .sql_execute(
            "UPDATE coordination_assignments SET state = ?
             WHERE assignment_id = ? AND state IN ('checked_out', 'blocked', 'completed', 'returned')",
            vec![
                Value::Text(state.to_owned()),
                Value::Text(assignment_id.to_string()),
            ],
        )
        .await?;
    let mut assignment_rows = connection
        .sql_query(
            "SELECT workspace_id, target_path FROM coordination_assignments
             WHERE assignment_id = ? LIMIT 1",
            vec![Value::Text(assignment_id.to_string())],
        )
        .await?;
    let assignment_row = assignment_rows
        .next()
        .await?
        .ok_or(GitStoreError::AssignmentNotReserved)?;
    let workspace_id = WorkspaceId::parse(assignment_row.get::<String>(0)?)
        .map_err(|error| GitStoreError::Corrupt(error.to_string()))?;
    let target_path = HierarchyPath::parse(&assignment_row.get::<String>(1)?)
        .map_err(|error| GitStoreError::Corrupt(error.to_string()))?;
    connection
        .sql_execute(
            "UPDATE coordination_git_worktrees SET active_assignment_id = NULL
             WHERE active_assignment_id = ?",
            vec![Value::Text(assignment_id.to_string())],
        )
        .await?;
    append_checkpoint(
        connection,
        assignment_id.as_str(),
        &workspace_id,
        &target_path,
        "reservation_released",
    )
    .await?;
    Ok(())
}

pub(super) async fn git_reservation_is_active_in_transaction(
    connection: &Connection,
    assignment_id: &AssignmentId,
) -> Result<bool, GitStoreError> {
    let mut rows = connection
        .sql_query(
            "SELECT 1 FROM coordination_git_worktrees
             WHERE active_assignment_id = ? LIMIT 1",
            vec![Value::Text(assignment_id.to_string())],
        )
        .await?;
    Ok(rows.next().await?.is_some())
}

async fn persist_submission_span(
    connection: &Connection,
    assignment_id: &AssignmentId,
    stored: &StoredBasis,
    span: &DerivedGitSpan,
) -> Result<(), GitStoreError> {
    let commit_payloads = encode_span_commit_payloads(span)?;
    let span_id = GitSpanId::generate();
    connection
        .sql_execute(
            "INSERT INTO coordination_git_spans (
                git_span_id, workspace_id, git_basis_id, assignment_id,
                target_path, head_commit
             ) VALUES (?, ?, ?, ?, ?, ?)",
            vec![
                Value::Text(span_id.to_string()),
                Value::Text(stored.workspace_id.to_string()),
                Value::Text(stored.basis_id.to_string()),
                Value::Text(assignment_id.to_string()),
                Value::Text(stored.target_path.to_string()),
                Value::Text(span.head().as_str().to_owned()),
            ],
        )
        .await?;
    persist_span_commits(
        connection,
        &span_id,
        &stored.repository_id,
        span,
        commit_payloads,
    )
    .await?;
    connection
        .sql_execute(
            "UPDATE coordination_assignments SET state = 'completed' WHERE assignment_id = ?",
            vec![Value::Text(assignment_id.to_string())],
        )
        .await?;
    connection
        .sql_execute(
            "UPDATE coordination_git_worktrees SET active_assignment_id = NULL
             WHERE active_assignment_id = ?",
            vec![Value::Text(assignment_id.to_string())],
        )
        .await?;
    for transition in ["span_recorded", "attribution_recorded"] {
        append_checkpoint(
            connection,
            span_id.as_str(),
            &stored.workspace_id,
            &stored.target_path,
            transition,
        )
        .await?;
    }
    Ok(())
}

async fn persist_span_commits(
    connection: &Connection,
    span_id: &GitSpanId,
    repository_id: &RepositoryId,
    span: &DerivedGitSpan,
    payloads: Vec<EncodedCommitPayload>,
) -> Result<(), GitStoreError> {
    if payloads.len() != span.commits().len() {
        return Err(GitStoreError::Corrupt(
            "encoded commit payload count changed".to_owned(),
        ));
    }
    for (index, (commit, payload)) in span.commits().iter().zip(payloads).enumerate() {
        let ordinal = u64::try_from(index + 1)
            .map_err(|_| GitStoreError::Corrupt("span ordinal overflow".to_owned()))?;
        let result = connection
            .sql_execute(
                "INSERT INTO coordination_git_span_commits (
                    git_span_id, repository_id, ordinal, commit_id, tree_id,
                    parents_json, changed_paths_json
                 ) VALUES (?, ?, ?, ?, ?, ?, ?)",
                vec![
                    Value::Text(span_id.to_string()),
                    Value::Text(repository_id.to_string()),
                    Value::Integer(to_i64(ordinal)?),
                    Value::Text(commit.object_id().as_str().to_owned()),
                    Value::Text(commit.tree_id().as_str().to_owned()),
                    Value::Text(payload.parents_json),
                    Value::Text(payload.changed_paths_json),
                ],
            )
            .await;
        if let Err(error) = result {
            if is_unique_violation(&error) {
                return Err(GitStoreError::DuplicateCommitOwnership(
                    commit.object_id().clone(),
                ));
            }
            return Err(GitStoreError::Backend(error));
        }
    }
    Ok(())
}

#[derive(Debug)]
struct EncodedCommitPayload {
    parents_json: String,
    changed_paths_json: String,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredCommitEvidence {
    subject: String,
    changes: Vec<DerivedPathChange>,
}

fn encode_span_commit_payloads(
    span: &DerivedGitSpan,
) -> Result<Vec<EncodedCommitPayload>, GitStoreError> {
    require_payload_limit(
        "commit count",
        span.commits().len(),
        MAX_GIT_EVIDENCE_COMMITS,
    )?;
    let mut budget = EvidencePayloadBudget::default();
    let mut payloads = Vec::with_capacity(span.commits().len());
    for commit in span.commits() {
        require_payload_limit(
            "commit parent count",
            commit.parents().len(),
            MAX_GIT_COMMIT_PARENTS,
        )?;
        require_payload_limit(
            "commit changed-path count",
            commit.changes().len(),
            MAX_GIT_COMMIT_CHANGED_PATHS,
        )?;
        let parents_json = serde_json::to_string(commit.parents())?;
        let changed_paths_json = serde_json::to_string(&StoredCommitEvidence {
            subject: commit.subject().to_owned(),
            changes: commit.changes().to_vec(),
        })?;
        require_payload_limit(
            "commit parents JSON",
            parents_json.len(),
            MAX_GIT_COMMIT_PARENTS_JSON_BYTES,
        )?;
        require_payload_limit(
            "commit changed paths JSON",
            changed_paths_json.len(),
            MAX_GIT_COMMIT_CHANGED_PATHS_JSON_BYTES,
        )?;
        budget.consume(parents_json.len().saturating_add(changed_paths_json.len()))?;
        payloads.push(EncodedCommitPayload {
            parents_json,
            changed_paths_json,
        });
    }
    Ok(payloads)
}

async fn persist_checkout(
    connection: &Connection,
    request: &GitCheckoutRequest,
    registered: &RegisteredRow,
    basis_id: &GitBasisId,
    basis: &AssignmentGitBasis,
) -> Result<(), GitStoreError> {
    let status_json = serde_json::to_string(basis.preexisting_status())?;
    let authorized_paths_json =
        serde_json::to_string(&basis.authorized_write_set().paths().collect::<Vec<_>>())?;
    let basis_json = serde_json::to_string(basis)?;
    require_payload_limit(
        "assignment basis JSON",
        basis_json.len(),
        MAX_GIT_BASIS_JSON_BYTES,
    )?;
    connection
        .sql_execute(
            "INSERT INTO coordination_git_bases (
                git_basis_id, workspace_id, assignment_id, repository_id, worktree_id,
                head_reference, base_commit, base_tree, status_digest, status_json,
                check_set_digest, authorized_paths_json, basis_json
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                Value::Text(basis_id.to_string()),
                Value::Text(request.workspace_id.to_string()),
                Value::Text(request.assignment_id.to_string()),
                Value::Text(registered.repository_id.to_string()),
                Value::Text(registered.id.to_string()),
                Value::Text(basis.head_reference().as_str().to_owned()),
                Value::Text(basis.base_commit().as_str().to_owned()),
                Value::Text(basis.base_tree().as_str().to_owned()),
                Value::Text(basis.preexisting_status().digest().as_str().to_owned()),
                Value::Text(status_json),
                Value::Text(basis.check_policy_digest().as_str().to_owned()),
                Value::Text(authorized_paths_json),
                Value::Text(basis_json),
            ],
        )
        .await?;
    connection
        .sql_execute(
            "INSERT INTO coordination_assignments (
                assignment_id, workspace_id, target_path, generation, role, action_kind,
                state, context_digest, planning_snapshot_id, git_basis_id, last_sequence
             ) VALUES (?, ?, ?, ?, ?, ?, 'checked_out', ?, ?, ?, 0)",
            vec![
                Value::Text(request.assignment_id.to_string()),
                Value::Text(request.workspace_id.to_string()),
                Value::Text(request.target_path.to_string()),
                Value::Integer(to_i64(request.generation)?),
                Value::Text(role_text(request.role).to_owned()),
                Value::Text(action_text(request.action).to_owned()),
                Value::Text(request.context_digest.as_str().to_owned()),
                Value::Text(request.planning_snapshot_id.to_string()),
                Value::Text(basis_id.to_string()),
            ],
        )
        .await?;
    append_checkpoint(
        connection,
        request.assignment_id.as_str(),
        &request.workspace_id,
        &request.target_path,
        "reservation_acquired",
    )
    .await?;
    append_checkpoint(
        connection,
        request.assignment_id.as_str(),
        &request.workspace_id,
        &request.target_path,
        "basis_checked_out",
    )
    .await?;
    Ok(())
}

struct RegisteredRow {
    id: WorktreeId,
    repository_id: RepositoryId,
    canonical_root: String,
    git_directory: String,
}

async fn read_registered_worktree(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    canonical_root: &str,
) -> Result<Option<RegisteredRow>, GitStoreError> {
    let mut rows = connection
        .sql_query(
            "SELECT worktree_id, repository_id, canonical_root, git_directory
             FROM coordination_git_worktrees
             WHERE workspace_id = ? AND canonical_root = ?
             LIMIT 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(canonical_root.to_owned()),
            ],
        )
        .await?;
    rows.next().await?.map_or(Ok(None), |row| {
        Ok(Some(RegisteredRow {
            id: WorktreeId::parse(row.get::<String>(0)?)
                .map_err(|error| GitStoreError::Corrupt(error.to_string()))?,
            repository_id: RepositoryId::parse(row.get::<String>(1)?)
                .map_err(|error| GitStoreError::Corrupt(error.to_string()))?,
            canonical_root: row.get::<String>(2)?,
            git_directory: row.get::<String>(3)?,
        }))
    })
}

fn validate_registered_observation(
    registered: &RegisteredRow,
    observation: &RepositoryObservation,
) -> Result<(), GitStoreError> {
    if registered.canonical_root != observation.worktree_root().as_str() {
        return Err(GitStoreError::WorktreeIdentityMismatch("root"));
    }
    if registered.git_directory != observation.git_directory().as_str() {
        return Err(GitStoreError::WorktreeIdentityMismatch("Git directory"));
    }
    Ok(())
}

async fn project_repository_id(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
) -> Result<RepositoryId, GitStoreError> {
    let mut rows = connection
        .sql_query(
            "SELECT project_repository.repository_id
             FROM coordination_entity_projection entity
             JOIN coordination_project_repository_projection project_repository
               ON project_repository.project_entity_id = entity.entity_id
             WHERE entity.workspace_id = ? AND entity.canonical_path = ?
             LIMIT 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(project_path.to_string()),
            ],
        )
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or_else(|| GitStoreError::UnknownProject(project_path.clone()))?;
    RepositoryId::parse(row.get::<String>(0)?)
        .map_err(|error| GitStoreError::Corrupt(error.to_string()))
}

async fn validate_or_record_repository(
    connection: &Connection,
    repository_id: &RepositoryId,
    observation: &RepositoryObservation,
) -> Result<(), GitStoreError> {
    let mut rows = connection
        .sql_query(
            "SELECT object_format, common_directory
             FROM coordination_repository_projection WHERE repository_id = ? LIMIT 1",
            vec![Value::Text(repository_id.to_string())],
        )
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or_else(|| GitStoreError::Corrupt("project repository is missing".to_owned()))?;
    let format = row.get::<Option<String>>(0)?;
    let common = row.get::<Option<String>>(1)?;
    if format
        .as_deref()
        .is_some_and(|value| value != observation.object_format())
    {
        return Err(GitStoreError::WorktreeIdentityMismatch("object format"));
    }
    if common
        .as_deref()
        .is_some_and(|value| value != observation.repository_directory().as_str())
    {
        return Err(GitStoreError::WorktreeIdentityMismatch("common directory"));
    }
    connection
        .sql_execute(
            "UPDATE coordination_repository_projection
             SET object_format = ?, common_directory = ?
             WHERE repository_id = ?",
            vec![
                Value::Text(observation.object_format().to_owned()),
                Value::Text(observation.repository_directory().as_str().to_owned()),
                Value::Text(repository_id.to_string()),
            ],
        )
        .await?;
    Ok(())
}

struct StoredBasis {
    workspace_id: WorkspaceId,
    repository_id: RepositoryId,
    basis_id: GitBasisId,
    target_path: HierarchyPath,
    active_assignment: Option<AssignmentId>,
    basis: AssignmentGitBasis,
}

async fn read_assignment_basis(
    connection: &Connection,
    assignment_id: &AssignmentId,
) -> Result<StoredBasis, GitStoreError> {
    let mut rows = connection
        .sql_query(
            "SELECT assignment.workspace_id, basis.repository_id, assignment.git_basis_id,
                    assignment.target_path, worktree.active_assignment_id, basis.basis_json
             FROM coordination_assignments assignment
             JOIN coordination_git_bases basis ON basis.git_basis_id = assignment.git_basis_id
             JOIN coordination_git_worktrees worktree ON worktree.worktree_id = basis.worktree_id
             WHERE assignment.assignment_id = ?
             LIMIT 1",
            vec![Value::Text(assignment_id.to_string())],
        )
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or(GitStoreError::AssignmentNotReserved)?;
    Ok(StoredBasis {
        workspace_id: WorkspaceId::parse(row.get::<String>(0)?)
            .map_err(|error| GitStoreError::Corrupt(error.to_string()))?,
        repository_id: RepositoryId::parse(row.get::<String>(1)?)
            .map_err(|error| GitStoreError::Corrupt(error.to_string()))?,
        basis_id: GitBasisId::parse(row.get::<String>(2)?)
            .map_err(|error| GitStoreError::Corrupt(error.to_string()))?,
        target_path: HierarchyPath::parse(&row.get::<String>(3)?)
            .map_err(|error| GitStoreError::Corrupt(error.to_string()))?,
        active_assignment: row
            .get::<Option<String>>(4)?
            .map(AssignmentId::parse)
            .transpose()
            .map_err(|error| GitStoreError::Corrupt(error.to_string()))?,
        basis: serde_json::from_str(&row.get::<String>(5)?)?,
    })
}

pub(super) async fn authoritative_assignment_repository_basis(
    connection: &Connection,
    assignment_id: &AssignmentId,
) -> Result<RepositoryBasisView, GitStoreError> {
    let mut rows = connection
        .sql_query(
            "SELECT basis.head_reference, basis.base_commit, basis.base_tree,
                    basis.status_digest, basis.status_json, basis.check_set_digest,
                    basis.authorized_paths_json, basis.basis_json,
                    repository.canonical_root, worktree.canonical_root
             FROM coordination_assignments assignment
             JOIN coordination_git_bases basis
               ON basis.git_basis_id = assignment.git_basis_id
              AND basis.assignment_id = assignment.assignment_id
              AND basis.workspace_id = assignment.workspace_id
             JOIN coordination_repository_projection repository
               ON repository.repository_id = basis.repository_id
             JOIN coordination_git_worktrees worktree
               ON worktree.worktree_id = basis.worktree_id
              AND worktree.repository_id = basis.repository_id
              AND worktree.workspace_id = basis.workspace_id
             WHERE assignment.assignment_id = ? LIMIT 2",
            vec![Value::Text(assignment_id.to_string())],
        )
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or(GitStoreError::AssignmentNotReserved)?;
    if rows.next().await?.is_some() {
        return Err(GitStoreError::Corrupt(
            "assignment resolves to more than one persisted Git basis".into(),
        ));
    }
    let basis = serde_json::from_str::<AssignmentGitBasis>(&row.get::<String>(7)?)?;
    let status_json = serde_json::to_string(basis.preexisting_status())?;
    let authorized_paths_json =
        serde_json::to_string(&basis.authorized_write_set().paths().collect::<Vec<_>>())?;
    if row.get::<String>(0)? != basis.head_reference().as_str()
        || row.get::<String>(1)? != basis.base_commit().as_str()
        || row.get::<String>(2)? != basis.base_tree().as_str()
        || row.get::<String>(3)? != basis.preexisting_status().digest().as_str()
        || row.get::<String>(4)? != status_json
        || row.get::<String>(5)? != basis.check_policy_digest().as_str()
        || row.get::<String>(6)? != authorized_paths_json
        || row.get::<String>(8)? != basis.repository_directory().as_str()
        || row.get::<String>(9)? != basis.worktree_root().as_str()
    {
        return Err(GitStoreError::Corrupt(
            "persisted assignment Git basis columns diverge from their authoritative basis".into(),
        ));
    }
    Ok(repository_basis_view(&basis))
}

async fn read_assignment_span(
    connection: &Connection,
    assignment_id: &AssignmentId,
) -> Result<Option<DerivedGitSpan>, GitStoreError> {
    let mut rows = connection
        .sql_query(
            "SELECT git_span_id, head_commit
             FROM coordination_git_spans WHERE assignment_id = ? LIMIT 1",
            vec![Value::Text(assignment_id.to_string())],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    Ok(Some(DerivedGitSpan::from_parts(
        GitObjectId::parse(row.get::<String>(1)?)
            .map_err(|error| GitStoreError::Corrupt(error.to_string()))?,
        read_span_commits(connection, &row.get::<String>(0)?).await?,
    )))
}

async fn read_span_commits(
    connection: &Connection,
    span_id: &str,
) -> Result<Vec<DerivedCommit>, GitStoreError> {
    let mut payload_budget = EvidencePayloadBudget::default();
    read_bounded_span_commits(connection, span_id, &mut payload_budget).await
}

async fn read_bounded_span_commits(
    connection: &Connection,
    span_id: &str,
    payload_budget: &mut EvidencePayloadBudget,
) -> Result<Vec<DerivedCommit>, GitStoreError> {
    inspect_span_commit_payload(connection, span_id, payload_budget).await?;
    let mut rows = connection
        .sql_query(
            "SELECT commit_id, tree_id, parents_json, changed_paths_json
             FROM coordination_git_span_commits
             WHERE git_span_id = ? ORDER BY ordinal LIMIT ?",
            vec![
                Value::Text(span_id.to_owned()),
                Value::Integer(GIT_EVIDENCE_COMMIT_QUERY_LIMIT),
            ],
        )
        .await?;
    let mut commits = Vec::new();
    while let Some(row) = rows.next().await? {
        commits.push(decode_stored_commit(
            row.get::<String>(0)?,
            row.get::<String>(1)?,
            row.get::<String>(2)?,
            row.get::<String>(3)?,
        )?);
    }
    if commits.len() > MAX_GIT_EVIDENCE_COMMITS {
        return Err(GitStoreError::EvidenceLimitExceeded {
            spans: 1,
            commits: commits.len(),
        });
    }
    Ok(commits)
}

async fn inspect_span_commit_payload(
    connection: &Connection,
    span_id: &str,
    payload_budget: &mut EvidencePayloadBudget,
) -> Result<(), GitStoreError> {
    let mut rows = connection
        .sql_query(
            "SELECT COUNT(*),
                    COALESCE(MAX(length(CAST(parents_json AS BLOB))), 0),
                    COALESCE(MAX(length(CAST(changed_paths_json AS BLOB))), 0),
                    COALESCE(SUM(
                        length(CAST(parents_json AS BLOB))
                        + length(CAST(changed_paths_json AS BLOB))
                    ), 0)
             FROM (
                 SELECT parents_json, changed_paths_json
                 FROM coordination_git_span_commits
                 WHERE git_span_id = ?
                 ORDER BY ordinal
                 LIMIT ?
             )",
            vec![
                Value::Text(span_id.to_owned()),
                Value::Integer(GIT_EVIDENCE_COMMIT_QUERY_LIMIT),
            ],
        )
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or_else(|| GitStoreError::Corrupt("commit payload preflight is missing".to_owned()))?;
    let commit_count = nonnegative_usize(row.get::<i64>(0)?, "commit count")?;
    let parent_bytes = nonnegative_usize(row.get::<i64>(1)?, "parent JSON length")?;
    let changed_path_bytes = nonnegative_usize(row.get::<i64>(2)?, "changed-path JSON length")?;
    let total_bytes = nonnegative_usize(row.get::<i64>(3)?, "commit payload length")?;
    require_payload_limit("commit count", commit_count, MAX_GIT_EVIDENCE_COMMITS)?;
    require_payload_limit(
        "commit parents JSON",
        parent_bytes,
        MAX_GIT_COMMIT_PARENTS_JSON_BYTES,
    )?;
    require_payload_limit(
        "commit changed paths JSON",
        changed_path_bytes,
        MAX_GIT_COMMIT_CHANGED_PATHS_JSON_BYTES,
    )?;
    payload_budget.consume(total_bytes)
}

fn decode_stored_commit(
    commit_id: String,
    tree_id: String,
    parents_json: String,
    changed_paths_json: String,
) -> Result<DerivedCommit, GitStoreError> {
    require_payload_limit(
        "commit parents JSON",
        parents_json.len(),
        MAX_GIT_COMMIT_PARENTS_JSON_BYTES,
    )?;
    require_payload_limit(
        "commit changed paths JSON",
        changed_paths_json.len(),
        MAX_GIT_COMMIT_CHANGED_PATHS_JSON_BYTES,
    )?;
    let parents = serde_json::from_str::<Vec<GitObjectId>>(&parents_json)?;
    let evidence =
        serde_json::from_str::<StoredCommitEvidence>(&changed_paths_json).map_err(|_| {
            GitStoreError::Corrupt(
                "captured Git commit evidence lacks a subject or path change kind".into(),
            )
        })?;
    require_payload_limit("commit parent count", parents.len(), MAX_GIT_COMMIT_PARENTS)?;
    require_payload_limit(
        "commit changed-path count",
        evidence.changes.len(),
        MAX_GIT_COMMIT_CHANGED_PATHS,
    )?;
    Ok(DerivedCommit::from_parts(
        GitObjectId::parse(commit_id).map_err(|error| GitStoreError::Corrupt(error.to_string()))?,
        GitObjectId::parse(tree_id).map_err(|error| GitStoreError::Corrupt(error.to_string()))?,
        parents,
        evidence.subject,
        evidence.changes,
    ))
}

fn nonnegative_usize(value: i64, field: &'static str) -> Result<usize, GitStoreError> {
    usize::try_from(value)
        .map_err(|_| GitStoreError::Corrupt(format!("{field} is negative or too large")))
}

fn topology_order(
    mut commits: BTreeMap<GitObjectId, DerivedCommit>,
) -> Result<Vec<DerivedCommit>, GitStoreError> {
    let mut indegree = commits
        .keys()
        .cloned()
        .map(|id| (id, 0_usize))
        .collect::<BTreeMap<_, _>>();
    let mut children = BTreeMap::<GitObjectId, BTreeSet<GitObjectId>>::new();
    for (id, commit) in &commits {
        for parent in commit.parents() {
            if commits.contains_key(parent) {
                *indegree
                    .get_mut(id)
                    .ok_or_else(|| GitStoreError::Corrupt("missing topology node".to_owned()))? +=
                    1;
                children
                    .entry(parent.clone())
                    .or_default()
                    .insert(id.clone());
            }
        }
    }
    let mut ready = indegree
        .iter()
        .filter_map(|(id, degree)| (*degree == 0).then_some(id.clone()))
        .collect::<BTreeSet<_>>();
    let mut ordered = Vec::with_capacity(commits.len());
    while let Some(id) = ready.pop_first() {
        let commit = commits
            .remove(&id)
            .ok_or_else(|| GitStoreError::Corrupt("topology node disappeared".to_owned()))?;
        ordered.push(commit);
        if let Some(next) = children.get(&id) {
            for child in next {
                let degree = indegree.get_mut(child).ok_or_else(|| {
                    GitStoreError::Corrupt("missing child topology node".to_owned())
                })?;
                *degree = degree
                    .checked_sub(1)
                    .ok_or_else(|| GitStoreError::Corrupt("negative topology degree".to_owned()))?;
                if *degree == 0 {
                    ready.insert(child.clone());
                }
            }
        }
    }
    if !commits.is_empty() {
        return Err(GitStoreError::Corrupt(
            "stored Git commit topology contains a cycle".to_owned(),
        ));
    }
    Ok(ordered)
}

const fn role_text(role: CoordinationRole) -> &'static str {
    match role {
        CoordinationRole::Coordinator => "coordinator",
        CoordinationRole::Worker => "worker",
        CoordinationRole::Reviewer => "reviewer",
    }
}

const fn action_text(action: ActionKind) -> &'static str {
    match action {
        ActionKind::Author => "author",
        ActionKind::Implement => "implement",
        ActionKind::Review => "review",
        ActionKind::Verify => "verify",
        ActionKind::Generate => "generate",
        ActionKind::Publish => "publish",
    }
}

fn is_unique_violation(error: &TursoError) -> bool {
    let rendered = error.to_string().to_ascii_lowercase();
    rendered.contains("unique") || rendered.contains("constraint")
}

fn to_i64(value: u64) -> Result<i64, GitStoreError> {
    i64::try_from(value)
        .map_err(|_| GitStoreError::Corrupt("value exceeds SQLite integer range".to_owned()))
}

#[cfg(test)]
mod evidence_bound_tests {
    use super::*;

    fn object_id(character: char) -> GitObjectId {
        GitObjectId::parse(character.to_string().repeat(40)).expect("valid Git object ID")
    }

    fn changed_paths(count: usize) -> Vec<RepositoryRelativePath> {
        (0..count)
            .map(|index| {
                RepositoryRelativePath::normalize(format!("src/path-{index}.rs"))
                    .expect("valid repository-relative path")
            })
            .collect()
    }

    #[test]
    fn capture_rejects_commit_with_too_many_changed_paths() {
        let commit = DerivedCommit::from_parts(
            object_id('a'),
            object_id('b'),
            Vec::new(),
            "subject".into(),
            changed_paths(MAX_GIT_COMMIT_CHANGED_PATHS + 1)
                .into_iter()
                .map(|path| DerivedPathChange::new(GitPathChangeKind::Modified, path))
                .collect(),
        );
        let span = DerivedGitSpan::from_parts(object_id('a'), vec![commit]);

        let error = encode_span_commit_payloads(&span).expect_err("changed paths must be bounded");

        assert!(
            matches!(
                error,
                GitStoreError::EvidencePayloadLimitExceeded {
                    component: "commit changed-path count",
                    observed,
                    limit: MAX_GIT_COMMIT_CHANGED_PATHS,
                } if observed == MAX_GIT_COMMIT_CHANGED_PATHS + 1
            ),
            "capture should reject an oversized changed-path collection"
        );
    }

    #[test]
    fn stored_payload_byte_limit_is_checked_before_json_decode() {
        let error = decode_stored_commit(
            "a".repeat(40),
            "b".repeat(40),
            "x".repeat(MAX_GIT_COMMIT_PARENTS_JSON_BYTES + 1),
            "[]".to_owned(),
        )
        .expect_err("oversized parent JSON must fail before decoding");

        assert!(
            matches!(
                error,
                GitStoreError::EvidencePayloadLimitExceeded {
                    component: "commit parents JSON",
                    observed,
                    limit: MAX_GIT_COMMIT_PARENTS_JSON_BYTES,
                } if observed == MAX_GIT_COMMIT_PARENTS_JSON_BYTES + 1
            ),
            "byte preflight should win over malformed JSON"
        );
    }

    #[test]
    fn stored_payload_rejects_decoded_changed_path_overflow() {
        let paths_json = serde_json::to_string(&StoredCommitEvidence {
            subject: "subject".into(),
            changes: changed_paths(MAX_GIT_COMMIT_CHANGED_PATHS + 1)
                .into_iter()
                .map(|path| DerivedPathChange::new(GitPathChangeKind::Modified, path))
                .collect(),
        })
        .expect("changed paths serialize");
        let error =
            decode_stored_commit("a".repeat(40), "b".repeat(40), "[]".to_owned(), paths_json)
                .expect_err("decoded changed paths must be bounded");

        assert!(
            matches!(
                error,
                GitStoreError::EvidencePayloadLimitExceeded {
                    component: "commit changed-path count",
                    observed,
                    limit: MAX_GIT_COMMIT_CHANGED_PATHS,
                } if observed == MAX_GIT_COMMIT_CHANGED_PATHS + 1
            ),
            "read should reject an oversized changed-path collection"
        );
    }

    #[test]
    fn aggregate_input_budget_rejects_cumulative_payloads() {
        let mut budget = EvidencePayloadBudget::default();
        budget
            .consume(MAX_GIT_EVIDENCE_INPUT_JSON_BYTES)
            .expect("exact aggregate limit is valid");

        let error = budget
            .consume(1)
            .expect_err("aggregate payload beyond the limit must fail");

        assert!(
            matches!(
                error,
                GitStoreError::EvidencePayloadLimitExceeded {
                    component: "aggregate input JSON",
                    observed,
                    limit: MAX_GIT_EVIDENCE_INPUT_JSON_BYTES,
                } if observed == MAX_GIT_EVIDENCE_INPUT_JSON_BYTES + 1
            ),
            "aggregate payload should fail at its first excess byte"
        );
    }

    #[test]
    fn serialized_evidence_output_is_written_through_a_hard_limit() {
        let oversized_path = "x".repeat(MAX_GIT_EVIDENCE_OUTPUT_JSON_BYTES);
        let view = GitEvidenceView {
            path: "P01".to_owned(),
            direct: GitEvidenceSetView {
                aggregation: GitEvidenceAggregation::Direct,
                spans: Vec::new(),
                commits: vec![GitCommitView {
                    commit_id: "a".repeat(40),
                    tree_id: "b".repeat(40),
                    parents: Vec::new(),
                    subject: "subject".into(),
                    changes: vec![GitPathChangeView {
                        kind: GitPathChangeKind::Modified,
                        path: oversized_path,
                    }],
                }],
            },
            recursive: GitEvidenceSetView {
                aggregation: GitEvidenceAggregation::Recursive,
                spans: Vec::new(),
                commits: Vec::new(),
            },
        };

        let error =
            require_evidence_output_bound(&view).expect_err("oversized output must fail closed");

        assert!(
            matches!(
                error,
                GitStoreError::EvidencePayloadLimitExceeded {
                    component: "serialized output JSON",
                    limit: MAX_GIT_EVIDENCE_OUTPUT_JSON_BYTES,
                    ..
                }
            ),
            "serialized output should be bounded without allocating a second copy"
        );
    }

    #[tokio::test]
    async fn fresh_schema_enforces_basis_payload_bytes() {
        let store = CoordinationStore::open_memory_isolated()
            .await
            .expect("in-memory store opens");
        let connection = store.database.connect().expect("database connects");
        let oversized_unicode = "\u{00e9}".repeat(MAX_GIT_BASIS_JSON_BYTES / 2 + 1);

        let result = connection
            .sql_execute(
                "INSERT INTO coordination_git_bases (
                    git_basis_id, workspace_id, assignment_id, repository_id, worktree_id,
                    head_reference, base_commit, base_tree, status_digest, status_json,
                    check_set_digest, authorized_paths_json, basis_json
                 ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                vec![
                    Value::Text("basis".to_owned()),
                    Value::Text("workspace".to_owned()),
                    Value::Text("assignment".to_owned()),
                    Value::Text("repository".to_owned()),
                    Value::Text("worktree".to_owned()),
                    Value::Text("refs/heads/main".to_owned()),
                    Value::Text("a".repeat(40)),
                    Value::Text("b".repeat(40)),
                    Value::Text("digest".to_owned()),
                    Value::Text("{}".to_owned()),
                    Value::Text("checks".to_owned()),
                    Value::Text("[]".to_owned()),
                    Value::Text(oversized_unicode),
                ],
            )
            .await;

        assert!(
            result.is_err(),
            "fresh schema should enforce UTF-8 payload limits in bytes"
        );
    }
}
