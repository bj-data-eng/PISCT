//! Single-owner FIFO execution for core commands and queries.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex},
};

use pisct_db::Database;
use pisct_git::{GitError, GitRuntime};
use pisct_state_machine::SourceBasis as MachineSourceBasis;
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use crate::{
    AssignmentEvidence, AttestationAnswer, AttestationReceipt, AttestationSubmitted,
    BasisObservation, CandidateLifecycleContext, CandidateReference, Command, CommandResult,
    CompletionReference, CoreConfig, CoreError, ErrorKind, EvidenceBasis, ExecutionReference,
    ImplementationOutcome, ImplementationStatus, LifecycleBasisAuthority, LifecycleBasisState,
    LifecycleContext, Phase, PlanningPathPurged, PlanningPurgeGuard, PlanningPurgePreview,
    ProjectEpoch, ProjectKey, ProjectPlanning, ProjectSnapshot, PurgePlanningPath, Query,
    QueryResult, RepositoryChangeKind, RepositoryImpact, RepositoryKey, RepositoryRevision, Result,
    RoleAssignment, RoleSubmission, SourceBasis, SourceRevision, VerificationEvidence,
    WorkspaceEpoch, WorkspaceQuiescence,
    api::{
        AcceptedPlanning, AcceptedPlanningContent, ActionCursor, ArchiveChanged,
        CandidateAbandoned, CandidateConfirmed, CandidatePublished, DraftAbandoned, DraftClause,
        DraftCurrent, DraftDocument, FindingResolved, LifecycleBasisEstablished, LifecycleSnapshot,
        PlanningOutlineEntry, PlanningOutlinePage, PlanningOutlineSource, ProjectGuard,
        ProjectInspection, PublishedClause, RepositoryBlockingOwner, RepositoryChangePreview,
        RepositoryChangePreviewParts, RepositoryConfirmed, RoleCheckedOut, RoleSubmitted,
        WorkspaceGuard, WorkspaceNamesPage, WorkspaceProjectsPage,
    },
    lifecycle::{
        AttestationRecord, LifecycleState, PreparedRoleAssignment, role_submission_claims,
        role_submission_semantically_accepted, validate_role_submission_shape,
    },
    persistence::{CommitDisposition, Persistence},
    projection,
    repository::{
        RepositoryBasis, RepositoryBasisParts, RepositoryChangeProvenance, RepositoryLedger,
        RepositorySpanBasis, RepositorySpanEvidence, WorktreeLocation,
    },
    state::DomainState,
};

#[cfg(test)]
use crate::api::{EffectCheckedOut, EffectSubmitted};
#[cfg(test)]
use crate::lifecycle::{PreparedEffectAssignment, effect_submission_semantically_accepted};

/// Successful reason the owned core loop stopped.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ServeExit {
    /// Explicit one-way shutdown closed admission and drained accepted work.
    ShutdownRequested,
    /// Every externally held command handle was dropped.
    HandlesDropped,
}

#[derive(Debug)]
struct Admission {
    closed: bool,
}

/// Cloneable one-way capability for closing core admission.
#[derive(Clone, Debug)]
pub struct CoreShutdown {
    token: CancellationToken,
    admission: Arc<Mutex<Admission>>,
}

impl CoreShutdown {
    /// Requests idempotent owned shutdown.
    pub fn cancel(&self) {
        let mut admission = self
            .admission
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !admission.closed {
            admission.closed = true;
            self.token.cancel();
        }
    }

    /// Reports whether shutdown has closed admission.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.token.is_cancelled()
    }
}

/// Cloneable caller interface to the one owned core mailbox.
#[derive(Clone, Debug)]
pub struct CoreHandle {
    sender: mpsc::Sender<Request>,
    shutdown: CoreShutdown,
}

/// Trusted, in-process authority attached by the composition host.
///
/// This value deliberately has no Serde implementation: transport input can
/// select an operation, but only the host that validated an exact checkout can
/// construct its execution authority.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum HostExecutionContext {
    /// Project coordination and administrative authority.
    Coordinator,
    /// One exact worker or reviewer attempt.
    Role(ProjectKey, crate::RoleAttemptPath),
    #[cfg(test)]
    /// Test-only compatibility authority for a retired managed effect.
    Effect(ProjectKey, crate::EffectCheckout),
}

