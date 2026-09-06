//! One bounded derived-file operation, not a general repository executor.

use pisct_core::{
    CoreError, CoreHandle, GenerationSnapshotLimit, GenerationSnapshotQuery, ProjectEpoch,
    ProjectKey, ProjectRevision, RepositoryBlockingOwner, RepositoryKey, RepositoryName,
    RepositoryRevision,
};
use pisct_generation::{GenerationError, GenerationLimits};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::generation_writer::{WriteError, WriteOutcome, write_generated};

/// The project supplies the workspace; a logical name selects its attached repository.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct GenerationRequest {
    /// Workspace-qualified project whose accepted planning will be rendered.
    project: ProjectKey,
    /// Current project epoch from inspect.status planning; never silently refreshed.
    epoch: ProjectEpoch,
    /// Explicit logical name of a repository attached in the project's workspace.
    repository: RepositoryName,
    /// current_revision from inspect.read repository for that workspace/name.
    repository_revision: RepositoryRevision,
}

/// Preparation for plan.generate, not a reservation or a complete request.
/// Choose an attached logical repository and obtain its current_revision through
/// inspect.read repository; supply these as repository and repository_revision.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
pub struct GenerationPreparation {
    project: ProjectKey,
    epoch: ProjectEpoch,
    accepted: ProjectRevision,
}

impl GenerationPreparation {
    pub(crate) fn new(snapshot: &pisct_core::ProjectSnapshot) -> Option<Self> {
        snapshot.accepted().map(|accepted| Self {
            project: snapshot.project().clone(),
            epoch: snapshot.epoch(),
            accepted,
        })
    }
}

impl GenerationRequest {
    pub(crate) const fn project(&self) -> &ProjectKey {
        &self.project
    }
    pub(crate) fn repository_key(&self) -> RepositoryKey {
        RepositoryKey::new(self.project.workspace().clone(), self.repository.clone())
    }
}

/// A compact acknowledgement of derived bytes, never authoritative completion evidence.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct GenerationResult {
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

#[derive(Debug, Serialize, JsonSchema)]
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

/// Called only by the single host mutation owner. Once admitted, the caller's
/// disappearance cannot drop this future or detach its blocking filesystem job.
pub(crate) async fn generate(
    core: &CoreHandle,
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

impl GenerationPreparation {
    #[must_use]
    pub fn project(&self) -> &ProjectKey {
        &self.project
    }
    #[must_use]
    pub fn epoch(&self) -> ProjectEpoch {
        self.epoch
    }
    #[must_use]
    pub fn accepted(&self) -> ProjectRevision {
        self.accepted
    }
}
