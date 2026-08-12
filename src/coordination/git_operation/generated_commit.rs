use std::{
    ffi::{OsStr, OsString},
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use gix::bstr::ByteSlice;

use super::{
    GIT_LOCAL_MUTATION_DEADLINE, GIT_STREAM_LIMIT, GitOperationError, StoredGeneratedOperation,
    io_error, validate_candidate_tree, validate_operation_identity,
};
use crate::coordination::{
    domain::{GitObjectId, RepositoryRelativePath},
    git_span::{AssignmentGitBasis, GitPathChangeKind},
    process::{ProcessOutcome, ProcessOutput, ProcessRequest, TimeoutCleanup, execute},
    renderer::GeneratedProjectCandidate,
    role::{GenerationDriftFact, GenerationDriftKind},
};

use super::GeneratedMutationCleanupDisposition;

#[derive(Debug)]
pub(super) enum GeneratedCommitDisposition {
    Committed(GitObjectId),
    Ambiguous {
        observed_head: Option<GitObjectId>,
        candidate_path: PathBuf,
        backup_path: PathBuf,
        reason: String,
    },
    UnprovenMutation {
        cleanup_disposition: GeneratedMutationCleanupDisposition,
        observed_head: Option<GitObjectId>,
        candidate_path: PathBuf,
        backup_path: PathBuf,
        reason: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GeneratedHeadDecision {
    ApplyAtExpectedHead,
    RecoverCandidateTree,
}

impl GeneratedHeadDecision {
    pub(super) const fn select(at_expected_head: bool) -> Self {
        match at_expected_head {
            true => Self::ApplyAtExpectedHead,
            false => Self::RecoverCandidateTree,
        }
    }
}

#[derive(Debug)]
enum GeneratedExecutionDisposition {
    SpawnFailure(std::io::Error),
    Success(ProcessOutput),
    NonZeroExit {
        status: std::process::ExitStatus,
        output: ProcessOutput,
    },
    WaitFailure {
        error: std::io::Error,
        output: ProcessOutput,
    },
    OutputFailure(ProcessOutput),
    CompletedTimeoutCleanup(ProcessOutput),
    IncompleteCleanup(Option<ProcessOutput>),
    ExecutorOwnerLost,
}

impl GeneratedExecutionDisposition {
    fn from_process_outcome(outcome: ProcessOutcome) -> Self {
        match outcome {
            ProcessOutcome::Success { output, .. } => Self::Success(output),
            ProcessOutcome::NonZeroExit { status, output, .. } => {
                Self::NonZeroExit { status, output }
            }
            ProcessOutcome::SpawnFailure { error, .. } => Self::SpawnFailure(error),
            ProcessOutcome::WaitFailure { error, output, .. } => {
                Self::WaitFailure { error, output }
            }
            ProcessOutcome::OutputFailure { output, .. } => Self::OutputFailure(output),
            ProcessOutcome::TimedOut {
                cleanup: TimeoutCleanup::Complete(_),
                output,
                ..
            } => Self::CompletedTimeoutCleanup(output),
            ProcessOutcome::TimedOut {
                cleanup: TimeoutCleanup::Incomplete(_),
                output,
                ..
            } => Self::IncompleteCleanup(Some(output)),
            ProcessOutcome::ExecutorOwnerLost => Self::ExecutorOwnerLost,
        }
    }

    fn into_result(
        self,
        worktree: &Path,
        deadline: Duration,
        label: &'static str,
    ) -> Result<ProcessOutput, GitOperationError> {
        match self {
            Self::Success(output) => Ok(output),
            Self::NonZeroExit { status, output } => Err(GitOperationError::GitFailed(format!(
                "{label} exited with {status}; {}",
                git_output_diagnostic(&output)
            ))),
            Self::SpawnFailure(error) => Err(io_error(worktree, error)),
            Self::WaitFailure { error, output } => Err(GitOperationError::GitFailed(format!(
                "{label} wait failed: {error}; {}",
                git_output_diagnostic(&output)
            ))),
            Self::OutputFailure(output) => Err(GitOperationError::GitFailed(format!(
                "{label} output capture failed; {}",
                git_output_diagnostic(&output)
            ))),
            Self::CompletedTimeoutCleanup(output) => Err(GitOperationError::GitFailed(format!(
                "{label} timed out after {deadline:?} with complete cleanup; {}",
                git_output_diagnostic(&output)
            ))),
            Self::IncompleteCleanup(output) => Err(GitOperationError::GitFailed(format!(
                "{label} timed out after {deadline:?} with incomplete cleanup; {}",
                output.as_ref().map_or_else(
                    || "[stdout complete]  [stderr complete] ".to_owned(),
                    git_output_diagnostic,
                )
            ))),
            Self::ExecutorOwnerLost => Err(GitOperationError::GitFailed(
                "generated Git executor owner lost; cleanup is unproven".to_owned(),
            )),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum GeneratedCommitExecution {
    Execute,
    #[cfg(test)]
    InjectSpawnFailure,
    #[cfg(test)]
    InjectIncompleteCleanup,
    #[cfg(test)]
    InjectOwnerLoss,
}

async fn execute_generated_command(
    request: ProcessRequest,
    execution: GeneratedCommitExecution,
) -> GeneratedExecutionDisposition {
    match execution {
        GeneratedCommitExecution::Execute => {
            GeneratedExecutionDisposition::from_process_outcome(execute(request).await)
        }
        #[cfg(test)]
        GeneratedCommitExecution::InjectSpawnFailure => {
            GeneratedExecutionDisposition::SpawnFailure(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "injected generated Git spawn failure",
            ))
        }
        #[cfg(test)]
        GeneratedCommitExecution::InjectIncompleteCleanup => {
            GeneratedExecutionDisposition::IncompleteCleanup(None)
        }
        #[cfg(test)]
        GeneratedCommitExecution::InjectOwnerLoss => {
            GeneratedExecutionDisposition::ExecutorOwnerLost
        }
    }
}

pub(super) async fn apply_and_commit(
    operation: &StoredGeneratedOperation,
    basis: &AssignmentGitBasis,
    commit_execution: GeneratedCommitExecution,
) -> Result<GeneratedCommitDisposition, GitOperationError> {
    let operation_clone = operation.clone();
    let swap = tokio::task::spawn_blocking(move || prepare_candidate_swap(&operation_clone))
        .await
        .map_err(GitOperationError::Join)??;
    let commit_attempt = canonical_generated_commit(operation, commit_execution).await;
    let attempt = match commit_attempt {
        Ok(attempt) => attempt,
        Err(error) => {
            tokio::task::spawn_blocking(move || swap.restore())
                .await
                .map_err(GitOperationError::Join)??;
            return Err(error);
        }
    };
    let command_disposition = match attempt.disposition {
        GeneratedExecutionDisposition::IncompleteCleanup(output) => {
            let observed_head = super::inspect_worktree(&operation.worktree_root)
                .await
                .ok()
                .map(|observation| observation.head_commit().clone());
            let reason = format!(
                "generated Git commit timed out after {GIT_LOCAL_MUTATION_DEADLINE:?} with incomplete cleanup; {}",
                output.as_ref().map_or_else(
                    || "[stdout complete]  [stderr complete] ".to_owned(),
                    git_output_diagnostic,
                )
            );
            return Ok(swap.preserve_unproven_mutation(
                GeneratedMutationCleanupDisposition::IncompleteCleanup,
                observed_head,
                reason,
            ));
        }
        GeneratedExecutionDisposition::ExecutorOwnerLost => {
            let observed_head = super::inspect_worktree(&operation.worktree_root)
                .await
                .ok()
                .map(|observation| observation.head_commit().clone());
            return Ok(swap.preserve_unproven_mutation(
                GeneratedMutationCleanupDisposition::ExecutorOwnerLost,
                observed_head,
                "generated Git executor owner lost; cleanup is unproven".to_owned(),
            ));
        }
        disposition => disposition,
    };
    let observation = match super::inspect_worktree(&operation.worktree_root).await {
        Ok(observation) => observation,
        Err(error) => {
            return Ok(swap.preserve_ambiguity(
                None,
                format!("HEAD inspection failed after the commit command: {error}"),
            ));
        }
    };
    if observation.head_commit() == &operation.expected_head {
        let command_diagnostic = match command_disposition.into_result(
            &operation.worktree_root,
            GIT_LOCAL_MUTATION_DEADLINE,
            "generated Git commit",
        ) {
            Err(error) => error.to_string(),
            Ok(_) => "generated Git commit reported success".to_owned(),
        };
        tokio::task::spawn_blocking(move || swap.restore())
            .await
            .map_err(GitOperationError::Join)??;
        return Err(GitOperationError::GitFailed(format!(
            "{command_diagnostic} without advancing HEAD"
        )));
    }
    match exact_generated_candidate_at_head(operation, basis, &observation).await {
        Ok(()) => {}
        Err(ExactGeneratedCandidateError::StaleGenerationBasis) => {
            return Ok(swap.preserve_ambiguity(
                Some(observation.head_commit().clone()),
                "persisted ordered drift facts changed during generated commit".to_owned(),
            ));
        }
        Err(ExactGeneratedCandidateError::Ambiguous(reason)) => {
            return Ok(swap.preserve_ambiguity(Some(observation.head_commit().clone()), reason));
        }
    }
    let commit = observation.head_commit().clone();
    tokio::task::spawn_blocking(move || swap.finish())
        .await
        .map_err(GitOperationError::Join)??;
    Ok(GeneratedCommitDisposition::Committed(commit))
}

fn prepare_candidate_swap(
    operation: &StoredGeneratedOperation,
) -> Result<PreparedTreeSwap, GitOperationError> {
    super::validate_prepared_operation(operation)?;
    validate_current_drift_basis(operation)?;
    let (target, backup) = generated_swap_paths(operation)?;
    let parent = target.parent().ok_or(GitOperationError::InvalidCandidate(
        "project folder has no parent",
    ))?;
    super::ensure_directory_chain(&operation.worktree_root, parent)?;
    let staging = parent.join(format!(".surgeist-stage-{}", operation.id));
    super::ensure_absent(&staging)?;
    super::ensure_absent(&backup)?;
    fs::create_dir(&staging).map_err(|source| io_error(&staging, source))?;
    if let Err(error) = super::write_staging_tree(operation, &staging) {
        let _ = fs::remove_dir_all(&staging);
        return Err(error);
    }
    let had_target = match fs::symlink_metadata(&target) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() {
                let _ = fs::remove_dir_all(&staging);
                return Err(GitOperationError::Symlink(target));
            }
            super::validate_no_links(&target)?;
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
    Ok(PreparedTreeSwap {
        target,
        backup,
        had_target,
    })
}

pub(super) fn validate_current_drift_basis(
    operation: &StoredGeneratedOperation,
) -> Result<(), GitOperationError> {
    let candidate = GeneratedProjectCandidate::new(
        operation.project_path.clone(),
        operation.project_folder.as_str().to_owned(),
        operation.snapshot_digest.clone(),
        operation
            .files
            .iter()
            .map(|file| (file.path.as_str().to_owned(), file.bytes.clone()))
            .collect(),
    )
    .map_err(|_| {
        GitOperationError::InvalidCandidate("persisted candidate cannot be reconstructed")
    })?;
    if candidate.digest() != &operation.metadata.candidate_digest {
        return Err(GitOperationError::InvalidCandidate(
            "persisted candidate digest changed",
        ));
    }
    let target = operation
        .worktree_root
        .join(operation.project_folder.as_str());
    let preview = candidate.preview_drift(Some(&target))?;
    if let Some(unexpected) = preview.unexpected().first() {
        return Err(GitOperationError::UnexpectedGeneratedDrift(
            unexpected.path().to_owned(),
        ));
    }
    let Some(persisted_drift) = operation.metadata.drift.as_ref() else {
        return Err(GitOperationError::StaleGenerationBasis);
    };
    let observed_basis = candidate.generation_preview_from_drift(&preview);
    if observed_basis.basis().snapshot_digest != operation.snapshot_digest.as_str()
        || observed_basis.basis().candidate_digest != operation.metadata.candidate_digest.as_str()
        || observed_basis.basis().drift_digest != operation.metadata.prior_drift_digest.as_str()
        || observed_basis.drift() != persisted_drift
    {
        return Err(GitOperationError::StaleGenerationBasis);
    }
    Ok(())
}

pub(super) fn generated_swap_paths(
    operation: &StoredGeneratedOperation,
) -> Result<(PathBuf, PathBuf), GitOperationError> {
    let target = operation
        .worktree_root
        .join(operation.project_folder.as_str());
    let parent = target.parent().ok_or(GitOperationError::InvalidCandidate(
        "project folder has no parent",
    ))?;
    let backup = parent.join(format!(".surgeist-backup-{}", operation.id));
    Ok((target, backup))
}

struct PreparedTreeSwap {
    target: PathBuf,
    backup: PathBuf,
    had_target: bool,
}

impl PreparedTreeSwap {
    fn finish(self) -> Result<(), GitOperationError> {
        if self.had_target {
            fs::remove_dir_all(&self.backup).map_err(|source| io_error(&self.backup, source))?;
        }
        Ok(())
    }

    fn restore(self) -> Result<(), GitOperationError> {
        super::validate_no_links(&self.target)?;
        fs::remove_dir_all(&self.target).map_err(|source| io_error(&self.target, source))?;
        if self.had_target {
            fs::rename(&self.backup, &self.target)
                .map_err(|source| io_error(&self.backup, source))?;
        }
        Ok(())
    }

    fn preserve_ambiguity(
        self,
        observed_head: Option<GitObjectId>,
        reason: String,
    ) -> GeneratedCommitDisposition {
        GeneratedCommitDisposition::Ambiguous {
            observed_head,
            candidate_path: self.target,
            backup_path: self.backup,
            reason,
        }
    }

    fn preserve_unproven_mutation(
        self,
        cleanup_disposition: GeneratedMutationCleanupDisposition,
        observed_head: Option<GitObjectId>,
        reason: String,
    ) -> GeneratedCommitDisposition {
        GeneratedCommitDisposition::UnprovenMutation {
            cleanup_disposition,
            observed_head,
            candidate_path: self.target,
            backup_path: self.backup,
            reason,
        }
    }
}

pub(super) enum ExactGeneratedCandidateError {
    StaleGenerationBasis,
    Ambiguous(String),
}

impl From<String> for ExactGeneratedCandidateError {
    fn from(reason: String) -> Self {
        Self::Ambiguous(reason)
    }
}

pub(super) async fn exact_generated_candidate_at_head(
    operation: &StoredGeneratedOperation,
    basis: &AssignmentGitBasis,
    observation: &super::super::git_adapter::RepositoryObservation,
) -> Result<(), ExactGeneratedCandidateError> {
    let persisted_drift = operation
        .metadata
        .drift
        .as_ref()
        .ok_or(ExactGeneratedCandidateError::StaleGenerationBasis)?;
    validate_operation_identity(operation, basis, observation)
        .map_err(|error| error.to_string())?;

    let operation_clone = operation.clone();
    tokio::task::spawn_blocking(move || validate_candidate_tree(&operation_clone))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())?;

    let candidate_tree = persisted_generated_candidate_tree(operation)
        .await
        .map_err(|error| error.to_string())?;
    if observation.head_tree() != &candidate_tree {
        return Err(format!(
            "observed tree '{}' does not match persisted candidate tree '{}'",
            observation.head_tree().as_str(),
            candidate_tree.as_str()
        )
        .into());
    }

    let worktree_root = operation.worktree_root.clone();
    let observed_head = observation.head_commit().clone();
    let expected_parent = operation.expected_head.clone();
    let expected_tree = candidate_tree.clone();
    let expected_message = operation.metadata.commit_message.clone();
    tokio::task::spawn_blocking(move || {
        validate_generated_commit_object(
            &worktree_root,
            &observed_head,
            &expected_parent,
            &expected_tree,
            &expected_message,
        )
    })
    .await
    .map_err(|error| error.to_string())??;

    let (_, backup_path) = generated_swap_paths(operation).map_err(|error| error.to_string())?;
    let backup_path = backup_path
        .strip_prefix(&operation.worktree_root)
        .map_err(|_| "generated backup path escaped the worktree".to_owned())?;
    let backup_path = RepositoryRelativePath::normalize(
        backup_path
            .to_str()
            .ok_or_else(|| "generated backup path is not UTF-8".to_owned())?
            .to_owned(),
    )
    .map_err(|error| error.to_string())?;
    let stable = super::derive_generated_recovery_span(basis.clone(), backup_path)
        .await
        .map_err(|error| error.to_string())?;
    if &stable.final_observation != observation {
        return Err(
            "repository ref, HEAD, tree, status, or worktree changed during generated span derivation"
                .to_owned()
                .into(),
        );
    }
    let [derived_commit] = stable.span.commits() else {
        return Err(format!(
            "generated recovery requires exactly one commit, observed {}",
            stable.span.commits().len()
        )
        .into());
    };
    if stable.span.head() != observation.head_commit()
        || derived_commit.object_id() != observation.head_commit()
        || derived_commit.parents() != [operation.expected_head.clone()]
        || derived_commit.tree_id() != &candidate_tree
    {
        return Err(
            "derived generated span does not match the exact candidate commit"
                .to_owned()
                .into(),
        );
    }
    let recovered_drift = derived_commit
        .changes()
        .iter()
        .map(|change| {
            let kind = match change.kind() {
                GitPathChangeKind::Added => GenerationDriftKind::Added,
                GitPathChangeKind::Modified => GenerationDriftKind::Modified,
                GitPathChangeKind::Deleted => GenerationDriftKind::Deleted,
                GitPathChangeKind::TypeChanged => {
                    return Err(ExactGeneratedCandidateError::StaleGenerationBasis);
                }
            };
            Ok(GenerationDriftFact {
                kind,
                path: change.path().as_str().to_owned(),
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    if &recovered_drift != persisted_drift {
        return Err(ExactGeneratedCandidateError::StaleGenerationBasis);
    }

    Ok(())
}

fn validate_generated_commit_object(
    worktree_root: &Path,
    observed_head: &GitObjectId,
    expected_parent: &GitObjectId,
    expected_tree: &GitObjectId,
    expected_message: &str,
) -> Result<(), String> {
    let repository = gix::open_opts(
        worktree_root,
        gix::open::Options::isolated()
            .strict_config(true)
            .bail_if_untrusted(true),
    )
    .map_err(|error| error.to_string())?;
    let object_id = gix::ObjectId::from_hex(observed_head.as_str().as_bytes())
        .map_err(|error| error.to_string())?;
    let commit = repository
        .find_commit(object_id)
        .map_err(|error| error.to_string())?;
    let tree = commit.tree_id().map_err(|error| error.to_string())?;
    if tree.to_string() != expected_tree.as_str() {
        return Err(format!(
            "commit tree '{}' does not match candidate tree '{}'",
            tree,
            expected_tree.as_str()
        ));
    }
    let parents = commit
        .parent_ids()
        .map(|parent| parent.to_string())
        .collect::<Vec<_>>();
    if parents.as_slice() != [expected_parent.as_str()] {
        return Err(format!(
            "commit parents {parents:?} do not match expected parent '{}'",
            expected_parent.as_str()
        ));
    }
    let mut canonical_message = expected_message.as_bytes().to_vec();
    canonical_message.push(b'\n');
    let observed_message = commit.message_raw().map_err(|error| error.to_string())?;
    if observed_message.as_bytes() != canonical_message {
        return Err("commit message does not match the canonical generated message".to_owned());
    }
    Ok(())
}

async fn canonical_generated_commit(
    operation: &StoredGeneratedOperation,
    execution: GeneratedCommitExecution,
) -> Result<GeneratedCommitAttempt, GitOperationError> {
    let message = &operation.metadata.commit_message;
    if !message.starts_with("chore(plans): generate P") || message.contains(['\n', '\0']) {
        return Err(GitOperationError::InvalidCandidate(
            "commit message is not a fixed generated-plans message",
        ));
    }
    let candidate = write_generated_candidate_tree(
        &operation.worktree_root,
        &operation.git_directory,
        &operation.project_folder,
        &operation.expected_head,
        &operation.id,
    )
    .await?;
    let request = generated_git_request(
        &operation.worktree_root,
        vec!["commit".into(), "-m".into(), message.into()],
        vec![(
            OsString::from("GIT_INDEX_FILE"),
            candidate.index.path().as_os_str().to_owned(),
        )],
        GIT_LOCAL_MUTATION_DEADLINE,
        "generated Git commit",
    );
    let disposition = execute_generated_command(request, execution).await;
    Ok(GeneratedCommitAttempt { disposition })
}

async fn persisted_generated_candidate_tree(
    operation: &StoredGeneratedOperation,
) -> Result<GitObjectId, GitOperationError> {
    Ok(write_generated_candidate_tree(
        &operation.worktree_root,
        &operation.git_directory,
        &operation.project_folder,
        &operation.expected_head,
        &operation.id,
    )
    .await?
    .object_id)
}

fn generated_index_path(
    git_directory: &Path,
    operation_id: &crate::coordination::domain::GitOperationId,
) -> PathBuf {
    git_directory.join(format!("surgeist-index-{}", operation_id.as_str()))
}

async fn write_generated_candidate_tree(
    worktree: &Path,
    git_directory: &Path,
    project_folder: &RepositoryRelativePath,
    expected_head: &GitObjectId,
    operation_id: &crate::coordination::domain::GitOperationId,
) -> Result<GeneratedCandidateTree, GitOperationError> {
    let index_path = generated_index_path(git_directory, operation_id);
    let temporary_index = TemporaryIndex::create(index_path)?;
    run_indexed_git(
        worktree,
        temporary_index.path(),
        [OsStr::new("read-tree"), OsStr::new(expected_head.as_str())],
    )
    .await?;
    run_indexed_git(
        worktree,
        temporary_index.path(),
        [
            OsStr::new("add"),
            OsStr::new("-A"),
            OsStr::new("--"),
            OsStr::new(project_folder.as_str()),
        ],
    )
    .await?;
    let tree_output = run_generated_git(
        worktree,
        vec!["write-tree".into()],
        vec![(
            OsString::from("GIT_INDEX_FILE"),
            temporary_index.path().as_os_str().to_owned(),
        )],
        GIT_LOCAL_MUTATION_DEADLINE,
        "generated candidate tree inspection",
    )
    .await?;
    let object_id = GitObjectId::parse(
        String::from_utf8_lossy(tree_output.stdout().bytes())
            .trim()
            .to_owned(),
    )
    .map_err(GitOperationError::Model)?;
    Ok(GeneratedCandidateTree {
        object_id,
        index: temporary_index,
    })
}

struct GeneratedCandidateTree {
    object_id: GitObjectId,
    index: TemporaryIndex,
}

struct TemporaryIndex {
    path: PathBuf,
}

impl TemporaryIndex {
    fn create(path: PathBuf) -> Result<Self, GitOperationError> {
        super::ensure_absent(&path)?;
        let lock_path = path.with_extension("lock");
        super::ensure_absent(&lock_path)?;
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

struct GeneratedCommitAttempt {
    disposition: GeneratedExecutionDisposition,
}

pub(super) async fn align_generated_path_in_index(
    operation: &StoredGeneratedOperation,
    commit: &GitObjectId,
) -> Result<(), GitOperationError> {
    run_generated_git(
        &operation.worktree_root,
        vec![
            "reset".into(),
            "--quiet".into(),
            commit.as_str().into(),
            "--".into(),
            operation.project_folder.as_str().into(),
        ],
        Vec::new(),
        GIT_LOCAL_MUTATION_DEADLINE,
        "generated index alignment",
    )
    .await?;
    Ok(())
}

pub(super) async fn run_indexed_git<'a>(
    worktree: &Path,
    index: &Path,
    args: impl IntoIterator<Item = &'a OsStr>,
) -> Result<(), GitOperationError> {
    run_generated_git(
        worktree,
        args.into_iter().map(OsStr::to_owned).collect(),
        vec![(
            OsString::from("GIT_INDEX_FILE"),
            index.as_os_str().to_owned(),
        )],
        GIT_LOCAL_MUTATION_DEADLINE,
        "generated temporary-index mutation",
    )
    .await?;
    Ok(())
}

pub(super) async fn run_generated_git(
    worktree: &Path,
    arguments: Vec<OsString>,
    environment: Vec<(OsString, OsString)>,
    deadline: Duration,
    label: &'static str,
) -> Result<ProcessOutput, GitOperationError> {
    let request = generated_git_request(worktree, arguments, environment, deadline, label);
    execute_generated_command(request, GeneratedCommitExecution::Execute)
        .await
        .into_result(worktree, deadline, label)
}

fn generated_git_request(
    worktree: &Path,
    arguments: Vec<OsString>,
    mut environment: Vec<(OsString, OsString)>,
    deadline: Duration,
    label: &'static str,
) -> ProcessRequest {
    environment.push((OsString::from("GIT_CONFIG_NOSYSTEM"), OsString::from("1")));
    ProcessRequest::new(
        OsString::from("git"),
        arguments,
        worktree.to_path_buf(),
        deadline,
        GIT_STREAM_LIMIT,
        GIT_STREAM_LIMIT,
        label.to_owned(),
    )
    .with_environment(environment)
}

fn git_output_diagnostic(output: &ProcessOutput) -> String {
    let stdout_state = if output.stdout().truncated() {
        "stdout truncated"
    } else {
        "stdout complete"
    };
    let stderr_state = if output.stderr().truncated() {
        "stderr truncated"
    } else {
        "stderr complete"
    };
    format!(
        "[{stdout_state}] {} [{stderr_state}] {}",
        String::from_utf8_lossy(output.stdout().bytes()),
        String::from_utf8_lossy(output.stderr().bytes())
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unused_request() -> ProcessRequest {
        generated_git_request(
            Path::new("/unused-generated-worktree"),
            vec!["unused".into()],
            Vec::new(),
            Duration::from_secs(1),
            "unused generated Git command",
        )
    }

    #[tokio::test]
    async fn incomplete_cleanup_and_owner_loss_remain_typed() {
        let incomplete = execute_generated_command(
            unused_request(),
            GeneratedCommitExecution::InjectIncompleteCleanup,
        )
        .await;
        let owner_loss =
            execute_generated_command(unused_request(), GeneratedCommitExecution::InjectOwnerLoss)
                .await;

        assert!(matches!(
            incomplete,
            GeneratedExecutionDisposition::IncompleteCleanup(_)
        ));
        assert!(matches!(
            owner_loss,
            GeneratedExecutionDisposition::ExecutorOwnerLost
        ));
    }

    #[test]
    fn executor_owner_loss_uses_bounded_c02_failure_mapping() {
        let error = GeneratedExecutionDisposition::ExecutorOwnerLost
            .into_result(
                Path::new("/unused-owner-loss-worktree"),
                Duration::from_secs(1),
                "unused generated Git label",
            )
            .expect_err("owner loss must fail generated Git");

        let GitOperationError::GitFailed(diagnostic) = error else {
            panic!("owner loss used the wrong generated Git boundary: {error:?}");
        };
        assert_eq!(
            diagnostic,
            "generated Git executor owner lost; cleanup is unproven"
        );
    }
}