impl HostExecutionContext {
    /// Binds one exact role attempt to its workspace-scoped project authority.
    pub fn role(project: ProjectKey, attempt: crate::RoleAttemptPath) -> Result<Self> {
        if project.project() != attempt.revision().path().project() {
            return Err(CoreError::message(
                ErrorKind::InvalidInput,
                Phase::Admission,
                "role execution context crosses project boundaries",
            ));
        }
        Ok(Self::Role(project, attempt))
    }

    #[cfg(test)]
    pub fn effect(project: ProjectKey, checkout: crate::EffectCheckout) -> Result<Self> {
        if project.project() != checkout.target().path().project() {
            return Err(CoreError::message(
                ErrorKind::InvalidInput,
                Phase::Admission,
                "effect execution context crosses project boundaries",
            ));
        }
        Ok(Self::Effect(project, checkout))
    }
}

impl CoreHandle {
    /// Admits one host-authorized mutation and waits for its authoritative result.
    ///
    /// Dropping this future before admission cancels only the wait. Once the
    /// request is placed in the FIFO mailbox, the owner completes it even if
    /// this caller stops waiting.
    pub async fn command_in(
        &self,
        context: HostExecutionContext,
        command: Command,
    ) -> Result<CommandResult> {
        let (sender, receiver) = oneshot::channel();
        self.admit(Request::Command {
            context,
            command: Box::new(command),
            response: sender,
        })
        .await?;
        receiver.await.map_err(|_| owner_unavailable())?
    }

    #[cfg(test)]
    pub(crate) async fn command(&self, command: Command) -> Result<CommandResult> {
        let context = match &command {
            Command::SubmitRole(request) => HostExecutionContext::role(
                request.project().clone(),
                request.submission().attempt(),
            )
            .expect("role submission request already validates its project"),
            #[cfg(test)]
            Command::SubmitEffect(request) => HostExecutionContext::effect(
                request.project().clone(),
                request.submission().outcome().checkout(),
            )
            .expect("effect submission request already validates its project"),
            _ => HostExecutionContext::Coordinator,
        };
        self.command_in(context, command).await
    }

    /// Admits one ordered read and waits for its projection.
    pub async fn query(&self, query: Query) -> Result<QueryResult> {
        let (sender, receiver) = oneshot::channel();
        self.admit(Request::Query {
            query,
            response: sender,
        })
        .await?;
        receiver.await.map_err(|_| owner_unavailable())?
    }

    /// Reads bounded, output-only navigation through the same FIFO owner.
    ///
    /// The content and every returned guard are observed in one actor snapshot.
    /// Dropping a caller after admission does not create a second authority owner.
    pub async fn navigate(&self, query: crate::NavigationQuery) -> Result<crate::NavigationResult> {
        let (sender, receiver) = oneshot::channel();
        self.admit(Request::Navigation {
            query: Box::new(query),
            response: sender,
        })
        .await?;
        receiver.await.map_err(|_| owner_unavailable())?
    }

    /// Captures accepted generation content and an attached destination in one owner turn.
    ///
    /// The returned physical repository context is host-local and non-serializable.
    /// This read never commits, reserves work, adopts source, or advances an epoch.
    pub async fn generation_snapshot(
        &self,
        query: crate::GenerationSnapshotQuery,
    ) -> Result<crate::GenerationSnapshot> {
        let (sender, receiver) = oneshot::channel();
        self.admit(Request::Generation {
            query: Box::new(query),
            response: sender,
        })
        .await?;
        receiver.await.map_err(|_| owner_unavailable())?
    }

    /// Returns a clone of the one-way shutdown capability.
    #[must_use]
    pub fn shutdown(&self) -> CoreShutdown {
        self.shutdown.clone()
    }

    async fn admit(&self, request: Request) -> Result<()> {
        let permit = self
            .shutdown
            .token
            .run_until_cancelled(self.sender.reserve())
            .await
            .ok_or_else(shutdown_error)?
            .map_err(|_| owner_unavailable())?;
        let admission = self
            .shutdown
            .admission
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if admission.closed {
            return Err(shutdown_error());
        }
        permit.send(request);
        Ok(())
    }
}

/// Non-cloneable owner of persistence, passive Git observation, and FIFO work.
pub struct CoreOwner {
    receiver: mpsc::Receiver<Request>,
    seed_sender: Option<mpsc::Sender<Request>>,
    shutdown: CoreShutdown,
    persistence: Persistence,
    reader: CoreReader,
}

