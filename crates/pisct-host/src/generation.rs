//! One bounded derived-file operation, not a general repository executor.

use pisct_core::{
    CoreError, CoreReader, GenerationSnapshotLimit, GenerationSnapshotQuery, ProjectEpoch,
    ProjectKey, ProjectRevision, RepositoryBlockingOwner, RepositoryKey, RepositoryName,
    RepositoryRevision,
};
use pisct_generation::{GenerationError, GenerationLimits};
use serde::{Deserialize, Serialize};

use crate::generation_writer::{WriteError, WriteOutcome, write_generated};

/// The project supplies the workspace; a logical name selects its attached repository.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GenerationRequest {
    /// Workspace-qualified project whose accepted planning will be rendered.
    project: ProjectKey,
    /// Current project epoch from inspect.status planning; never silently refreshed.
    epoch: ProjectEpoch,
    /// Explicit logical name of a repository attached in the project's workspace.
    repository: RepositoryName,
    /// current_revision from inspect.read repository for that workspace/name.
    repository_revision: RepositoryRevision,
}

impl GenerationRequest {
    #[must_use]
    pub const fn new(
        project: ProjectKey,
        epoch: ProjectEpoch,
        repository: RepositoryName,
        repository_revision: RepositoryRevision,
    ) -> Self {
        Self {
            project,
            epoch,
            repository,
            repository_revision,
        }
    }
    pub const fn project(&self) -> &ProjectKey {
        &self.project
    }
    pub fn repository_key(&self) -> RepositoryKey {
        RepositoryKey::new(self.project.workspace().clone(), self.repository.clone())
    }
}

/// A compact acknowledgement of derived bytes, never authoritative completion evidence.
#[derive(Debug, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GenerationResult {
    project: ProjectKey,
    epoch: ProjectEpoch,
    accepted: ProjectRevision,
    repository: RepositoryKey,
    repository_revision: RepositoryRevision,
    destination: String,
    bytes: usize,
    documents: usize,
    outcome: GenerationOutcome,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
enum GenerationOutcome {
    Written,
    Unchanged,
}

#[derive(Debug)]
pub(crate) enum GenerationFailure {
    Core(CoreError),
    Blocked(Box<[RepositoryBlockingOwner]>),
    Render(GenerationError),
    Write(WriteError),
    Task(tokio::task::JoinError),
}

/// Captures accepted input from one read snapshot. A later planning revision
/// does not invalidate these deterministic export bytes.
pub(crate) async fn generate(
    core: &CoreReader,
    request: GenerationRequest,
    snapshot_limit: GenerationSnapshotLimit,
    output_limit: GenerationLimits,
) -> Result<GenerationResult, GenerationFailure> {
    let snapshot = core
        .generation_snapshot(GenerationSnapshotQuery::new(
            request.project,
            request.epoch,
            request.repository,
            request.repository_revision,
            snapshot_limit,
        ))
        .await
        .map_err(GenerationFailure::Core)?;
    if !snapshot.blockers().is_empty() {
        return Err(GenerationFailure::Blocked(snapshot.blockers().into()));
    }
    tokio::task::spawn_blocking(move || {
        let document = pisct_generation::render(snapshot.planning(), &output_limit)
            .map_err(GenerationFailure::Render)?;
        let relative = snapshot.relative_destination().as_str();
        let outcome = write_generated(
            snapshot.repository().root(),
            std::path::Path::new(relative),
            document.as_str().as_bytes(),
        )
        .map_err(GenerationFailure::Write)?;
        Ok(GenerationResult {
            project: snapshot.planning().project().clone(),
            epoch: snapshot.planning().epoch(),
            accepted: snapshot.planning().accepted(),
            repository: snapshot.repository().repository().clone(),
            repository_revision: snapshot.repository().revision(),
            destination: relative.to_owned(),
            bytes: document.byte_count(),
            documents: document.document_count(),
            outcome: match outcome {
                WriteOutcome::Written => GenerationOutcome::Written,
                WriteOutcome::Unchanged => GenerationOutcome::Unchanged,
            },
        })
    })
    .await
    .map_err(GenerationFailure::Task)?
}

impl crate::Application {
    /// Refreshes the fixed generator-owned file without changing domain state.
    /// The CLI awaits this operation and its blocking writer before exiting.
    pub async fn generate(&self, request: GenerationRequest) -> crate::Result<GenerationResult> {
        let read = self.read_workspace(request.project().workspace()).await?;
        let result = generate(
            &read.core,
            request,
            GenerationSnapshotLimit::default(),
            GenerationLimits::default(),
        )
        .await;
        let cleanup = read.shutdown().await;
        match result {
            Ok(value) => {
                cleanup.map_err(|error| crate::HostError::with_source(crate::ErrorKind::OutcomeUnknown, crate::Phase::Shutdown, "export completed but read cleanup failed; repeat the original generation request", error))?;
                Ok(value)
            }
            Err(failure) => {
                let primary = generation_error(failure);
                match cleanup {
                    Ok(()) => Err(primary),
                    Err(error) => Err(crate::HostError::aggregate(vec![primary, error])),
                }
            }
        }
    }
}

fn generation_error(failure: GenerationFailure) -> crate::HostError {
    use crate::{ErrorKind, HostError, Phase};
    match failure {
        GenerationFailure::Core(error) => crate::application::core_error(error),
        GenerationFailure::Blocked(owners) => HostError::message(
            ErrorKind::Conflict,
            Phase::Invocation,
            format!(
                "generation destination conflicts with {} live owners; inspect owners before retrying",
                owners.len()
            ),
        ),
        GenerationFailure::Render(error) => HostError::with_source(
            ErrorKind::InvalidInput,
            Phase::Invocation,
            error.to_string(),
            error,
        ),
        GenerationFailure::Write(error) => {
            let kind = match error.kind() {
                crate::generation_writer::WriteErrorKind::OutcomeUnknown
                | crate::generation_writer::WriteErrorKind::CleanupUnknown => {
                    ErrorKind::OutcomeUnknown
                }
                crate::generation_writer::WriteErrorKind::UnsafePath => ErrorKind::Conflict,
                crate::generation_writer::WriteErrorKind::Io => ErrorKind::Unavailable,
            };
            HostError::with_source(kind, Phase::Invocation, error.to_string(), error)
        }
        GenerationFailure::Task(error) => HostError::with_source(
            ErrorKind::OutcomeUnknown,
            Phase::Invocation,
            "generation writer did not return; reconcile with an unchanged retry",
            error,
        ),
    }
}