/// One immutable storage snapshot with domain-owned read projections.
///
/// This type contains no database, preparation, mailbox, or command capability.
/// Passive Git reads use the supplied runtime; stored authority is never
/// initialized, repaired, or refreshed by a read.
pub struct CoreReader {
    domain: DomainState,
    projects: BTreeMap<ProjectKey, ProjectPlanning>,
    lifecycles: BTreeMap<ProjectKey, LifecycleState>,
    repositories: BTreeMap<RepositoryKey, RepositoryLedger>,
    machine_inputs: MachineInputs,
    machine: crate::program::coordination::Machine,
    git: GitRuntime,
    storage_record_limit: crate::StorageRecordLimit,
}

impl CoreOwner {
    /// Borrows the exact read authority captured by this owner.
    ///
    /// This shared borrow exposes no command, preparation, or mutable state.
    #[must_use]
    pub const fn reader(&self) -> &CoreReader {
        &self.reader
    }

    /// Loads authoritative state and constructs one bounded owner.
    pub async fn open(database: Database, git: GitRuntime, config: CoreConfig) -> Result<Self> {
        let (persistence, domain) = Persistence::open(
            database,
            config.limits().clone(),
            config.storage_record_limit(),
        )
        .await?;
        Self::from_persistence(persistence, domain, git, config)
    }

    /// Constructs an existing-only owner from a shared database preparation.
    ///
    /// Every cross-domain precondition must be read from this same preparation.
    /// This constructor never initializes an absent domain family or refreshes
    /// the caller's snapshot behind its back.
    pub fn open_prepared(
        database: Database,
        preparation: pisct_db::Preparation,
        git: GitRuntime,
        config: CoreConfig,
    ) -> Result<Self> {
        let (persistence, domain) = Persistence::open_prepared(
            database,
            preparation,
            config.limits().clone(),
            config.storage_record_limit(),
        )?;
        Self::from_persistence(persistence, domain, git, config)
    }

    fn from_persistence(
        persistence: Persistence,
        domain: DomainState,
        git: GitRuntime,
        config: CoreConfig,
    ) -> Result<Self> {
        let capacity = config.limits().mailbox_capacity();
        let reader = CoreReader::from_domain(domain, git, config)?;
        let (sender, receiver) = mpsc::channel(capacity);
        let shutdown = CoreShutdown {
            token: CancellationToken::new(),
            admission: Arc::new(Mutex::new(Admission { closed: false })),
        };
        Ok(Self {
            receiver,
            seed_sender: Some(sender),
            shutdown,
            persistence,
            reader,
        })
    }

    /// Creates a cloneable caller handle before or while the owner runs.
    #[must_use]
    pub fn handle(&self) -> CoreHandle {
        CoreHandle {
            sender: self
                .seed_sender
                .as_ref()
                .expect("the seed sender exists until run consumes the owner")
                .clone(),
            shutdown: self.shutdown.clone(),
        }
    }

    /// Returns an independent one-way shutdown capability.
    #[must_use]
    pub fn shutdown(&self) -> CoreShutdown {
        self.shutdown.clone()
    }

    /// Runs the owner on the caller's Tokio runtime until admission closes.
    ///
    /// The owner drains every admitted request, then shuts down passive Git
    /// work before returning. It never constructs a nested runtime.
    /// The returned future owns the core, Git, and database authority. Dropping
    /// or cancelling it drops that authority and closes admission; the core
    /// never spawns or detaches an authority-owning task.
    pub async fn run(mut self) -> Result<ServeExit> {
        drop(self.seed_sender.take());
        let mut exit = None;
        let mut fatal = None;

        while exit.is_none() && fatal.is_none() {
            match self
                .shutdown
                .token
                .run_until_cancelled(self.receiver.recv())
                .await
            {
                None => {
                    self.receiver.close();
                    exit = Some(ServeExit::ShutdownRequested);
                }
                Some(Some(request)) => fatal = self.process(request).await,
                Some(None) => exit = Some(ServeExit::HandlesDropped),
            }
        }

        if fatal.is_some() {
            self.shutdown.cancel();
            self.receiver.close();
        }
        while let Some(request) = self.receiver.recv().await {
            if fatal.is_some() {
                request.reject_fail_closed();
            } else if let Some(error) = self.process(request).await {
                fatal = Some(error);
            }
        }

        if let Err(error) = self.reader.git.shutdown().await {
            return Err(CoreError::with_source(
                ErrorKind::Repository,
                Phase::Shutdown,
                "passive Git runtime shutdown failed",
                error,
            ));
        }
        if let Some(error) = fatal {
            Err(error)
        } else {
            Ok(exit.unwrap_or(ServeExit::ShutdownRequested))
        }
    }

    async fn process(&mut self, request: Request) -> Option<CoreError> {
        match request {
            Request::Command {
                context,
                command,
                response,
            } => {
                if let Err(error) = authorize_command(&context, &command) {
                    let _ = response.send(Err(error));
                    return None;
                }
                let result = self.execute(*command).await;
                match result {
                    Err(error) if is_fatal(error.kind()) => {
                        let _ = response.send(Err(error.clone()));
                        Some(error)
                    }
                    result => {
                        let _ = response.send(result);
                        None
                    }
                }
            }
            Request::Query { query, response } => {
                let result = self.reader.execute_query(query).await;
                match result {
                    Err(error) if is_fatal(error.kind()) => {
                        let _ = response.send(Err(error.clone()));
                        Some(error)
                    }
                    result => {
                        let _ = response.send(result);
                        None
                    }
                }
            }
            Request::Navigation { query, response } => {
                let result = self.reader.execute_navigation(*query);
                match result {
                    Err(error) if is_fatal(error.kind()) => {
                        let _ = response.send(Err(error.clone()));
                        Some(error)
                    }
                    result => {
                        let _ = response.send(result);
                        None
                    }
                }
            }
            Request::Generation { query, response } => {
                let result = self.reader.execute_generation_snapshot(*query).await;
                match result {
                    Err(error) if is_fatal(error.kind()) => {
                        let _ = response.send(Err(error.clone()));
                        Some(error)
                    }
                    result => {
                        let _ = response.send(result);
                        None
                    }
                }
            }
        }
    }
}

impl CoreReader {
    /// Reconstructs existing authority from one already-captured read snapshot.
    pub fn from_snapshot(
        snapshot: &pisct_db::Snapshot,
        git: GitRuntime,
        config: CoreConfig,
    ) -> Result<Self> {
        let domain = crate::persistence::decode_snapshot(
            snapshot,
            config.limits(),
            config.storage_record_limit(),
        )?
        .ok_or_else(|| {
            corrupt("core storage contract is absent; initialize the workspace first")
        })?;
        Self::from_domain(domain, git, config)
    }

    fn from_domain(domain: DomainState, git: GitRuntime, config: CoreConfig) -> Result<Self> {
        let projects = projection::rebuild(&domain)?;
        let lifecycles = projection::rebuild_lifecycle(&domain, &projects)?;
        if lifecycles
            .values()
            .flat_map(LifecycleState::effects)
            .any(crate::EffectRecord::is_live)
        {
            return Err(CoreError::message(
                ErrorKind::Unsupported,
                Phase::Decode,
                "live managed-effect history has no active completion authority",
            ));
        }
        let repositories = projection::rebuild_repositories(&domain)?;
        let machine_inputs = MachineInputs::from_authority(
            &domain,
            &projects,
            &lifecycles,
            &repositories,
            config.limits(),
        )?;
        let machine = machine_inputs.machine()?;
        Ok(Self {
            domain,
            projects,
            lifecycles,
            repositories,
            machine_inputs,
            machine,
            git,
            storage_record_limit: config.storage_record_limit(),
        })
    }

    /// Produces bounded navigation from exactly this snapshot.
    pub fn navigate(&self, query: crate::NavigationQuery) -> Result<crate::NavigationResult> {
        self.execute_navigation(query)
    }

    /// Reads exact authority or performs an explicitly selected passive Git read.
    pub async fn query(&mut self, query: Query) -> Result<QueryResult> {
        self.execute_query(query).await
    }

    /// Captures accepted content and the explicitly attached generation destination.
    pub async fn generation_snapshot(
        &self,
        query: crate::GenerationSnapshotQuery,
    ) -> Result<crate::GenerationSnapshot> {
        self.execute_generation_snapshot(query).await
    }

    /// Closes and drains this reader's supplied passive Git runtime.
    pub async fn shutdown(&self) -> Result<()> {
        self.git.shutdown().await.map_err(|error| {
            CoreError::with_source(
                ErrorKind::Repository,
                Phase::Shutdown,
                "passive Git runtime shutdown failed",
                error,
            )
        })
    }
}

impl Drop for CoreOwner {
    fn drop(&mut self) {
        self.receiver.close();
        self.shutdown.cancel();
    }
}

mod accepted;
mod authority;
mod command;
mod context;
mod error;
mod generation;
mod machine;
mod navigation;
mod purge;
mod query;
mod repository;
mod request;
mod source;
mod transaction;

use context::*;
use error::*;
use machine::*;
use request::*;
use source::*;

#[cfg(test)]
#[path = "actor_tests/mod.rs"]
mod tests;
