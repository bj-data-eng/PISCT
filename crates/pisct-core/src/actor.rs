//! Single-owner FIFO execution for core commands and queries.

use std::{
    collections::{BTreeMap, BTreeSet},
    future::Future,
    sync::{Arc, Mutex},
};

use pisct_db::Database;
use pisct_git::{GitError, GitRuntime};
use pisct_state_machine::SourceBasis as MachineSourceBasis;
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use crate::{
    AssignmentEvidence, BasisObservation, CandidateLifecycleContext, CandidateReference, Command,
    CommandResult, CoreConfig, CoreError, ErrorKind, EvidenceBasis, ImplementationOutcome,
    ImplementationStatus, LifecycleBasisAuthority, LifecycleBasisState, LifecycleContext, Phase,
    ProjectEpoch, ProjectKey, ProjectPlanning, ProjectSnapshot, Query, QueryResult,
    RepositoryChangeKind, RepositoryImpact, RepositoryKey, RepositoryRevision, Result,
    RoleAssignment, RoleSubmission, SourceBasis, SourceRevision, VerificationEvidence,
    WorkspaceEpoch,
    api::{
        AcceptedPlanning, AcceptedPlanningContent, ArchiveChanged, CandidateAbandoned,
        CandidateConfirmed, CandidatePublished, DraftAbandoned, DraftCurrent, EffectCheckedOut,
        EffectSubmitted, FindingResolved, LifecycleBasisEstablished, LifecycleSnapshot,
        ProjectGuard, PublishedClause, RepositoryBlockingOwner, RepositoryChangePreview,
        RepositoryChangePreviewParts, RepositoryConfirmed, RoleCheckedOut, RoleSubmitted,
        WorkspaceGuard,
    },
    lifecycle::{
        LifecycleState, PreparedEffectAssignment, PreparedRoleAssignment,
        effect_submission_semantically_accepted, role_submission_semantically_accepted,
    },
    persistence::{CommitDisposition, Persistence},
    projection,
    repository::{
        RepositoryBasis, RepositoryBasisParts, RepositoryChangeProvenance, RepositoryLedger,
        RepositorySpanBasis, RepositorySpanEvidence, WorktreeLocation,
    },
    state::DomainState,
};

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

impl CoreHandle {
    /// Admits one mutation and waits for its authoritative result.
    ///
    /// Dropping this future before admission cancels only the wait. Once the
    /// request is placed in the FIFO mailbox, the owner completes it even if
    /// this caller stops waiting.
    pub async fn command(&self, command: Command) -> Result<CommandResult> {
        let (sender, receiver) = oneshot::channel();
        self.admit(Request::Command {
            command: Box::new(command),
            response: sender,
        })
        .await?;
        receiver.await.map_err(|_| owner_unavailable())?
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
    domain: DomainState,
    projects: BTreeMap<ProjectKey, ProjectPlanning>,
    lifecycles: BTreeMap<ProjectKey, LifecycleState>,
    repositories: BTreeMap<RepositoryKey, RepositoryLedger>,
    repository_previews:
        BTreeMap<(RepositoryKey, RepositoryRevision, std::path::PathBuf), PreparedRepositoryChange>,
    machine_inputs: MachineInputs,
    machine: crate::program::coordination::Machine,
    git: GitRuntime,
}

impl CoreOwner {
    /// Loads authoritative state and constructs one bounded owner.
    pub async fn open(database: Database, git: GitRuntime, config: CoreConfig) -> Result<Self> {
        let capacity = config.limits().mailbox_capacity();
        let (persistence, domain) = Persistence::open(database, config.limits().clone()).await?;
        let projects = projection::rebuild(&domain)?;
        let lifecycles = projection::rebuild_lifecycle(&domain, &projects)?;
        let repositories = crate::repository_projection::rebuild_repositories(&domain)?;
        let machine_inputs = MachineInputs::from_authority(
            &domain,
            &projects,
            &lifecycles,
            &repositories,
            config.limits(),
        )?;
        let machine = machine_inputs.machine()?;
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
            domain,
            projects,
            lifecycles,
            repositories,
            repository_previews: BTreeMap::new(),
            machine_inputs,
            machine,
            git,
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
    pub fn run(self) -> impl Future<Output = Result<ServeExit>> + Send + 'static {
        let supervisor = tokio::spawn(async move { self.run_owned().await });
        async move {
            supervisor.await.map_err(|error| {
                CoreError::with_source(
                    ErrorKind::Panic,
                    Phase::Shutdown,
                    "owned core supervisor did not complete",
                    error,
                )
            })?
        }
    }

    /// The detached owner task retains the mailbox and resources if the
    /// caller awaiting [`Self::run`] is itself cancelled. Tokio owns this task
    /// on the caller-supplied runtime; no nested runtime or untracked domain
    /// task is constructed.
    async fn run_owned(mut self) -> Result<ServeExit> {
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

        if let Err(error) = self.git.shutdown().await {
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
            Request::Command { command, response } => {
                let retry = (*command).clone();
                let mut result = self.execute(*command).await;
                if matches!(
                    result.as_ref().err(),
                    Some(error)
                        if error.phase() == Phase::Persist
                            && matches!(error.kind(), ErrorKind::Stale | ErrorKind::Conflict)
                ) {
                    // A divergent CAS readback has already installed the
                    // winner's complete authority. Replay this one admitted
                    // command through the ordinary natural-identity guards:
                    // exact history recovers, changed meaning conflicts, and
                    // an overtaken operation stays stale. The replay is
                    // deliberately bounded to one pass.
                    result = self.execute(retry).await;
                }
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
                let result = self.execute_query(query).await;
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

    async fn execute(&mut self, command: Command) -> Result<CommandResult> {
        match command {
            Command::ConfirmRepository(request) => {
                self.confirm_repository(request.preview().clone(), request.worktree())
                    .await
            }
            Command::CreateProjectDraft(request) => {
                if let Some(planning) = self.projects.get(request.project()) {
                    let current = self.current_epoch(request.project())?;
                    let retry_epoch_matches = match request.guard() {
                        ProjectGuard::Absent => current == ProjectEpoch::INITIAL,
                        ProjectGuard::Exact(tombstone) => tombstone.checked_next() == Some(current),
                    };
                    if retry_epoch_matches {
                        if planning.retry_create(request.plan()) {
                            return Ok(CommandResult::DraftCurrent(DraftCurrent::new(
                                current,
                                crate::DraftRevision::INITIAL,
                            )));
                        }
                        return Err(conflict(
                            "project creation identity already has different meaning",
                        ));
                    }
                    return Err(match request.guard() {
                        ProjectGuard::Absent => conflict(
                            "an existing or reused project code is not a first-ever creation",
                        ),
                        ProjectGuard::Exact(_) => stale("project creation tombstone epoch changed"),
                    });
                }
                let retained_epoch = self.project_epoch(request.project())?;
                match (request.guard(), retained_epoch) {
                    (ProjectGuard::Absent, None) => {}
                    (ProjectGuard::Absent, Some(_)) => {
                        return Err(conflict(
                            "a semantically deleted project code requires its exact tombstone epoch",
                        ));
                    }
                    (ProjectGuard::Exact(expected), Some(current)) if expected == current => {}
                    (ProjectGuard::Exact(_), Some(_)) => {
                        return Err(stale("project creation tombstone epoch changed"));
                    }
                    (ProjectGuard::Exact(_), None) => {
                        return Err(stale(
                            "project creation expected a tombstone that does not exist",
                        ));
                    }
                }
                if request.plan().project() != request.project().project() {
                    return Err(invalid("initial draft belongs to a different project"));
                }
                let planning = ProjectPlanning::new(
                    request.project().project(),
                    request.plan().clone(),
                    self.domain.limits().clone(),
                )?;
                let key = request.project().clone();
                let epoch = self.insert_project(key, planning).await?;
                Ok(CommandResult::DraftCurrent(DraftCurrent::new(
                    epoch,
                    crate::DraftRevision::INITIAL,
                )))
            }
            Command::StartDraft(request) => {
                if let Some((epoch, immediate)) =
                    self.retained_retry_epoch(request.project(), request.epoch())?
                {
                    if let Some(draft) = self
                        .project(request.project())?
                        .retry_start(request.accepted())?
                    {
                        return Ok(CommandResult::DraftCurrent(DraftCurrent::new(epoch, draft)));
                    }
                    return Err(retry_miss(immediate));
                }
                self.guard_epoch(request.project(), request.epoch())?;
                let mut planning = self.project(request.project())?.clone();
                let draft = planning.start_draft(request.accepted())?;
                let epoch = self
                    .replace_project(request.project().clone(), planning)
                    .await?;
                Ok(CommandResult::DraftCurrent(DraftCurrent::new(epoch, draft)))
            }
            Command::ReplaceDraft(request) => {
                if let Some((epoch, immediate)) =
                    self.retained_retry_epoch(request.project(), request.epoch())?
                {
                    if let Some(draft) = self
                        .project(request.project())?
                        .retry_replace(request.draft(), request.plan())
                    {
                        return Ok(CommandResult::DraftCurrent(DraftCurrent::new(epoch, draft)));
                    }
                    return Err(retry_miss(immediate));
                }
                self.guard_epoch(request.project(), request.epoch())?;
                let mut planning = self.project(request.project())?.clone();
                let draft = planning.replace_draft(request.draft(), request.plan().clone())?;
                let epoch = self
                    .replace_project(request.project().clone(), planning)
                    .await?;
                Ok(CommandResult::DraftCurrent(DraftCurrent::new(epoch, draft)))
            }
            Command::RebaseDraft(request) => {
                if let Some((epoch, immediate)) =
                    self.retained_retry_epoch(request.project(), request.epoch())?
                {
                    if let Some(draft) = self.project(request.project())?.retry_rebase(
                        request.draft(),
                        request.accepted(),
                        request.plan(),
                    ) {
                        return Ok(CommandResult::DraftCurrent(DraftCurrent::new(epoch, draft)));
                    }
                    return Err(retry_miss(immediate));
                }
                self.guard_epoch(request.project(), request.epoch())?;
                let mut planning = self.project(request.project())?.clone();
                let draft = planning.rebase_draft(
                    request.draft(),
                    request.accepted(),
                    request.plan().clone(),
                )?;
                let epoch = self
                    .replace_project(request.project().clone(), planning)
                    .await?;
                Ok(CommandResult::DraftCurrent(DraftCurrent::new(epoch, draft)))
            }
            Command::AbandonDraft(request) => {
                if let Some((epoch, immediate)) =
                    self.retained_retry_epoch(request.project(), request.epoch())?
                {
                    if self
                        .project(request.project())?
                        .retry_abandon_draft(request.draft())
                    {
                        return Ok(CommandResult::DraftAbandoned(DraftAbandoned::new(epoch)));
                    }
                    return Err(retry_miss(immediate));
                }
                self.guard_epoch(request.project(), request.epoch())?;
                let mut planning = self.project(request.project())?.clone();
                planning.abandon_draft(request.draft())?;
                let epoch = self
                    .replace_project(request.project().clone(), planning)
                    .await?;
                Ok(CommandResult::DraftAbandoned(DraftAbandoned::new(epoch)))
            }
            Command::MoveDraftSubtree(request) => {
                if let Some((epoch, immediate)) =
                    self.retained_retry_epoch(request.project(), request.epoch())?
                {
                    if let Some(draft) = self.project(request.project())?.retry_move(
                        request.draft(),
                        request.source(),
                        request.destination(),
                    ) {
                        return Ok(CommandResult::DraftCurrent(DraftCurrent::new(epoch, draft)));
                    }
                    return Err(retry_miss(immediate));
                }
                self.guard_epoch(request.project(), request.epoch())?;
                let mut planning = self.project(request.project())?.clone();
                let draft = planning.move_draft_subtree(
                    request.draft(),
                    request.source(),
                    request.destination(),
                )?;
                let epoch = self
                    .replace_project(request.project().clone(), planning)
                    .await?;
                Ok(CommandResult::DraftCurrent(DraftCurrent::new(epoch, draft)))
            }
            Command::PublishDraft(request) => {
                if let Some((epoch, immediate)) =
                    self.retained_retry_epoch(request.project(), request.epoch())?
                {
                    if let Some(candidate) = self.project(request.project())?.retry_publish(
                        request.draft(),
                        request.accepted(),
                        request.supersedes(),
                    ) {
                        return Ok(CommandResult::CandidatePublished(CandidatePublished::new(
                            epoch,
                            candidate.reference(),
                            Box::new(candidate.review_package().clone()),
                        )?));
                    }
                    return Err(retry_miss(immediate));
                }
                self.guard_epoch(request.project(), request.epoch())?;
                if let Some(superseded) = request.supersedes() {
                    self.ensure_candidate_has_no_live_review(request.project(), superseded)?;
                }
                let live_owners = self.authoritative_live_owners(request.project());
                let before_source = {
                    let planning = self.project(request.project())?;
                    planning
                        .accepted_source_basis()
                        .into_iter()
                        .flat_map(crate::SourceBasis::scopes)
                        .cloned()
                        .collect::<Vec<_>>()
                };
                let source = {
                    let planning = self.project(request.project())?;
                    planning.draft_git_scopes().cloned().collect::<Vec<_>>()
                };
                let before_source = self
                    .observed_source_basis_for(request.project().workspace(), &before_source)
                    .await?;
                let source = self
                    .observed_source_basis_for(request.project().workspace(), &source)
                    .await?;
                let mut planning = self.project(request.project())?.clone();
                let candidate = match request.supersedes() {
                    Some(superseded) => planning.publish_superseding_with_source(
                        superseded,
                        request.draft(),
                        request.accepted(),
                        &live_owners,
                        before_source,
                        source,
                    )?,
                    None => planning.publish_with_source(
                        request.draft(),
                        request.accepted(),
                        &live_owners,
                        before_source,
                        source,
                    )?,
                };
                let package = Box::new(
                    planning
                        .candidate()
                        .expect("publication installs the returned candidate")
                        .review_package()
                        .clone(),
                );
                let epoch = self
                    .replace_project_with_workspace(request.project().clone(), planning)
                    .await?;
                Ok(CommandResult::CandidatePublished(CandidatePublished::new(
                    epoch, candidate, package,
                )?))
            }
            Command::EstablishLifecycleBasis(request) => {
                if request.basis().finalization_source().is_some() {
                    return Err(CoreError::message(
                        ErrorKind::InvalidInput,
                        Phase::Normalize,
                        "initial lifecycle basis cannot contain finalization source authority",
                    ));
                }
                let stored = projection::initial_lifecycle_basis(&self.domain, request.project())?;
                if let Some(epoch) = self.lifecycle_retry_epoch(
                    request.project(),
                    request.epoch(),
                    stored.as_ref().map(|(epoch, _)| *epoch),
                    stored.as_ref().is_some_and(|(_, state)| {
                        state == &LifecycleBasisState::Current(request.basis().clone())
                    }),
                )? {
                    return Ok(CommandResult::LifecycleBasisEstablished(
                        LifecycleBasisEstablished::new(epoch, request.basis().clone()),
                    ));
                }
                self.guard_epoch(request.project(), request.epoch())?;
                if self
                    .project(request.project())?
                    .accepted_revision()
                    .is_none()
                {
                    return Err(CoreError::message(
                        ErrorKind::InvalidTransition,
                        Phase::Derive,
                        "lifecycle basis requires accepted planning",
                    ));
                }
                let current_source = self
                    .observed_accepted_source_basis(request.project())
                    .await?;
                if request.basis().implementation_source() != &current_source {
                    return Err(CoreError::message(
                        ErrorKind::Stale,
                        Phase::Repository,
                        "initial lifecycle basis does not match current attached repositories",
                    ));
                }
                let mut lifecycle = self.lifecycle(request.project())?.clone();
                if lifecycle.basis_state() != &LifecycleBasisState::Unestablished
                    || !lifecycle.live_owners().is_empty()
                {
                    return Err(conflict(
                        "initial lifecycle basis is already established or lifecycle history exists",
                    ));
                }
                let basis = lifecycle.establish_basis(request.basis().clone())?;
                let epoch = self
                    .replace_lifecycle_with_workspace(request.project().clone(), lifecycle)
                    .await?;
                Ok(CommandResult::LifecycleBasisEstablished(
                    LifecycleBasisEstablished::new(epoch, basis),
                ))
            }
            Command::CheckoutRole(request) => {
                let role = crate::workflow::known_action_spec(request.action())
                    .and_then(|spec| spec.executor().role())
                    .ok_or_else(|| {
                        CoreError::message(
                            ErrorKind::InvalidInput,
                            Phase::Attempt,
                            "requested lifecycle action is not role-executed",
                        )
                    })?;
                let attempt = crate::RoleAttemptPath::new(
                    request.target().revision(),
                    role,
                    request.expected_attempt(),
                );
                let stored_epoch =
                    projection::role_checkout_epoch(&self.domain, request.project(), attempt)?;
                let stored = self.role_record(request.project(), attempt)?;
                let same = stored.as_ref().is_some_and(|record| {
                    record.assignment().action() == request.action()
                        && record.assignment().target() == request.target()
                        && record.assignment().attempt() == attempt
                });
                if let Some(epoch) = self.lifecycle_retry_epoch(
                    request.project(),
                    request.epoch(),
                    stored_epoch,
                    same,
                )? {
                    return Ok(CommandResult::RoleCheckedOut(RoleCheckedOut::new(
                        epoch,
                        stored
                            .expect("an equal checkout retry has its persisted assignment")
                            .assignment()
                            .clone(),
                    )));
                }
                self.guard_epoch(request.project(), request.epoch())?;
                let context = self.lifecycle_context(request.project())?;
                let mut lifecycle = self.lifecycle(request.project())?.clone();
                let prepared = lifecycle.prepare_role_assignment(
                    request.project(),
                    &context,
                    request.action(),
                    request.target(),
                    request.expected_attempt(),
                    self.domain.limits(),
                )?;
                self.observe_assignment_evidence(
                    request.project().workspace(),
                    prepared.evidence(),
                )
                .await?;
                let repository_spans = self
                    .capture_role_assignment_spans(request.project(), &context, &prepared)
                    .await?;
                let assignment = lifecycle.checkout_role_with_spans(
                    request.project(),
                    &context,
                    prepared,
                    repository_spans,
                    self.domain.limits(),
                )?;
                let epoch = self
                    .replace_lifecycle_with_workspace(request.project().clone(), lifecycle)
                    .await?;
                Ok(CommandResult::RoleCheckedOut(RoleCheckedOut::new(
                    epoch, assignment,
                )))
            }
            Command::SubmitRole(request) => {
                let attempt = request.submission().attempt();
                let stored_epoch =
                    projection::role_outcome_epoch(&self.domain, request.project(), attempt)?;
                let stored = self.role_record(request.project(), attempt)?;
                let same = stored.as_ref().is_some_and(|record| {
                    role_submission_retry_matches(record, request.submission())
                });
                if let Some(epoch) = self.lifecycle_retry_epoch(
                    request.project(),
                    request.epoch(),
                    stored_epoch,
                    same,
                )? {
                    let record = stored.expect("an equal role-return retry has a persisted record");
                    return Ok(CommandResult::RoleSubmitted(RoleSubmitted::new(
                        epoch,
                        record
                            .submission()
                            .expect("a persisted role-return epoch has its outcome")
                            .clone(),
                        record.basis_after().cloned(),
                    )));
                }
                self.guard_epoch(request.project(), request.epoch())?;
                let assignment = stored
                    .as_ref()
                    .ok_or_else(|| not_found("role assignment was not found"))?
                    .assignment()
                    .clone();
                let context = self.lifecycle_context(request.project())?;
                let prepared = if matches!(
                    request.submission(),
                    RoleSubmission::Implementation(outcome)
                        if outcome.status() == ImplementationStatus::Completed
                ) {
                    self.derive_implementation_return(
                        request.project(),
                        &assignment,
                        request.submission(),
                    )
                    .await?
                } else {
                    reject_caller_repository_spans(request.submission())?;
                    let semantically_accepted =
                        role_submission_semantically_accepted(Some(request.submission()));
                    if semantically_accepted
                        && !matches!(assignment.evidence(), AssignmentEvidence::Lifecycle(_))
                    {
                        self.observe_assignment_evidence(
                            request.project().workspace(),
                            assignment.evidence(),
                        )
                        .await?;
                    }
                    let basis_after = match assignment.evidence() {
                        AssignmentEvidence::Lifecycle(_) if !semantically_accepted => {
                            Some(BasisObservation::Unknown)
                        }
                        AssignmentEvidence::Lifecycle(_) => Some(BasisObservation::Known(
                            self.observe_current_lifecycle_authority(request.project())
                                .await?,
                        )),
                        AssignmentEvidence::Candidate(_) | AssignmentEvidence::SourceReview(_) => {
                            None
                        }
                    };
                    PreparedRoleReturn {
                        submission: request.submission().clone(),
                        basis_after,
                        repository_updates: Vec::new(),
                    }
                };
                let PreparedRoleReturn {
                    submission: prepared_submission,
                    basis_after,
                    repository_updates,
                } = prepared;
                let mut lifecycle = self.lifecycle(request.project())?.clone();
                let submission = lifecycle.submit_role(
                    request.project(),
                    &context,
                    prepared_submission,
                    basis_after.clone(),
                    self.domain.limits(),
                )?;
                let epoch = if let (
                    crate::ActionTarget::Candidate(candidate),
                    crate::RoleSubmission::Review(decision),
                ) = (assignment.target(), &submission)
                {
                    let evidence = crate::PlanningReviewEvidence::new(candidate, decision.clone())?;
                    let mut planning = self.project(request.project())?.clone();
                    planning.record_planning_review(evidence)?;
                    self.replace_authority_with_workspace(
                        request.project().clone(),
                        planning,
                        lifecycle,
                    )
                    .await?
                } else if repository_updates.is_empty() {
                    self.replace_lifecycle_with_workspace(request.project().clone(), lifecycle)
                        .await?
                } else {
                    self.replace_lifecycle_with_repositories(
                        request.project().clone(),
                        lifecycle,
                        &repository_updates,
                    )
                    .await?
                };
                Ok(CommandResult::RoleSubmitted(RoleSubmitted::new(
                    epoch,
                    submission,
                    basis_after,
                )))
            }
            Command::CheckoutEffect(request) => {
                let checkout = crate::EffectCheckout::new(
                    request.target(),
                    request.action(),
                    request.expected_attempt(),
                )?;
                let stored_epoch =
                    projection::effect_checkout_epoch(&self.domain, request.project(), checkout)?;
                let stored = self.effect_record(request.project(), checkout)?;
                let same = stored.as_ref().is_some_and(|record| {
                    record.assignment().action() == request.action()
                        && record.assignment().checkout() == checkout
                });
                if let Some(epoch) = self.lifecycle_retry_epoch(
                    request.project(),
                    request.epoch(),
                    stored_epoch,
                    same,
                )? {
                    return Ok(CommandResult::EffectCheckedOut(EffectCheckedOut::new(
                        epoch,
                        stored
                            .expect("an equal effect retry has its persisted assignment")
                            .assignment()
                            .clone(),
                    )));
                }
                self.guard_epoch(request.project(), request.epoch())?;
                let context = self.lifecycle_context(request.project())?;
                let mut lifecycle = self.lifecycle(request.project())?.clone();
                let prepared = lifecycle.prepare_effect_assignment(
                    request.project(),
                    &context,
                    request.action(),
                    request.target(),
                    request.expected_attempt(),
                    self.domain.limits(),
                )?;
                self.observe_evidence_package(request.project().workspace(), prepared.evidence())
                    .await?;
                let repository_spans = self
                    .capture_effect_assignment_spans(request.project(), &context, &prepared)
                    .await?;
                let assignment = lifecycle.checkout_effect_with_spans(
                    request.project(),
                    &context,
                    prepared,
                    repository_spans,
                    self.domain.limits(),
                )?;
                let epoch = self
                    .replace_lifecycle_with_workspace(request.project().clone(), lifecycle)
                    .await?;
                Ok(CommandResult::EffectCheckedOut(EffectCheckedOut::new(
                    epoch, assignment,
                )))
            }
            Command::SubmitEffect(request) => {
                let checkout = request.submission().outcome().checkout();
                let stored_epoch =
                    projection::effect_outcome_epoch(&self.domain, request.project(), checkout)?;
                let stored = self.effect_record(request.project(), checkout)?;
                let same = stored.as_ref().is_some_and(|record| {
                    effect_submission_retry_matches(record, request.submission())
                });
                if let Some(epoch) = self.lifecycle_retry_epoch(
                    request.project(),
                    request.epoch(),
                    stored_epoch,
                    same,
                )? {
                    return Ok(CommandResult::EffectSubmitted(Box::new(
                        EffectSubmitted::new(
                            epoch,
                            stored
                                .as_ref()
                                .and_then(crate::EffectRecord::submission)
                                .expect("an equal effect-return retry has its persisted submission")
                                .clone(),
                            stored
                                .as_ref()
                                .and_then(crate::EffectRecord::basis_after)
                                .expect(
                                    "an equal effect-return retry has its persisted observation",
                                )
                                .clone(),
                        ),
                    )));
                }
                self.guard_epoch(request.project(), request.epoch())?;
                let context = self.lifecycle_context(request.project())?;
                let assignment = stored
                    .as_ref()
                    .ok_or_else(|| not_found("external effect was not found"))?
                    .assignment()
                    .clone();
                let semantically_accepted =
                    effect_submission_semantically_accepted(Some(request.submission()));
                let prepared = if semantically_accepted
                    && source_mutation_transition(assignment.action()).is_some()
                {
                    self.derive_effect_return(request.project(), &assignment, request.submission())
                        .await?
                } else {
                    if !request.submission().repository_spans().is_empty() {
                        return Err(CoreError::message(
                            ErrorKind::InvalidInput,
                            Phase::Repository,
                            "repository span evidence is derived by the core and cannot be caller-authored",
                        ));
                    }
                    PreparedEffectReturn {
                        submission: request.submission().clone(),
                        basis_after: if semantically_accepted {
                            BasisObservation::Known(
                                self.observe_current_lifecycle_authority(request.project())
                                    .await?,
                            )
                        } else {
                            BasisObservation::Unknown
                        },
                        repository_updates: Vec::new(),
                    }
                };
                let PreparedEffectReturn {
                    submission: prepared_submission,
                    basis_after,
                    repository_updates,
                } = prepared;
                let mut lifecycle = self.lifecycle(request.project())?.clone();
                let submission = lifecycle.submit_effect(
                    request.project(),
                    &context,
                    prepared_submission,
                    basis_after.clone(),
                    self.domain.limits(),
                )?;
                let epoch = if repository_updates.is_empty() {
                    self.replace_lifecycle_with_workspace(request.project().clone(), lifecycle)
                        .await?
                } else {
                    self.replace_lifecycle_with_repositories(
                        request.project().clone(),
                        lifecycle,
                        &repository_updates,
                    )
                    .await?
                };
                Ok(CommandResult::EffectSubmitted(Box::new(
                    EffectSubmitted::new(epoch, submission, basis_after),
                )))
            }
            Command::ResolveFinding(request) => {
                let stored_epoch = projection::finding_resolution_epoch(
                    &self.domain,
                    request.project(),
                    request.resolution().finding(),
                )?;
                let stored =
                    self.finding_resolution(request.project(), request.resolution().finding())?;
                let same = stored.as_ref() == Some(request.resolution());
                if let Some(epoch) = self.lifecycle_retry_epoch(
                    request.project(),
                    request.epoch(),
                    stored_epoch,
                    same,
                )? {
                    return Ok(CommandResult::FindingResolved(FindingResolved::new(
                        epoch,
                        request.resolution().clone(),
                    )));
                }
                self.guard_epoch(request.project(), request.epoch())?;
                let context = self.lifecycle_context(request.project())?;
                let mut lifecycle = self.lifecycle(request.project())?.clone();
                let resolution = lifecycle.resolve_finding(
                    request.project(),
                    &context,
                    request.resolution().clone(),
                    self.domain.limits(),
                )?;
                let epoch = self
                    .replace_lifecycle(request.project().clone(), lifecycle)
                    .await?;
                Ok(CommandResult::FindingResolved(FindingResolved::new(
                    epoch, resolution,
                )))
            }
            Command::ConfirmCandidate(request) => {
                if let Some((epoch, immediate)) =
                    self.retained_retry_epoch(request.project(), request.epoch())?
                {
                    if let Some(accepted) = self
                        .project(request.project())?
                        .retry_confirm(request.candidate())
                    {
                        return Ok(CommandResult::CandidateConfirmed(CandidateConfirmed::new(
                            epoch, accepted,
                        )));
                    }
                    return Err(retry_miss(immediate));
                }
                self.guard_epoch(request.project(), request.epoch())?;
                if !self.candidate_confirmable(request.project(), request.candidate())? {
                    return Err(CoreError::message(
                        ErrorKind::InvalidTransition,
                        Phase::Derive,
                        "compiled rules do not permit candidate confirmation",
                    ));
                }
                let frozen_source = {
                    let planning = self.project(request.project())?;
                    let candidate = planning
                        .candidate()
                        .ok_or_else(|| not_found("project has no current candidate"))?;
                    merge_source_bases(
                        Some(candidate.source_basis()),
                        candidate.before_source_basis(),
                    )?
                };
                self.observe_exact_source_basis(request.project().workspace(), &frozen_source)
                    .await?;
                let mut planning = self.project(request.project())?.clone();
                let live_owners = self.authoritative_live_owners(request.project());
                let preview = planning.preview_confirmation(request.candidate(), &live_owners)?;
                let accepted = planning.confirm(&preview, &live_owners)?;
                let accepted_source = planning
                    .accepted_source_basis()
                    .cloned()
                    .ok_or_else(|| corrupt("confirmed planning lacks source authority"))?;
                let mut lifecycle = self.lifecycle(request.project())?.clone();
                lifecycle.reconcile_confirmed_source(accepted_source);
                let epoch = self
                    .replace_authority_with_workspace(
                        request.project().clone(),
                        planning,
                        lifecycle,
                    )
                    .await?;
                Ok(CommandResult::CandidateConfirmed(CandidateConfirmed::new(
                    epoch, accepted,
                )))
            }
            Command::AbandonCandidate(request) => {
                if let Some((epoch, immediate)) =
                    self.retained_retry_epoch(request.project(), request.epoch())?
                {
                    if self
                        .project(request.project())?
                        .retry_abandon_candidate(request.candidate())
                    {
                        return Ok(CommandResult::CandidateAbandoned(CandidateAbandoned::new(
                            epoch,
                            request.candidate(),
                        )));
                    }
                    return Err(retry_miss(immediate));
                }
                self.guard_epoch(request.project(), request.epoch())?;
                self.ensure_candidate_has_no_live_review(request.project(), request.candidate())?;
                let mut planning = self.project(request.project())?.clone();
                planning.abandon_candidate(request.candidate())?;
                let epoch = self
                    .replace_project(request.project().clone(), planning)
                    .await?;
                Ok(CommandResult::CandidateAbandoned(CandidateAbandoned::new(
                    epoch,
                    request.candidate(),
                )))
            }
            Command::DeleteDraftProject(request) => {
                if !self.projects.contains_key(request.project()) {
                    let current = self.current_epoch(request.project())?;
                    if request.epoch().checked_next() == Some(current) {
                        return Ok(CommandResult::DraftProjectDeleted);
                    }
                    return Err(stale("project deletion identity is no longer current"));
                }
                if self
                    .retry_epoch(request.project(), request.epoch())?
                    .is_some()
                {
                    return Err(retry_conflict());
                }
                self.guard_epoch(request.project(), request.epoch())?;
                self.project(request.project())?
                    .clone()
                    .semantic_delete(request.draft())?;
                self.delete_project(request.project()).await?;
                Ok(CommandResult::DraftProjectDeleted)
            }
            Command::SetProjectArchived(request) => {
                if let Some(epoch) = self.retry_epoch(request.project(), request.epoch())? {
                    if self
                        .project(request.project())?
                        .retry_archive(request.accepted(), request.archived())
                    {
                        return Ok(CommandResult::ArchiveChanged(ArchiveChanged::new(
                            epoch,
                            request.archived(),
                        )));
                    }
                    return Err(retry_conflict());
                }
                self.guard_epoch(request.project(), request.epoch())?;
                let mut planning = self.project(request.project())?.clone();
                planning.set_archived(request.accepted(), request.archived())?;
                let epoch = self
                    .replace_project(request.project().clone(), planning)
                    .await?;
                Ok(CommandResult::ArchiveChanged(ArchiveChanged::new(
                    epoch,
                    request.archived(),
                )))
            }
        }
    }

    async fn execute_query(&mut self, query: Query) -> Result<QueryResult> {
        match query {
            Query::Repository(request) => Ok(QueryResult::Repository(
                self.repository(request.repository())?.attachment().clone(),
            )),
            Query::RepositoryPreview(request) => Ok(QueryResult::RepositoryPreview(
                self.preview_repository(request.repository(), request.worktree())
                    .await?,
            )),
            Query::RepositoryFileReference(request) => {
                let ledger = self.repository(request.repository())?;
                guard_repository_revision(ledger.attachment(), request.revision())?;
                let observation = self
                    .observe_repository_basis(ledger.current_basis())
                    .await?;
                let reference = self
                    .git
                    .inspect_file_reference(
                        observation.identity(),
                        request.path(),
                        request.symlink_policy(),
                    )
                    .await
                    .map_err(map_git_error)?;
                Ok(QueryResult::RepositoryFileReference(
                    crate::RepositoryFileReference::new(
                        request.repository().clone(),
                        request.revision(),
                        reference,
                    ),
                ))
            }
            Query::RepositoryBlob(request) => {
                let ledger = self.repository(request.repository())?;
                guard_repository_revision(ledger.attachment(), request.revision())?;
                let observation = self
                    .observe_repository_basis(ledger.current_basis())
                    .await?;
                let blob = self
                    .git
                    .read_blob_at(
                        observation.identity(),
                        observation.head().commit(),
                        request.path(),
                        request.requirement(),
                    )
                    .await
                    .map_err(map_git_error)?;
                Ok(QueryResult::RepositoryBlob(
                    crate::RepositoryBlobEvidence::new(
                        request.repository().clone(),
                        request.revision(),
                        blob,
                    )?,
                ))
            }
            Query::Project(request) => {
                let planning = self.project(request.project())?;
                let epoch = self.current_epoch(request.project())?;
                Ok(QueryResult::Project(ProjectSnapshot::new(
                    request.project().clone(),
                    epoch,
                    planning.accepted_revision(),
                    planning.draft().map(crate::ProjectDraft::revision),
                    planning
                        .candidate()
                        .map(crate::PlanningCandidate::reference),
                    planning
                        .candidate()
                        .and_then(crate::PlanningCandidate::latest_review)
                        .cloned(),
                    planning.is_archived(),
                )?))
            }
            Query::Draft(request) => {
                let draft = self
                    .project(request.project())?
                    .draft()
                    .cloned()
                    .ok_or_else(|| not_found("project has no mutable draft"))?;
                Ok(QueryResult::Draft(draft))
            }
            Query::PlanningReviewPackage(request) => {
                self.guard_epoch(request.project(), request.epoch())?;
                let candidate = self
                    .project(request.project())?
                    .candidate()
                    .ok_or_else(|| not_found("project has no current candidate"))?;
                if candidate.reference() != request.candidate() {
                    return Err(stale("candidate reference changed"));
                }
                Ok(QueryResult::PlanningReviewPackage(Box::new(
                    candidate.review_package().clone(),
                )))
            }
            Query::ConfirmationPreview(request) => {
                self.guard_epoch(request.project(), request.epoch())?;
                let live_owners = self.authoritative_live_owners(request.project());
                let preview = self
                    .project(request.project())?
                    .preview_confirmation(request.candidate(), &live_owners)?;
                Ok(QueryResult::ConfirmationPreview(preview))
            }
            Query::PublishedClause(request) => {
                let planning = self.project(request.project())?;
                let document = planning
                    .document(request.locator().revision())
                    .ok_or_else(|| not_found("published planning revision does not exist"))?;
                let section = document
                    .section(request.locator().clause())
                    .ok_or_else(|| not_found("published planning clause does not exist"))?;
                Ok(QueryResult::PublishedClause(PublishedClause::new(
                    request.locator().clone(),
                    section.heading().clone(),
                    section.body().clone(),
                    self.domain.limits(),
                )?))
            }
            Query::AcceptedPlanning(request) => {
                self.guard_epoch(request.project(), request.epoch())?;
                let planning = self.project(request.project())?;
                let accepted = planning
                    .accepted_revision()
                    .ok_or_else(|| not_found("project has no accepted planning"))?;
                let selection = planning.accepted_selection().collect::<Vec<_>>();
                let mut required_documents = selection
                    .iter()
                    .map(|(_, revision)| *revision)
                    .collect::<BTreeSet<_>>();
                required_documents.extend(
                    planning
                        .accepted_references()
                        .as_slice()
                        .iter()
                        .map(|reference| reference.target().revision()),
                );
                let documents = required_documents
                    .into_iter()
                    .map(|revision| {
                        planning
                            .document(revision)
                            .cloned()
                            .map(|document| (revision, document))
                            .ok_or_else(|| {
                                corrupt("accepted planning references a missing immutable document")
                            })
                    })
                    .collect::<Result<Vec<_>>>()?;
                let projection = AcceptedPlanning::new(
                    request.project().clone(),
                    request.epoch(),
                    accepted,
                    AcceptedPlanningContent {
                        selection,
                        documents,
                        dependencies: planning.accepted_dependencies().collect(),
                        references: planning.accepted_references().clone(),
                        lineage: planning.lineage().collect(),
                    },
                    self.domain.limits(),
                )?;
                Ok(QueryResult::AcceptedPlanning(projection))
            }
            Query::Lifecycle(request) => {
                self.observed_accepted_source_basis(request.project())
                    .await?;
                let lifecycle = self.lifecycle(request.project())?;
                let projection = lifecycle.to_projection(self.domain.limits())?;
                let authorities = match lifecycle_context_for(
                    request.project(),
                    self.project(request.project())?,
                    &self.repositories,
                    self.domain.limits(),
                )? {
                    Some(context) => lifecycle.authorities(request.project(), &context)?,
                    None if lifecycle == &LifecycleState::new(request.project().project()) => {
                        Vec::new()
                    }
                    None => {
                        let context = LifecycleContext::history_only(
                            request.project().project(),
                            Vec::new(),
                            self.domain.limits(),
                        )?;
                        lifecycle.authorities(request.project(), &context)?
                    }
                };
                Ok(QueryResult::Lifecycle(LifecycleSnapshot::new(
                    request.project().clone(),
                    self.current_epoch(request.project())?,
                    projection,
                    authorities,
                    lifecycle.live_owners(),
                )?))
            }
            Query::ActionAuthority(request) => {
                self.observed_accepted_source_basis(request.project())
                    .await?;
                let context = self.lifecycle_context(request.project())?;
                let authority = self.lifecycle(request.project())?.authority(
                    request.project(),
                    &context,
                    request.action(),
                    request.target(),
                )?;
                Ok(QueryResult::ActionAuthority(authority))
            }
            Query::RoleAttempt(request) => Ok(QueryResult::RoleAttempt(Box::new(
                self.role_record(request.project(), request.attempt())?
                    .ok_or_else(|| not_found("role attempt was not found"))?,
            ))),
            Query::Effect(request) => Ok(QueryResult::Effect(Box::new(
                self.effect_record(request.project(), request.checkout())?
                    .ok_or_else(|| not_found("external effect was not found"))?,
            ))),
            Query::FindingResolution(request) => Ok(QueryResult::FindingResolution(
                self.finding_resolution(request.project(), request.finding())?
                    .ok_or_else(|| not_found("finding resolution was not found"))?,
            )),
        }
    }

    async fn preview_repository(
        &mut self,
        key: &RepositoryKey,
        worktree: &std::path::Path,
    ) -> Result<RepositoryChangePreview> {
        let worktree = canonicalize_repository_worktree(worktree).await?;
        let observation = self
            .git
            .inspect_worktree(&worktree)
            .await
            .map_err(map_git_error)?;
        let prepared = self
            .repository_preview_from_observation(key, observation)
            .await?;
        let preview = prepared.preview.clone();
        let worktree = prepared
            .observation
            .identity()
            .worktree_root()
            .to_path_buf();
        let preview_key = (key.clone(), preview.next_revision(), worktree);
        if !self.repository_previews.contains_key(&preview_key)
            && self.repository_previews.len() >= self.domain.limits().max_mutations_per_transition()
        {
            return Err(CoreError::message(
                ErrorKind::ResourceLimit,
                Phase::Repository,
                "active repository preview capacity is exhausted",
            ));
        }
        self.repository_previews.insert(preview_key, prepared);
        Ok(preview)
    }

    async fn repository_preview_from_observation(
        &self,
        key: &RepositoryKey,
        observation: pisct_git::RepositoryObservation,
    ) -> Result<PreparedRepositoryChange> {
        if !observation.status().entries().is_empty() {
            return Err(CoreError::message(
                ErrorKind::InvalidTransition,
                Phase::Repository,
                "manual repository attachment and adoption require a clean worktree",
            ));
        }
        let guard = self.workspace_guard(key.workspace())?;
        let (previous_revision, next_revision, kind, impact, span_proof) = if let Some(ledger) =
            self.repositories.get(key)
        {
            let current = ledger.current_basis();
            let location = WorktreeLocation::from_native(observation.identity().worktree_root())?;
            let same_location = current.location() == location;
            let same_snapshot = current.snapshot()?.matches(&observation);
            if same_location && same_snapshot {
                return Err(CoreError::message(
                    ErrorKind::Conflict,
                    Phase::Repository,
                    "repository observation is already current",
                ));
            }
            let (impact, span_proof) = if !same_location && same_snapshot {
                (RepositoryImpact::None, None)
            } else if same_location {
                let basis = current.native_span_basis()?;
                let proof = self.git.derive_span(&basis).await;
                match proof {
                    Ok(proof) if observation_matches_span(&observation, &basis, &proof) => {
                        match crate::repository::span_impact(&proof) {
                            Ok(impact) => (impact, Some(proof)),
                            Err(_) => (RepositoryImpact::EntireRepository, None),
                        }
                    }
                    Ok(_) | Err(_) => (RepositoryImpact::EntireRepository, None),
                }
            } else {
                (RepositoryImpact::EntireRepository, None)
            };
            let kind = if same_location {
                RepositoryChangeKind::Adopt
            } else {
                RepositoryChangeKind::Reattach
            };
            let next = current.revision().checked_next().ok_or_else(|| {
                CoreError::message(
                    ErrorKind::ResourceLimit,
                    Phase::Repository,
                    "repository revision is exhausted",
                )
            })?;
            (Some(current.revision()), next, kind, impact, span_proof)
        } else {
            (
                None,
                RepositoryRevision::INITIAL,
                RepositoryChangeKind::Attach,
                RepositoryImpact::EntireRepository,
                None,
            )
        };
        let (affected_projects, blockers) = self.repository_impact(key, &impact);
        let head = crate::RepositoryHeadIdentity::new(
            observation.head().reference().clone(),
            observation.head().commit().clone(),
        );
        let preview = RepositoryChangePreview::new(RepositoryChangePreviewParts {
            repository: key.clone(),
            guard,
            previous_revision,
            next_revision,
            kind,
            head,
            impact: impact.clone(),
            affected_projects,
            blockers,
        })?;
        Ok(PreparedRepositoryChange {
            preview,
            observation,
            span_proof,
        })
    }

    fn repository_impact(
        &self,
        key: &RepositoryKey,
        impact: &RepositoryImpact,
    ) -> (Vec<ProjectKey>, Vec<RepositoryBlockingOwner>) {
        if matches!(impact, RepositoryImpact::None) {
            // An equivalent reattachment does not invalidate logical source
            // authority, but it does replace the physical worktree captured
            // by a live source-mutating owner. Keep read-only work live while
            // preventing that owner from later returning evidence against a
            // predecessor location that no longer exists.
            let mut blockers = self
                .lifecycles
                .iter()
                .filter(|(project, _)| project.workspace() == key.workspace())
                .flat_map(|(project, lifecycle)| {
                    let roles = lifecycle.role_attempts().filter_map(|record| {
                        (record.is_live()
                            && assignment_physically_owns_repository(record.assignment(), key))
                        .then_some(RepositoryBlockingOwner::new(
                            project.clone(),
                            crate::LiveLifecycleOwner::Role(record.assignment().attempt()),
                        ))
                    });
                    let effects = lifecycle.effects().filter_map(|record| {
                        (record.is_live()
                            && effect_physically_owns_repository(record.assignment(), key))
                        .then_some(RepositoryBlockingOwner::new(
                            project.clone(),
                            crate::LiveLifecycleOwner::Effect(record.assignment().checkout()),
                        ))
                    });
                    roles.chain(effects)
                })
                .collect::<Vec<_>>();
            blockers.sort();
            return (Vec::new(), blockers);
        }

        // Planning supplies the exact scope-intersection predicate. Until a
        // project declares authority in this repository, its work is not
        // affected merely because it shares the workspace namespace.
        let mut affected = self
            .projects
            .iter()
            .filter_map(|(project, planning)| {
                (project.workspace() == key.workspace()
                    && planning.git_scopes().any(|scope| {
                        scope.repository() == key.repository() && impact.intersects(scope)
                    }))
                .then_some(project.clone())
            })
            .collect::<Vec<_>>();
        affected.sort();
        let mut blockers = affected
            .iter()
            .flat_map(|project| {
                self.lifecycles
                    .get(project)
                    .into_iter()
                    .flat_map(|lifecycle| {
                        let roles = lifecycle.role_attempts().filter_map(|record| {
                            (record.is_live()
                                && assignment_evidence_intersects(
                                    record.assignment().evidence(),
                                    key,
                                    impact,
                                ))
                            .then_some(
                                crate::LiveLifecycleOwner::Role(record.assignment().attempt()),
                            )
                        });
                        let effects = lifecycle.effects().filter_map(|record| {
                            (record.is_live()
                                && evidence_basis_intersects(
                                    record.assignment().evidence().basis(),
                                    key,
                                    impact,
                                ))
                            .then_some(
                                crate::LiveLifecycleOwner::Effect(record.assignment().checkout()),
                            )
                        });
                        roles.chain(effects)
                    })
                    .map(|owner| RepositoryBlockingOwner::new(project.clone(), owner))
            })
            .collect::<Vec<_>>();
        blockers.sort();
        (affected, blockers)
    }

    fn source_basis_for<'a>(
        &self,
        workspace: &crate::WorkspaceName,
        scopes: impl IntoIterator<Item = &'a crate::GitScope>,
    ) -> Result<crate::SourceBasis> {
        source_basis_from_repositories(&self.repositories, workspace, scopes)
    }

    async fn observed_source_basis_for(
        &self,
        workspace: &crate::WorkspaceName,
        scopes: &[crate::GitScope],
    ) -> Result<crate::SourceBasis> {
        let repository_names = scopes
            .iter()
            .map(crate::GitScope::repository)
            .cloned()
            .collect::<BTreeSet<_>>();
        for repository in repository_names {
            let key = RepositoryKey::new(workspace.clone(), repository);
            let ledger = self.repository(&key)?;
            self.observe_repository_basis(ledger.current_basis())
                .await?;
        }
        self.source_basis_for(workspace, scopes)
    }

    async fn observe_exact_source_basis(
        &self,
        workspace: &crate::WorkspaceName,
        expected: &SourceBasis,
    ) -> Result<()> {
        let scopes = expected.scopes().cloned().collect::<Vec<_>>();
        let observed = self.observed_source_basis_for(workspace, &scopes).await?;
        if &observed != expected {
            return Err(repository_stale(
                "frozen source authority no longer matches attached repositories",
            ));
        }
        Ok(())
    }

    async fn observe_current_lifecycle_authority(
        &self,
        project: &ProjectKey,
    ) -> Result<LifecycleBasisAuthority> {
        let current = match self.lifecycle(project)?.basis_state() {
            LifecycleBasisState::Current(current) => current.clone(),
            LifecycleBasisState::Unestablished | LifecycleBasisState::Unknown => {
                return Err(CoreError::message(
                    ErrorKind::InvalidTransition,
                    Phase::Repository,
                    "accepted lifecycle return requires established current source authority",
                ));
            }
        };
        self.observe_exact_source_basis(
            project.workspace(),
            current
                .finalization_source()
                .unwrap_or_else(|| current.implementation_source()),
        )
        .await?;
        Ok(current)
    }

    async fn observe_evidence_package(
        &self,
        workspace: &crate::WorkspaceName,
        package: &crate::EvidencePackage,
    ) -> Result<()> {
        let expected = merge_source_bases(
            package.basis().finalization_source(),
            package.basis().implementation_source(),
        )?;
        self.observe_exact_source_basis(workspace, &expected).await
    }

    async fn observe_assignment_evidence(
        &self,
        workspace: &crate::WorkspaceName,
        evidence: &AssignmentEvidence,
    ) -> Result<()> {
        let expected = match evidence {
            AssignmentEvidence::Lifecycle(package) => merge_source_bases(
                package.basis().finalization_source(),
                package.basis().implementation_source(),
            )?,
            AssignmentEvidence::Candidate(candidate) => merge_source_bases(
                Some(candidate.package().source_basis()),
                candidate.package().before_source_basis(),
            )?,
            AssignmentEvidence::SourceReview(source) => {
                return Box::pin(self.observe_assignment_evidence(workspace, source.frozen()))
                    .await;
            }
        };
        self.observe_exact_source_basis(workspace, &expected).await
    }

    async fn capture_role_assignment_spans(
        &self,
        project: &ProjectKey,
        context: &LifecycleContext,
        assignment: &PreparedRoleAssignment,
    ) -> Result<Vec<RepositorySpanBasis>> {
        if assignment.attempt().revision().path().project() != project.project()
            || assignment.target().project() != project.project()
        {
            return Err(corrupt(
                "prepared assignment crosses its project authority boundary",
            ));
        }
        let Some(transition) = source_mutation_transition(assignment.action()) else {
            return Ok(Vec::new());
        };
        let AssignmentEvidence::Lifecycle(package) = assignment.evidence() else {
            return Err(corrupt(
                "source-mutating role assignment lacks lifecycle evidence",
            ));
        };
        self.capture_repository_spans(
            project,
            context,
            assignment.target().revision(),
            package,
            transition,
        )
        .await
    }

    async fn capture_effect_assignment_spans(
        &self,
        project: &ProjectKey,
        context: &LifecycleContext,
        assignment: &PreparedEffectAssignment,
    ) -> Result<Vec<RepositorySpanBasis>> {
        let Some(transition) = source_mutation_transition(assignment.action()) else {
            return Ok(Vec::new());
        };
        self.capture_repository_spans(
            project,
            context,
            assignment.target(),
            assignment.evidence(),
            transition,
        )
        .await
    }

    async fn capture_repository_spans(
        &self,
        project: &ProjectKey,
        context: &LifecycleContext,
        target: crate::RevisionPath,
        package: &crate::EvidencePackage,
        transition: crate::workflow::BasisTransitionPolicy,
    ) -> Result<Vec<RepositorySpanBasis>> {
        let scopes = context.git_scopes_for(target.path()).ok_or_else(|| {
            CoreError::message(
                ErrorKind::InvalidTransition,
                Phase::Repository,
                "source-mutating target has no authored Git-scope allocation",
            )
        })?;
        let source = match transition {
            crate::workflow::BasisTransitionPolicy::ImplementationSource => {
                package.basis().implementation_source()
            }
            crate::workflow::BasisTransitionPolicy::FinalizationSource => package
                .basis()
                .finalization_source()
                .unwrap_or_else(|| package.basis().implementation_source()),
            crate::workflow::BasisTransitionPolicy::ReadOnly => return Ok(Vec::new()),
        };
        let target_source = source.subset(scopes)?;
        let mut by_repository = BTreeMap::<crate::RepositoryName, Vec<SourceRevision>>::new();
        for revision in target_source.revisions() {
            by_repository
                .entry(revision.scope().repository().clone())
                .or_default()
                .push(revision.clone());
        }

        let mut spans = Vec::with_capacity(by_repository.len());
        for (repository, revisions) in by_repository {
            let key = RepositoryKey::new(project.workspace().clone(), repository);
            let source_basis = SourceBasis::new(revisions)?;
            let ledger = self.repository(&key)?;
            for revision in source_basis.revisions() {
                if ledger.effective_revision(revision.scope())? != revision.repository_revision() {
                    return Err(repository_stale(
                        "assignment source authority changed before span capture",
                    ));
                }
            }
            let observation = self
                .observe_repository_basis(ledger.current_basis())
                .await?;
            let scope = crate::repository::change_scope(
                &source_basis.scopes().cloned().collect::<Vec<_>>(),
            )?;
            let basis =
                pisct_git::SpanBasis::capture(&observation, scope).map_err(map_git_error)?;
            spans.push(RepositorySpanBasis::new(key, source_basis, basis)?);
        }
        for span in &spans {
            let basis = span.native_basis()?;
            let observation = self
                .git
                .inspect_worktree(basis.identity().worktree_root())
                .await
                .map_err(map_git_error)?;
            if &observation != basis.observation() {
                return Err(repository_stale(
                    "repository changed while the multi-repository assignment basis was captured",
                ));
            }
        }
        Ok(spans)
    }

    async fn derive_implementation_return(
        &self,
        project: &ProjectKey,
        assignment: &RoleAssignment,
        submission: &RoleSubmission,
    ) -> Result<PreparedRoleReturn> {
        if !assignment_owns_source_mutation(assignment) {
            return Err(CoreError::message(
                ErrorKind::InvalidInput,
                Phase::Repository,
                "completed implementation was not assigned source-mutation authority",
            ));
        }
        let RoleSubmission::Implementation(caller_outcome) = submission else {
            return Err(CoreError::message(
                ErrorKind::InvalidInput,
                Phase::Repository,
                "source-mutating worker return must contain an implementation outcome",
            ));
        };
        reject_caller_repository_spans(submission)?;
        let AssignmentEvidence::Lifecycle(package) = assignment.evidence() else {
            return Err(corrupt(
                "source-mutating assignment lacks lifecycle evidence",
            ));
        };
        let caller_verification = caller_outcome.verification().ok_or_else(|| {
            CoreError::message(
                ErrorKind::InvalidInput,
                Phase::Repository,
                "completed source-mutating worker return lacks verification evidence",
            )
        })?;
        if caller_verification.basis() != package.basis() {
            return Err(CoreError::message(
                ErrorKind::InvalidInput,
                Phase::Repository,
                "worker verification must use the exact frozen pre-span assignment basis",
            ));
        }

        let transition = self
            .derive_repository_transition(
                project,
                package.repository_spans(),
                RepositoryChangeProvenance::Role(assignment.attempt()),
            )
            .await?;
        if transition.repository_updates.is_empty() {
            return Err(CoreError::message(
                ErrorKind::InvalidTransition,
                Phase::Repository,
                "completed source-mutating worker return changed no assigned source",
            ));
        }
        let target_updates = transition.after_source;
        let after_target_source = package
            .basis()
            .implementation_source()
            .replacing(&target_updates)?;
        let current_authority = match self.lifecycle(project)?.basis_state() {
            LifecycleBasisState::Current(current) => current,
            LifecycleBasisState::Unestablished | LifecycleBasisState::Unknown => {
                return Err(CoreError::message(
                    ErrorKind::InvalidTransition,
                    Phase::Repository,
                    "source-mutating worker return requires current lifecycle authority",
                ));
            }
        };
        let after_authority = LifecycleBasisAuthority::new(
            current_authority.check_policy().clone(),
            current_authority.toolchain().clone(),
            current_authority.configuration().clone(),
            current_authority
                .implementation_source()
                .replacing(&target_updates)?,
            current_authority.finalization_source().cloned(),
        );
        let before = caller_verification.basis();
        let verification_basis = EvidenceBasis::new(
            before.revisions().to_vec(),
            before.target_impact_generation(),
            before.check_policy().clone(),
            before.toolchain().clone(),
            before.configuration().clone(),
            after_target_source,
            before.finalization_source().cloned(),
        )?;
        let verification = VerificationEvidence::new(
            caller_verification.profile(),
            verification_basis,
            caller_verification.identity().clone(),
        )?;
        let outcome = ImplementationOutcome::with_repository_spans(
            caller_outcome.attempt(),
            caller_outcome.status(),
            Some(verification),
            transition.span_evidence,
        )?;
        Ok(PreparedRoleReturn {
            submission: RoleSubmission::Implementation(outcome),
            basis_after: Some(BasisObservation::Known(after_authority)),
            repository_updates: transition.repository_updates,
        })
    }

    async fn derive_repository_transition(
        &self,
        project: &ProjectKey,
        assignment_spans: &[RepositorySpanBasis],
        provenance: RepositoryChangeProvenance,
    ) -> Result<DerivedRepositoryTransition> {
        let result_workspace_epoch = self.workspace_guard(project.workspace())?.result_epoch()?;
        let mut repository_updates = Vec::new();
        let mut span_evidence = Vec::new();
        let mut target_updates = Vec::new();
        let mut expected_observations = Vec::new();

        for assigned in assignment_spans {
            if assigned.repository().workspace() != project.workspace() {
                return Err(corrupt(
                    "source-mutating assignment span belongs to another workspace",
                ));
            }
            let ledger = self.repository(assigned.repository())?;
            for revision in assigned.source_basis().revisions() {
                if ledger.effective_revision(revision.scope())? != revision.repository_revision() {
                    return Err(repository_stale(
                        "repository source authority changed after checkout",
                    ));
                }
            }
            let basis = assigned.native_basis()?;
            let observation = self
                .git
                .inspect_worktree(basis.identity().worktree_root())
                .await
                .map_err(map_git_error)?;
            if &observation == basis.observation() {
                target_updates.extend(assigned.source_basis().revisions().iter().cloned());
                expected_observations
                    .push((basis.identity().worktree_root().to_path_buf(), observation));
                continue;
            }
            let evidence = self.git.derive_span(&basis).await.map_err(map_git_error)?;
            let paths = span_changed_paths(&evidence)?;
            if !observation_matches_span(&observation, &basis, &evidence) {
                return Err(repository_stale(
                    "repository changed after its source span was derived",
                ));
            }
            let next = ledger
                .attachment()
                .current_revision()
                .checked_next()
                .ok_or_else(|| {
                    CoreError::message(
                        ErrorKind::ResourceLimit,
                        Phase::Repository,
                        "repository revision is exhausted",
                    )
                })?;
            let impact = RepositoryImpact::Paths(paths);
            let after_source =
                advance_source_basis_for_impact(assigned.source_basis(), next, &impact)?;
            target_updates.extend(after_source.revisions().iter().cloned());
            span_evidence.push(RepositorySpanEvidence::new(
                assigned.repository().clone(),
                assigned.source_basis().clone(),
                after_source,
                evidence,
            )?);
            repository_updates.push(RepositoryBasis::new(RepositoryBasisParts {
                repository: assigned.repository().clone(),
                revision: next,
                predecessor: Some(ledger.attachment().current_revision()),
                established_workspace_epoch: result_workspace_epoch,
                kind: RepositoryChangeKind::Adopt,
                observation: observation.clone(),
                impact,
                provenance: Some(provenance),
            })?);
            expected_observations
                .push((basis.identity().worktree_root().to_path_buf(), observation));
        }

        for (path, expected) in expected_observations {
            let observed = self
                .git
                .inspect_worktree(&path)
                .await
                .map_err(map_git_error)?;
            if observed != expected {
                return Err(repository_stale(
                    "repository changed during multi-repository span derivation",
                ));
            }
        }
        Ok(DerivedRepositoryTransition {
            repository_updates,
            span_evidence,
            after_source: SourceBasis::new(target_updates)?,
        })
    }

    async fn derive_effect_return(
        &self,
        project: &ProjectKey,
        assignment: &crate::EffectAssignment,
        submission: &crate::EffectSubmission,
    ) -> Result<PreparedEffectReturn> {
        if !submission.repository_spans().is_empty() {
            return Err(CoreError::message(
                ErrorKind::InvalidInput,
                Phase::Repository,
                "repository span evidence is derived by the core and cannot be caller-authored",
            ));
        }
        if submission.result().is_some() {
            return Err(CoreError::message(
                ErrorKind::InvalidInput,
                Phase::Repository,
                "source-mutating effect return requires a pre-source proposal, not derived evidence",
            ));
        }
        let proposal = submission.proposal().ok_or_else(|| {
            CoreError::message(
                ErrorKind::InvalidInput,
                Phase::Repository,
                "successful source-mutating effect requires a typed pre-source proposal",
            )
        })?;
        let before = assignment.evidence().basis();
        if proposal.basis() != before {
            return Err(CoreError::message(
                ErrorKind::InvalidInput,
                Phase::Repository,
                "source-mutating effect proposal must retain the exact frozen pre-effect basis",
            ));
        }
        let transition = self
            .derive_repository_transition(
                project,
                assignment.evidence().repository_spans(),
                RepositoryChangeProvenance::Effect(assignment.checkout()),
            )
            .await?;
        let current = match self.lifecycle(project)?.basis_state() {
            LifecycleBasisState::Current(current) => current,
            LifecycleBasisState::Unestablished | LifecycleBasisState::Unknown => {
                return Err(CoreError::message(
                    ErrorKind::InvalidTransition,
                    Phase::Repository,
                    "source-mutating effect return requires current lifecycle authority",
                ));
            }
        };
        let prior_finalization = current
            .finalization_source()
            .unwrap_or_else(|| current.implementation_source());
        let source_unchanged = transition.repository_updates.is_empty();
        let finalization_source = if source_unchanged {
            current.finalization_source().cloned()
        } else {
            Some(prior_finalization.replacing(&transition.after_source)?)
        };
        let after_authority = LifecycleBasisAuthority::new(
            current.check_policy().clone(),
            current.toolchain().clone(),
            current.configuration().clone(),
            current.implementation_source().clone(),
            finalization_source.clone(),
        );
        let result_basis = EvidenceBasis::new(
            before.revisions().to_vec(),
            before.target_impact_generation(),
            before.check_policy().clone(),
            before.toolchain().clone(),
            before.configuration().clone(),
            before.implementation_source().clone(),
            finalization_source,
        )?;
        let rebuilt = rebuild_source_effect_result(proposal, result_basis, source_unchanged)?;
        let derived_submission = crate::EffectSubmission::with_repository_spans(
            submission.outcome(),
            Some(rebuilt),
            transition.span_evidence,
        )?;
        Ok(PreparedEffectReturn {
            submission: derived_submission,
            basis_after: BasisObservation::Known(after_authority),
            repository_updates: transition.repository_updates,
        })
    }

    async fn observed_accepted_source_basis(&self, key: &ProjectKey) -> Result<crate::SourceBasis> {
        let scopes = self
            .project(key)?
            .accepted_source_basis()
            .into_iter()
            .flat_map(crate::SourceBasis::scopes)
            .cloned()
            .collect::<Vec<_>>();
        self.observed_source_basis_for(key.workspace(), &scopes)
            .await
    }

    async fn confirm_repository(
        &mut self,
        preview: RepositoryChangePreview,
        worktree: &std::path::Path,
    ) -> Result<CommandResult> {
        let worktree = match canonicalize_repository_worktree(worktree).await {
            Ok(worktree) => worktree,
            Err(error) => {
                if let Some(attachment) = self.repository_confirmation_retry(&preview, worktree)? {
                    let established_epoch = attachment.result_workspace_epoch();
                    return Ok(CommandResult::RepositoryConfirmed(
                        RepositoryConfirmed::new(established_epoch, attachment)?,
                    ));
                }
                return Err(error);
            }
        };

        if let Some(attachment) = self.repository_confirmation_retry(&preview, &worktree)? {
            let established_epoch = attachment.result_workspace_epoch();
            return Ok(CommandResult::RepositoryConfirmed(
                RepositoryConfirmed::new(established_epoch, attachment)?,
            ));
        }

        let prepared = self
            .repository_previews
            .get(&(
                preview.repository().clone(),
                preview.next_revision(),
                worktree.clone(),
            ))
            .filter(|prepared| prepared.preview == preview)
            .cloned()
            .ok_or_else(|| {
                repository_stale(
                    "repository preview is not active on this owner and must be refreshed",
                )
            })?;

        self.guard_workspace(preview.repository().workspace(), preview.guard())?;
        match (
            preview.previous_revision(),
            self.repositories.get(preview.repository()),
        ) {
            (None, None) => {}
            (Some(expected), Some(current))
                if current.attachment().current_revision() == expected => {}
            (None, Some(_)) => {
                return Err(repository_conflict(
                    "repository attachment identity already has different meaning",
                ));
            }
            (Some(_), None) | (Some(_), Some(_)) => {
                return Err(repository_stale("repository attachment revision changed"));
            }
        }

        let observation = self
            .git
            .inspect_worktree(&worktree)
            .await
            .map_err(map_git_error)?;
        let fresh = self
            .repository_preview_from_observation(preview.repository(), observation)
            .await?;
        if fresh.preview != preview
            || fresh.observation != prepared.observation
            || fresh.span_proof != prepared.span_proof
        {
            return Err(repository_stale(
                "repository observation, impact, or blocking ownership changed",
            ));
        }
        if !fresh.preview.blockers().is_empty() {
            return Err(CoreError::message(
                ErrorKind::InvalidTransition,
                Phase::Repository,
                "affected role or effect owners must return before repository confirmation",
            ));
        }

        let result_epoch = preview.guard().result_epoch()?;
        let expected = RepositoryBasis::new_with_span_proof(
            RepositoryBasisParts {
                repository: preview.repository().clone(),
                revision: preview.next_revision(),
                predecessor: preview.previous_revision(),
                established_workspace_epoch: result_epoch,
                kind: preview.kind(),
                observation: fresh.observation,
                impact: preview.impact().clone(),
                provenance: None,
            },
            fresh.span_proof,
        )?;

        self.persist_repository(expected).await?;
        self.repository_previews
            .retain(|(repository, _, _), _| repository != preview.repository());
        let attachment = self.repository(preview.repository())?.attachment().clone();
        let established_epoch = attachment.result_workspace_epoch();
        Ok(CommandResult::RepositoryConfirmed(
            RepositoryConfirmed::new(established_epoch, attachment)?,
        ))
    }

    fn repository_confirmation_retry(
        &self,
        preview: &RepositoryChangePreview,
        worktree: &std::path::Path,
    ) -> Result<Option<crate::RepositoryAttachment>> {
        let Some(ledger) = self.repositories.get(preview.repository()) else {
            return Ok(None);
        };
        let Some(established) = ledger.basis(preview.next_revision()) else {
            return Ok(None);
        };
        if established.predecessor() == preview.previous_revision()
            && established.established_workspace_epoch() == preview.guard().result_epoch()?
            && established.kind() == preview.kind()
            && &established.head_identity() == preview.head()
            && established.impact() == preview.impact()
            && established.provenance().is_none()
            && established.location().native_path().ok().as_deref() == Some(worktree)
        {
            Ok(Some(crate::RepositoryAttachment::from_basis(established)))
        } else {
            Err(CoreError::message(
                ErrorKind::Conflict,
                Phase::Repository,
                "repository confirmation identity already has different meaning",
            ))
        }
    }

    async fn observe_repository_basis(
        &self,
        basis: &RepositoryBasis,
    ) -> Result<pisct_git::RepositoryObservation> {
        let observation = self
            .git
            .inspect_worktree(basis.location().native_path()?)
            .await
            .map_err(map_git_error)?;
        if !basis.snapshot()?.matches(&observation)
            || WorktreeLocation::from_native(observation.identity().worktree_root())?
                != basis.location()
        {
            return Err(CoreError::message(
                ErrorKind::Stale,
                Phase::Repository,
                "attached repository changed and requires preview-and-adopt",
            ));
        }
        Ok(observation)
    }

    fn repository(&self, key: &RepositoryKey) -> Result<&RepositoryLedger> {
        self.repositories
            .get(key)
            .ok_or_else(|| not_found("repository is not attached"))
    }

    fn workspace_epoch(&self, workspace: &crate::WorkspaceName) -> Result<Option<WorkspaceEpoch>> {
        self.domain
            .workspace_epoch(workspace)
            .map(|anchor| {
                WorkspaceEpoch::new(anchor.epoch())
                    .map_err(|_| corrupt("persisted workspace epoch is out of range"))
            })
            .transpose()
    }

    fn workspace_guard(&self, workspace: &crate::WorkspaceName) -> Result<WorkspaceGuard> {
        Ok(match self.workspace_epoch(workspace)? {
            Some(epoch) => WorkspaceGuard::Exact(epoch),
            None => WorkspaceGuard::Absent,
        })
    }

    fn guard_workspace(
        &self,
        workspace: &crate::WorkspaceName,
        expected: WorkspaceGuard,
    ) -> Result<()> {
        if self.workspace_guard(workspace)? == expected {
            Ok(())
        } else {
            Err(repository_stale("workspace mutation epoch changed"))
        }
    }

    async fn persist_repository(&mut self, desired: RepositoryBasis) -> Result<()> {
        let prepared = crate::repository_projection::prepare_repository_update(
            &self.persistence,
            &self.domain,
            &desired,
        )?;
        let (mutation, expected) = prepared.into_parts();
        let machine_inputs = MachineInputs::from_authority(
            &self.domain,
            &self.projects,
            &self.lifecycles,
            &expected,
            self.domain.limits(),
        )?;
        let mut machine = self.machine.clone();
        machine
            .apply(machine_inputs.delta_from(&self.machine_inputs))
            .map_err(|error| {
                CoreError::with_source(
                    ErrorKind::InvalidTransition,
                    Phase::Derive,
                    "compiled coordination rules rejected the repository delta",
                    error,
                )
            })?;
        validate_machine(&machine)?;
        let rebuilt_machine = machine_inputs.machine()?;
        if machine.basis() != rebuilt_machine.basis()
            || machine.digests() != rebuilt_machine.digests()
        {
            return Err(corrupt(
                "incremental repository state differs from a complete rebuild",
            ));
        }
        let committed = self.persistence.commit(&self.domain, mutation).await?;
        let disposition = committed.disposition();
        let domain = committed.into_state();
        let rebuilt = crate::repository_projection::rebuild_repositories(&domain)?;
        let rebuilt_projects = projection::rebuild(&domain)?;
        let rebuilt_lifecycles = projection::rebuild_lifecycle(&domain, &rebuilt_projects)?;
        if let CommitDisposition::Diverged(kind) = disposition {
            let machine_inputs = MachineInputs::from_authority(
                &domain,
                &rebuilt_projects,
                &rebuilt_lifecycles,
                &rebuilt,
                domain.limits(),
            )?;
            let machine = machine_inputs.machine()?;
            self.domain = domain;
            self.projects = rebuilt_projects;
            self.lifecycles = rebuilt_lifecycles;
            self.repositories = rebuilt;
            self.machine_inputs = machine_inputs;
            self.machine = machine;
            return Err(CoreError::message(
                kind,
                Phase::Persist,
                "repository workspace CAS lost; authoritative state was reloaded",
            ));
        }
        if rebuilt != expected
            || rebuilt_projects != self.projects
            || rebuilt_lifecycles != self.lifecycles
        {
            return Err(corrupt(
                "committed repository authority differs from its prevalidated rebuild",
            ));
        }
        let committed_inputs = MachineInputs::from_authority(
            &domain,
            &rebuilt_projects,
            &rebuilt_lifecycles,
            &rebuilt,
            domain.limits(),
        )?;
        if committed_inputs != machine_inputs {
            return Err(corrupt(
                "committed repository projection changes coordination inputs",
            ));
        }
        self.domain = domain;
        self.projects = rebuilt_projects;
        self.lifecycles = rebuilt_lifecycles;
        self.repositories = rebuilt;
        self.machine_inputs = committed_inputs;
        self.machine = machine;
        Ok(())
    }

    fn project(&self, key: &ProjectKey) -> Result<&ProjectPlanning> {
        self.projects
            .get(key)
            .ok_or_else(|| not_found("project does not exist"))
    }

    fn lifecycle(&self, key: &ProjectKey) -> Result<&LifecycleState> {
        self.lifecycles
            .get(key)
            .ok_or_else(|| corrupt("project planning exists without lifecycle authority"))
    }

    fn role_record(
        &self,
        key: &ProjectKey,
        attempt: crate::RoleAttemptPath,
    ) -> Result<Option<crate::RoleAttemptRecord>> {
        Ok(self
            .lifecycle(key)?
            .to_projection(self.domain.limits())?
            .role_attempts()
            .iter()
            .find(|record| record.assignment().attempt() == attempt)
            .cloned())
    }

    fn effect_record(
        &self,
        key: &ProjectKey,
        checkout: crate::EffectCheckout,
    ) -> Result<Option<crate::EffectRecord>> {
        Ok(self
            .lifecycle(key)?
            .to_projection(self.domain.limits())?
            .effects()
            .iter()
            .find(|record| record.assignment().checkout() == checkout)
            .cloned())
    }

    fn finding_resolution(
        &self,
        key: &ProjectKey,
        finding: crate::FindingReference,
    ) -> Result<Option<crate::FindingResolution>> {
        Ok(self
            .lifecycle(key)?
            .to_projection(self.domain.limits())?
            .resolutions()
            .iter()
            .find(|resolution| resolution.finding() == finding)
            .cloned())
    }

    fn lifecycle_context(&self, key: &ProjectKey) -> Result<LifecycleContext> {
        lifecycle_context_for(
            key,
            self.project(key)?,
            &self.repositories,
            self.domain.limits(),
        )?
        .ok_or_else(|| {
            CoreError::message(
                ErrorKind::InvalidTransition,
                Phase::Derive,
                "project has neither accepted planning nor a review candidate",
            )
        })
    }

    fn current_epoch(&self, key: &ProjectKey) -> Result<ProjectEpoch> {
        self.project_epoch(key)?
            .ok_or_else(|| corrupt("project planning exists without a project epoch"))
    }

    fn project_epoch(&self, key: &ProjectKey) -> Result<Option<ProjectEpoch>> {
        self.domain
            .project_epoch(key)
            .map(|anchor| {
                ProjectEpoch::new(anchor.epoch())
                    .map_err(|_| corrupt("persisted project epoch is out of range"))
            })
            .transpose()
    }

    fn guard_epoch(&self, key: &ProjectKey, expected: ProjectEpoch) -> Result<()> {
        if self.current_epoch(key)? == expected {
            Ok(())
        } else {
            Err(stale("project mutation epoch changed"))
        }
    }

    /// Distinguishes an ordinary mutation from one exact lost-ack retry.
    ///
    /// A command's natural identity includes its expected project epoch. The
    /// immediately following epoch is therefore the only state at which the
    /// corresponding planning retry predicate may recover a prior result.
    /// Older or future epochs are stale and must not be interpreted as a
    /// retry, even if their payload happens to match retained history.
    fn retry_epoch(
        &self,
        key: &ProjectKey,
        expected: ProjectEpoch,
    ) -> Result<Option<ProjectEpoch>> {
        let current = self.current_epoch(key)?;
        if current == expected {
            return Ok(None);
        }
        if expected.checked_next() == Some(current) {
            return Ok(Some(current));
        }
        Err(stale("project mutation epoch changed"))
    }

    /// Returns the original result epoch for a mutation whose immutable
    /// planning history can prove an exact retry after arbitrary later work.
    /// The boolean distinguishes the immediately following epoch, where a
    /// mismatched natural identity is a conflict, from older stale input.
    fn retained_retry_epoch(
        &self,
        key: &ProjectKey,
        expected: ProjectEpoch,
    ) -> Result<Option<(ProjectEpoch, bool)>> {
        let current = self.current_epoch(key)?;
        if current == expected {
            return Ok(None);
        }
        let result_epoch = expected.checked_next().ok_or_else(|| {
            CoreError::message(
                ErrorKind::ResourceLimit,
                Phase::Validate,
                "project mutation epoch is exhausted",
            )
        })?;
        if current >= result_epoch {
            return Ok(Some((result_epoch, current == result_epoch)));
        }
        Err(stale("project mutation epoch changed"))
    }

    fn lifecycle_retry_epoch(
        &self,
        key: &ProjectKey,
        expected: ProjectEpoch,
        stored: Option<ProjectEpoch>,
        same_meaning: bool,
    ) -> Result<Option<ProjectEpoch>> {
        let current = self.current_epoch(key)?;
        if current == expected {
            return Ok(None);
        }
        let result_epoch = expected.checked_next().ok_or_else(|| {
            CoreError::message(
                ErrorKind::ResourceLimit,
                Phase::Validate,
                "project mutation epoch is exhausted",
            )
        })?;
        if stored == Some(result_epoch) {
            return if same_meaning {
                Ok(Some(result_epoch))
            } else {
                Err(retry_conflict())
            };
        }
        if current == result_epoch {
            Err(retry_conflict())
        } else {
            Err(stale("lifecycle mutation identity is no longer current"))
        }
    }

    fn authoritative_live_owners(&self, key: &ProjectKey) -> Vec<crate::LivePlanningOwner> {
        self.lifecycles
            .get(key)
            .into_iter()
            .flat_map(LifecycleState::live_owners)
            .map(|owner| match owner {
                crate::LiveLifecycleOwner::Role(attempt) => crate::LivePlanningOwner::role(attempt),
                crate::LiveLifecycleOwner::Effect(checkout) => {
                    crate::LivePlanningOwner::effect(checkout)
                }
            })
            .collect()
    }

    fn ensure_candidate_has_no_live_review(
        &self,
        key: &ProjectKey,
        candidate: CandidateReference,
    ) -> Result<()> {
        if self.lifecycle(key)?.has_live_candidate_owner(candidate) {
            return Err(CoreError::message(
                ErrorKind::InvalidTransition,
                Phase::Planning,
                "every live owner of candidate evidence must return before retirement",
            ));
        }
        Ok(())
    }

    fn candidate_confirmable(
        &mut self,
        key: &ProjectKey,
        candidate: CandidateReference,
    ) -> Result<bool> {
        let candidate = candidate_key(key, candidate);
        let project = machine_project_key(key);
        let rows = self
            .machine
            .query::<crate::program::coordination::candidate_confirmable::Relation>(
                &crate::program::coordination::candidate_confirmable::Pattern::default(),
            )
            .map_err(|error| {
                CoreError::with_source(
                    ErrorKind::CorruptState,
                    Phase::Derive,
                    "compiled candidate-confirmation query failed",
                    error,
                )
            })?;
        Ok(rows
            .iter()
            .any(|row| row.candidate == candidate && row.project == project))
    }

    async fn insert_project(
        &mut self,
        key: ProjectKey,
        planning: ProjectPlanning,
    ) -> Result<ProjectEpoch> {
        let lifecycle = LifecycleState::new(key.project());
        self.persist_project(key.clone(), Some(planning), Some(lifecycle), true, &[])
            .await?;
        self.current_epoch(&key)
    }

    async fn replace_project(
        &mut self,
        key: ProjectKey,
        planning: ProjectPlanning,
    ) -> Result<ProjectEpoch> {
        let lifecycle = self
            .lifecycles
            .get(&key)
            .cloned()
            .ok_or_else(|| corrupt("project planning exists without lifecycle authority"))?;
        self.persist_project(key.clone(), Some(planning), Some(lifecycle), false, &[])
            .await?;
        self.current_epoch(&key)
    }

    async fn replace_project_with_workspace(
        &mut self,
        key: ProjectKey,
        planning: ProjectPlanning,
    ) -> Result<ProjectEpoch> {
        let lifecycle = self
            .lifecycles
            .get(&key)
            .cloned()
            .ok_or_else(|| corrupt("project planning exists without lifecycle authority"))?;
        self.persist_project(key.clone(), Some(planning), Some(lifecycle), true, &[])
            .await?;
        self.current_epoch(&key)
    }

    async fn replace_lifecycle(
        &mut self,
        key: ProjectKey,
        lifecycle: LifecycleState,
    ) -> Result<ProjectEpoch> {
        let planning = self.project(&key)?.clone();
        self.persist_project(key.clone(), Some(planning), Some(lifecycle), false, &[])
            .await?;
        self.current_epoch(&key)
    }

    async fn replace_lifecycle_with_workspace(
        &mut self,
        key: ProjectKey,
        lifecycle: LifecycleState,
    ) -> Result<ProjectEpoch> {
        let planning = self.project(&key)?.clone();
        self.persist_project(key.clone(), Some(planning), Some(lifecycle), true, &[])
            .await?;
        self.current_epoch(&key)
    }

    async fn replace_authority_with_workspace(
        &mut self,
        key: ProjectKey,
        planning: ProjectPlanning,
        lifecycle: LifecycleState,
    ) -> Result<ProjectEpoch> {
        self.persist_project(key.clone(), Some(planning), Some(lifecycle), true, &[])
            .await?;
        self.current_epoch(&key)
    }

    async fn replace_lifecycle_with_repositories(
        &mut self,
        key: ProjectKey,
        lifecycle: LifecycleState,
        repository_updates: &[RepositoryBasis],
    ) -> Result<ProjectEpoch> {
        let planning = self.project(&key)?.clone();
        self.persist_project(
            key.clone(),
            Some(planning),
            Some(lifecycle),
            true,
            repository_updates,
        )
        .await?;
        self.current_epoch(&key)
    }

    async fn delete_project(&mut self, key: &ProjectKey) -> Result<()> {
        let lifecycle = self
            .lifecycles
            .get(key)
            .ok_or_else(|| corrupt("project planning exists without lifecycle authority"))?;
        if lifecycle != &LifecycleState::new(key.project()) {
            return Err(conflict(
                "a project with lifecycle authority cannot be semantically deleted",
            ));
        }
        self.persist_project(key.clone(), None, None, true, &[])
            .await
    }

    async fn persist_project(
        &mut self,
        key: ProjectKey,
        planning: Option<ProjectPlanning>,
        lifecycle: Option<LifecycleState>,
        touch_workspace: bool,
        repository_updates: &[RepositoryBasis],
    ) -> Result<()> {
        let planning = match (planning, lifecycle.as_ref()) {
            (Some(planning), Some(lifecycle)) => {
                Some(planning.with_derived_locked_prefixes(lifecycle.locked_prefixes())?)
            }
            (planning, _) => planning,
        };
        let prepared = projection::prepare_authority_project(
            &self.persistence,
            &self.domain,
            &key,
            planning.as_ref(),
            lifecycle.as_ref(),
        )?;
        let (mut mutation, expected, expected_lifecycles) = prepared.into_parts();
        let expected_repositories = if repository_updates.is_empty() {
            self.repositories.clone()
        } else {
            if repository_updates
                .iter()
                .any(|basis| basis.repository().workspace() != key.workspace())
            {
                return Err(CoreError::message(
                    ErrorKind::InvalidInput,
                    Phase::Repository,
                    "one role return cannot update repositories in another workspace",
                ));
            }
            let prepared_repositories = crate::repository_projection::prepare_repository_updates(
                &self.persistence,
                &self.domain,
                repository_updates,
            )?;
            let (repository_mutation, expected_repositories) = prepared_repositories.into_parts();
            mutation.merge(repository_mutation)?;
            expected_repositories
        };
        let machine_inputs = MachineInputs::from_authority(
            &self.domain,
            &expected,
            &expected_lifecycles,
            &expected_repositories,
            self.domain.limits(),
        )?;
        let mut machine = self.machine.clone();
        machine
            .apply(machine_inputs.delta_from(&self.machine_inputs))
            .map_err(|error| {
                CoreError::with_source(
                    ErrorKind::InvalidTransition,
                    Phase::Derive,
                    "compiled coordination rules rejected the proposed planning delta",
                    error,
                )
            })?;
        validate_machine(&machine)?;
        let rebuilt_machine = machine_inputs.machine()?;
        if machine.basis() != rebuilt_machine.basis()
            || machine.digests() != rebuilt_machine.digests()
        {
            return Err(corrupt(
                "incremental coordination state differs from a complete rebuild",
            ));
        }
        if touch_workspace {
            mutation.touch_workspace(key.workspace().clone());
        }
        mutation.touch_project(key);
        let committed = self.persistence.commit(&self.domain, mutation).await?;
        let disposition = committed.disposition();
        let domain = committed.into_state();
        let rebuilt = projection::rebuild(&domain)?;
        let rebuilt_lifecycles = projection::rebuild_lifecycle(&domain, &rebuilt)?;
        let rebuilt_repositories = crate::repository_projection::rebuild_repositories(&domain)?;
        if let CommitDisposition::Diverged(kind) = disposition {
            let authoritative_inputs = MachineInputs::from_authority(
                &domain,
                &rebuilt,
                &rebuilt_lifecycles,
                &rebuilt_repositories,
                domain.limits(),
            )?;
            let authoritative_machine = authoritative_inputs.machine()?;
            self.domain = domain;
            self.projects = rebuilt;
            self.lifecycles = rebuilt_lifecycles;
            self.repositories = rebuilt_repositories;
            self.machine_inputs = authoritative_inputs;
            self.machine = authoritative_machine;
            return Err(CoreError::message(
                kind,
                Phase::Persist,
                "project CAS lost; authoritative state was reloaded",
            ));
        }
        if rebuilt != expected {
            return Err(corrupt(
                "committed normalized planning differs from its prevalidated rebuild",
            ));
        }
        if rebuilt_lifecycles != expected_lifecycles {
            return Err(corrupt(
                "committed normalized lifecycle differs from its prevalidated rebuild",
            ));
        }
        if rebuilt_repositories != expected_repositories {
            return Err(corrupt(
                "committed repository authority differs from its prevalidated delta",
            ));
        }
        let committed_inputs = MachineInputs::from_authority(
            &domain,
            &rebuilt,
            &rebuilt_lifecycles,
            &rebuilt_repositories,
            domain.limits(),
        )?;
        if committed_inputs != machine_inputs {
            return Err(corrupt(
                "committed authority changes prevalidated coordination inputs",
            ));
        }
        self.domain = domain;
        self.projects = rebuilt;
        self.lifecycles = rebuilt_lifecycles;
        self.repositories = rebuilt_repositories;
        self.machine_inputs = committed_inputs;
        self.machine = machine;
        Ok(())
    }
}

#[derive(Clone)]
struct PreparedRepositoryChange {
    preview: RepositoryChangePreview,
    observation: pisct_git::RepositoryObservation,
    span_proof: Option<pisct_git::SpanEvidence>,
}

fn lifecycle_context_for(
    key: &ProjectKey,
    planning: &ProjectPlanning,
    repositories: &BTreeMap<RepositoryKey, RepositoryLedger>,
    limits: &crate::CoreLimits,
) -> Result<Option<LifecycleContext>> {
    if planning.accepted_revision().is_none() && planning.candidate().is_none() {
        return Ok(None);
    }
    let selected = planning
        .accepted_selection()
        .map(|(_, revision)| revision)
        .collect::<Vec<_>>();
    let impact_generations = planning
        .accepted_impact_generations()?
        .into_iter()
        .collect::<Vec<_>>();
    let git_scopes = planning
        .accepted_git_scope_allocations()
        .map(|(path, scopes)| (path, scopes.to_vec().into_boxed_slice()))
        .collect::<Vec<_>>();
    let current_source_basis = source_basis_from_repositories(
        repositories,
        key.workspace(),
        git_scopes.iter().flat_map(|(_, scopes)| scopes.iter()),
    )?;
    let dependencies = planning.accepted_dependencies().collect::<Vec<_>>();
    let lineage = planning.lineage().collect::<Vec<_>>();
    let planning_reviews = planning
        .accepted_planning_reviews()?
        .into_iter()
        .collect::<Vec<_>>();
    let candidate = planning
        .candidate()
        .map(|candidate| {
            CandidateLifecycleContext::new(
                candidate.reference(),
                candidate
                    .selection()
                    .map(|(_, revision)| revision)
                    .collect::<Vec<_>>(),
                candidate.review_package().clone(),
                limits,
            )
        })
        .transpose()?;
    let planning = crate::LifecyclePlanningContext::new(
        key.project(),
        selected,
        impact_generations,
        dependencies,
        lineage,
        planning_reviews,
        candidate,
    )
    .with_source(git_scopes, current_source_basis);
    LifecycleContext::new(planning, Vec::new(), limits).map(Some)
}

fn source_basis_from_repositories<'a>(
    repositories: &BTreeMap<RepositoryKey, RepositoryLedger>,
    workspace: &crate::WorkspaceName,
    scopes: impl IntoIterator<Item = &'a crate::GitScope>,
) -> Result<crate::SourceBasis> {
    let revisions = scopes
        .into_iter()
        .map(|scope| {
            let key = RepositoryKey::new(workspace.clone(), scope.repository().clone());
            let ledger = repositories.get(&key).ok_or_else(|| {
                CoreError::message(
                    ErrorKind::Unavailable,
                    Phase::Repository,
                    format!(
                        "repository `{}` is required by planning but is not attached",
                        scope.repository()
                    ),
                )
            })?;
            Ok(crate::SourceRevision::new(
                scope.clone(),
                ledger.effective_revision(scope)?,
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    crate::SourceBasis::new(revisions)
}

fn validate_historical_source_basis(
    repositories: &BTreeMap<RepositoryKey, RepositoryLedger>,
    workspace: &crate::WorkspaceName,
    basis: &SourceBasis,
) -> Result<()> {
    for source in basis.revisions() {
        let key = RepositoryKey::new(workspace.clone(), source.scope().repository().clone());
        repositories
            .get(&key)
            .ok_or_else(|| {
                corrupt("persisted source authority references an unattached repository")
            })?
            .validate_historical_source_revision(source)?;
    }
    Ok(())
}

fn validate_current_lifecycle_scopes(
    planning: &ProjectPlanning,
    lifecycle: &LifecycleState,
) -> Result<()> {
    let Some(accepted) = planning.accepted_source_basis() else {
        return if matches!(lifecycle.basis_state(), LifecycleBasisState::Unestablished) {
            Ok(())
        } else {
            Err(corrupt(
                "lifecycle source authority exists without accepted planning scopes",
            ))
        };
    };
    let accepted_scopes = accepted.scopes().cloned().collect::<Vec<_>>();
    let LifecycleBasisState::Current(authority) = lifecycle.basis_state() else {
        return Ok(());
    };
    if !authority
        .implementation_source()
        .scopes()
        .eq(accepted_scopes.iter())
        || authority
            .finalization_source()
            .is_some_and(|source| !source.scopes().eq(accepted_scopes.iter()))
    {
        return Err(corrupt(
            "current lifecycle source scopes differ from accepted planning scopes",
        ));
    }
    // A repository attachment can advance while retained lifecycle evidence
    // intentionally stays on its prior authority. Historical-source
    // validation proves that every cited revision existed and was effective;
    // the state machine compares that retained authority with the repository
    // projection to derive staleness. Reload must therefore validate the
    // accepted scope set here, not require the retained revision values to be
    // the latest ones.
    Ok(())
}

fn advance_source_basis_for_impact(
    before: &SourceBasis,
    next: RepositoryRevision,
    impact: &RepositoryImpact,
) -> Result<SourceBasis> {
    SourceBasis::new(
        before
            .revisions()
            .iter()
            .map(|revision| {
                SourceRevision::new(
                    revision.scope().clone(),
                    if impact.intersects(revision.scope()) {
                        next
                    } else {
                        revision.repository_revision()
                    },
                )
            })
            .collect(),
    )
}

fn merge_source_bases(
    preferred: Option<&SourceBasis>,
    fallback: &SourceBasis,
) -> Result<SourceBasis> {
    let mut revisions = fallback
        .revisions()
        .iter()
        .map(|revision| (revision.scope().clone(), revision.clone()))
        .collect::<BTreeMap<_, _>>();
    if let Some(preferred) = preferred {
        for revision in preferred.revisions() {
            revisions.insert(revision.scope().clone(), revision.clone());
        }
    }
    SourceBasis::new(revisions.into_values().collect())
}

struct PreparedRoleReturn {
    submission: RoleSubmission,
    basis_after: Option<BasisObservation>,
    repository_updates: Vec<RepositoryBasis>,
}

struct PreparedEffectReturn {
    submission: crate::EffectSubmission,
    basis_after: BasisObservation,
    repository_updates: Vec<RepositoryBasis>,
}

struct DerivedRepositoryTransition {
    repository_updates: Vec<RepositoryBasis>,
    span_evidence: Vec<RepositorySpanEvidence>,
    after_source: SourceBasis,
}

fn rebuild_source_effect_result(
    proposal: &crate::SourceEffectProposal,
    derived_basis: EvidenceBasis,
    source_unchanged: bool,
) -> Result<crate::EffectResult> {
    match proposal {
        crate::SourceEffectProposal::Finalization(finalization) => {
            if finalization.version().is_none() {
                if !source_unchanged {
                    return Err(CoreError::message(
                        ErrorKind::InvalidInput,
                        Phase::Repository,
                        "SemVer none contradicts derived finalization source changes",
                    ));
                }
            } else {
                if source_unchanged {
                    return Err(CoreError::message(
                        ErrorKind::InvalidInput,
                        Phase::Repository,
                        "SemVer transition lacks a derived finalization source change",
                    ));
                }
            }
            let verification = VerificationEvidence::new(
                finalization.verification().profile(),
                derived_basis,
                finalization.verification().identity().clone(),
            )?;
            Ok(crate::EffectResult::Finalization(
                crate::FinalizationEvidence::new(
                    verification,
                    finalization.version().clone(),
                    finalization.manifests().clone(),
                )?,
            ))
        }
        crate::SourceEffectProposal::Generation(generation) => Ok(crate::EffectResult::Generation(
            crate::GenerationEvidence::new(derived_basis, generation.snapshot().clone()),
        )),
    }
}

fn assignment_owns_source_mutation(assignment: &RoleAssignment) -> bool {
    action_owns_source_mutation(assignment.action())
}

fn action_owns_source_mutation(action: crate::ActionKind) -> bool {
    crate::workflow::known_action_spec(action).is_some_and(|spec| {
        spec.executor() == crate::ExecutorKind::Worker
            && spec.basis_transition()
                == crate::workflow::BasisTransitionPolicy::ImplementationSource
    })
}

fn source_mutation_transition(
    action: crate::ActionKind,
) -> Option<crate::workflow::BasisTransitionPolicy> {
    crate::workflow::known_action_spec(action)
        .map(|spec| spec.basis_transition())
        .filter(|transition| *transition != crate::workflow::BasisTransitionPolicy::ReadOnly)
}

fn assignment_physically_owns_repository(
    assignment: &RoleAssignment,
    repository: &RepositoryKey,
) -> bool {
    if !assignment_owns_source_mutation(assignment) {
        return false;
    }
    matches!(
        assignment.evidence(),
        AssignmentEvidence::Lifecycle(package)
            if package
                .repository_spans()
                .iter()
                .any(|span| span.repository() == repository)
    )
}

fn effect_physically_owns_repository(
    assignment: &crate::EffectAssignment,
    repository: &RepositoryKey,
) -> bool {
    crate::workflow::known_action_spec(assignment.action()).is_some_and(|spec| {
        spec.basis_transition() != crate::workflow::BasisTransitionPolicy::ReadOnly
            && assignment
                .evidence()
                .repository_spans()
                .iter()
                .any(|span| span.repository() == repository)
    })
}

fn assignment_evidence_intersects(
    evidence: &AssignmentEvidence,
    repository: &RepositoryKey,
    impact: &RepositoryImpact,
) -> bool {
    match evidence {
        AssignmentEvidence::Candidate(candidate) => {
            source_basis_intersects(
                candidate.package().before_source_basis(),
                repository,
                impact,
            ) || source_basis_intersects(candidate.package().source_basis(), repository, impact)
        }
        AssignmentEvidence::Lifecycle(package) => {
            evidence_basis_intersects(package.basis(), repository, impact)
        }
        AssignmentEvidence::SourceReview(review) => {
            assignment_evidence_intersects(review.frozen(), repository, impact)
        }
    }
}

fn evidence_basis_intersects(
    evidence: &EvidenceBasis,
    repository: &RepositoryKey,
    impact: &RepositoryImpact,
) -> bool {
    source_basis_intersects(evidence.implementation_source(), repository, impact)
        || evidence
            .finalization_source()
            .is_some_and(|basis| source_basis_intersects(basis, repository, impact))
}

fn source_basis_intersects(
    basis: &SourceBasis,
    repository: &RepositoryKey,
    impact: &RepositoryImpact,
) -> bool {
    basis.revisions().iter().any(|revision| {
        revision.scope().repository() == repository.repository()
            && impact.intersects(revision.scope())
    })
}

fn reject_caller_repository_spans(submission: &RoleSubmission) -> Result<()> {
    if matches!(
        submission,
        RoleSubmission::Implementation(outcome) if !outcome.repository_spans().is_empty()
    ) {
        Err(CoreError::message(
            ErrorKind::InvalidInput,
            Phase::Repository,
            "repository span evidence is derived by the core and cannot be caller-authored",
        ))
    } else {
        Ok(())
    }
}

fn role_submission_retry_matches(
    record: &crate::RoleAttemptRecord,
    caller: &RoleSubmission,
) -> bool {
    if reject_caller_repository_spans(caller).is_err() {
        return false;
    }
    if record.submission() == Some(caller) {
        return true;
    }
    let Some(stored_submission) = record.submission() else {
        return false;
    };
    if !role_submission_semantically_accepted(Some(caller)) {
        return stored_submission == caller
            && match record.assignment().evidence() {
                AssignmentEvidence::Lifecycle(_) => {
                    record.basis_after() == Some(&BasisObservation::Unknown)
                }
                AssignmentEvidence::Candidate(_) | AssignmentEvidence::SourceReview(_) => {
                    record.basis_after().is_none()
                }
            };
    }
    let (
        RoleSubmission::Implementation(stored),
        RoleSubmission::Implementation(caller),
        AssignmentEvidence::Lifecycle(package),
    ) = (stored_submission, caller, record.assignment().evidence())
    else {
        return false;
    };
    if !assignment_owns_source_mutation(record.assignment())
        || caller.status() != ImplementationStatus::Completed
        || stored.status() != caller.status()
        || stored.attempt() != caller.attempt()
    {
        return false;
    }
    let (Some(stored_verification), Some(caller_verification)) =
        (stored.verification(), caller.verification())
    else {
        return false;
    };
    caller_verification.basis() == package.basis()
        && stored_verification.profile() == caller_verification.profile()
        && stored_verification.identity() == caller_verification.identity()
        && evidence_basis_static_parts_match(
            stored_verification.basis(),
            caller_verification.basis(),
        )
}

fn effect_submission_retry_matches(
    record: &crate::EffectRecord,
    caller: &crate::EffectSubmission,
) -> bool {
    let Some(stored) = record.submission() else {
        return false;
    };
    if !effect_submission_semantically_accepted(Some(caller)) {
        return stored == caller && record.basis_after() == Some(&BasisObservation::Unknown);
    }
    if source_mutation_transition(record.assignment().action()).is_none() {
        return stored == caller;
    }
    if !caller.repository_spans().is_empty() || stored.outcome() != caller.outcome() {
        return false;
    }
    if !effect_proposal_matches_frozen_basis(
        record.assignment().evidence().basis(),
        caller.proposal(),
    ) {
        return false;
    }
    match (stored.result(), caller.proposal()) {
        (Some(stored), Some(caller)) => effect_proposal_matches_result(stored, caller),
        _ => false,
    }
}

fn effect_proposal_matches_frozen_basis(
    frozen: &EvidenceBasis,
    proposal: Option<&crate::SourceEffectProposal>,
) -> bool {
    proposal.is_some_and(|proposal| proposal.basis() == frozen)
}

fn effect_proposal_matches_result(
    stored: &crate::EffectResult,
    caller: &crate::SourceEffectProposal,
) -> bool {
    match (stored, caller) {
        (
            crate::EffectResult::Finalization(stored),
            crate::SourceEffectProposal::Finalization(caller),
        ) => {
            stored.version() == caller.version()
                && stored.manifests() == caller.manifests()
                && stored.verification().profile() == caller.verification().profile()
                && stored.verification().identity() == caller.verification().identity()
                && evidence_basis_non_source_parts_match(
                    stored.verification().basis(),
                    caller.verification().basis(),
                )
                && stored.verification().basis().implementation_source()
                    == caller.verification().basis().implementation_source()
        }
        (
            crate::EffectResult::Generation(stored),
            crate::SourceEffectProposal::Generation(caller),
        ) => {
            stored.snapshot() == caller.snapshot()
                && evidence_basis_non_source_parts_match(stored.basis(), caller.basis())
                && stored.basis().implementation_source() == caller.basis().implementation_source()
        }
        _ => false,
    }
}

fn evidence_basis_static_parts_match(left: &EvidenceBasis, right: &EvidenceBasis) -> bool {
    left.revisions() == right.revisions()
        && left.target_impact_generation() == right.target_impact_generation()
        && left.check_policy() == right.check_policy()
        && left.toolchain() == right.toolchain()
        && left.configuration() == right.configuration()
        && left.finalization_source() == right.finalization_source()
}

fn evidence_basis_non_source_parts_match(left: &EvidenceBasis, right: &EvidenceBasis) -> bool {
    left.revisions() == right.revisions()
        && left.target_impact_generation() == right.target_impact_generation()
        && left.check_policy() == right.check_policy()
        && left.toolchain() == right.toolchain()
        && left.configuration() == right.configuration()
}

fn observation_matches_span(
    observation: &pisct_git::RepositoryObservation,
    basis: &pisct_git::SpanBasis,
    evidence: &pisct_git::SpanEvidence,
) -> bool {
    observation.identity() == evidence.identity()
        && evidence.identity() == basis.identity()
        && observation.head().reference() == evidence.reference()
        && observation.head().commit() == evidence.head()
        && observation.head().tree() == evidence.head_tree()
        && observation.status() == basis.baseline_status()
        && evidence.scope() == basis.scope()
}

fn span_changed_paths(evidence: &pisct_git::SpanEvidence) -> Result<crate::RepositoryPaths> {
    let paths = evidence
        .commits()
        .iter()
        .flat_map(|commit| commit.parent_diffs())
        .flat_map(|diff| diff.changes())
        .map(|change| change.path().clone())
        .collect::<BTreeSet<_>>();
    if paths.is_empty() {
        return Err(CoreError::message(
            ErrorKind::InvalidTransition,
            Phase::Repository,
            "completed source-mutating span contains no changed repository paths",
        ));
    }
    crate::RepositoryPaths::new(paths.into_iter().collect())
}

enum Request {
    Command {
        command: Box<Command>,
        response: oneshot::Sender<Result<CommandResult>>,
    },
    Query {
        query: Query,
        response: oneshot::Sender<Result<QueryResult>>,
    },
}

impl Request {
    fn reject_fail_closed(self) {
        match self {
            Self::Command { response, .. } => {
                let _ = response.send(Err(owner_unavailable()));
            }
            Self::Query { response, .. } => {
                let _ = response.send(Err(owner_unavailable()));
            }
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct MachineInputs {
    basis: MachineSourceBasis,
    candidates: BTreeSet<crate::program::coordination::candidate_declared::Row>,
    candidate_bases: BTreeSet<crate::program::coordination::candidate_basis::Row>,
    candidate_basis_complete: BTreeSet<crate::program::coordination::candidate_basis_complete::Row>,
    candidate_effects: BTreeSet<crate::program::coordination::candidate_affects::Row>,
    lifecycle_facts: BTreeMap<ProjectKey, crate::lifecycle::LifecycleMachineFacts>,
}

fn validate_repository_span_bijection(
    lifecycles: &BTreeMap<ProjectKey, LifecycleState>,
    repositories: &BTreeMap<RepositoryKey, RepositoryLedger>,
) -> Result<()> {
    let mut claimed = BTreeSet::<(RepositoryKey, RepositoryRevision)>::new();

    for (project, lifecycle) in lifecycles {
        for record in lifecycle.role_attempts() {
            for assignment in record.assignment().repository_spans() {
                if assignment.repository().workspace() != project.workspace() {
                    return Err(corrupt(
                        "worker repository assignment belongs to another workspace",
                    ));
                }
                repositories
                    .get(assignment.repository())
                    .ok_or_else(|| {
                        corrupt("worker repository assignment references a missing ledger")
                    })?
                    .validate_assignment_span(assignment)?;
            }
            let Some(RoleSubmission::Implementation(outcome)) = record.submission() else {
                continue;
            };
            if outcome.status() != ImplementationStatus::Completed {
                if !outcome.repository_spans().is_empty() {
                    return Err(corrupt(
                        "a non-completed worker outcome claims adopted repository spans",
                    ));
                }
                continue;
            }
            let AssignmentEvidence::Lifecycle(package) = record.assignment().evidence() else {
                if outcome.repository_spans().is_empty() {
                    continue;
                }
                return Err(corrupt(
                    "completed worker repository spans lack lifecycle assignment evidence",
                ));
            };
            for evidence in outcome.repository_spans() {
                if evidence.repository().workspace() != project.workspace() {
                    return Err(corrupt(
                        "worker repository span belongs to another workspace",
                    ));
                }
                let assignment = package
                    .repository_spans()
                    .iter()
                    .find(|basis| basis.repository() == evidence.repository())
                    .ok_or_else(|| {
                        corrupt("worker repository evidence has no matching frozen assignment span")
                    })?;
                let ledger = repositories.get(evidence.repository()).ok_or_else(|| {
                    corrupt("worker repository evidence references a missing repository ledger")
                })?;
                let adopted = ledger
                    .history()
                    .iter()
                    .filter(|basis| {
                        basis.provenance()
                            == Some(RepositoryChangeProvenance::Role(
                                record.assignment().attempt(),
                            ))
                    })
                    .collect::<Vec<_>>();
                let [adopted] = adopted.as_slice() else {
                    return Err(corrupt(
                        "worker repository evidence must claim exactly one adopted basis",
                    ));
                };
                ledger.validate_role_span(assignment, evidence, record.assignment().attempt())?;
                if !claimed.insert((evidence.repository().clone(), adopted.revision())) {
                    return Err(corrupt(
                        "an adopted repository basis is claimed by multiple worker spans",
                    ));
                }
            }
        }
        for record in lifecycle.effects() {
            for assignment in record.assignment().repository_spans() {
                if assignment.repository().workspace() != project.workspace() {
                    return Err(corrupt(
                        "effect repository assignment belongs to another workspace",
                    ));
                }
                repositories
                    .get(assignment.repository())
                    .ok_or_else(|| {
                        corrupt("effect repository assignment references a missing ledger")
                    })?
                    .validate_assignment_span(assignment)?;
            }
            let Some(submission) = record.submission() else {
                continue;
            };
            for evidence in submission.repository_spans() {
                if evidence.repository().workspace() != project.workspace() {
                    return Err(corrupt(
                        "effect repository span belongs to another workspace",
                    ));
                }
                let assignment = record
                    .assignment()
                    .evidence()
                    .repository_spans()
                    .iter()
                    .find(|basis| basis.repository() == evidence.repository())
                    .ok_or_else(|| {
                        corrupt("effect repository evidence has no frozen assignment span")
                    })?;
                let ledger = repositories.get(evidence.repository()).ok_or_else(|| {
                    corrupt("effect repository evidence references a missing ledger")
                })?;
                let adopted = ledger
                    .history()
                    .iter()
                    .filter(|basis| {
                        basis.provenance()
                            == Some(RepositoryChangeProvenance::Effect(
                                record.assignment().checkout(),
                            ))
                    })
                    .collect::<Vec<_>>();
                let [adopted] = adopted.as_slice() else {
                    return Err(corrupt(
                        "effect repository evidence must claim exactly one adopted basis",
                    ));
                };
                ledger.validate_effect_span(
                    assignment,
                    evidence,
                    record.assignment().checkout(),
                )?;
                if !claimed.insert((evidence.repository().clone(), adopted.revision())) {
                    return Err(corrupt(
                        "an adopted repository basis is claimed by multiple spans",
                    ));
                }
            }
        }
    }

    for (repository, ledger) in repositories {
        for basis in ledger.history() {
            if basis.provenance().is_some()
                && !claimed.contains(&(repository.clone(), basis.revision()))
            {
                return Err(corrupt(
                    "an owner-provenanced repository basis has no matching lifecycle span",
                ));
            }
        }
    }
    Ok(())
}

impl MachineInputs {
    fn from_authority(
        domain: &DomainState,
        projects: &BTreeMap<ProjectKey, ProjectPlanning>,
        lifecycles: &BTreeMap<ProjectKey, LifecycleState>,
        repositories: &BTreeMap<RepositoryKey, RepositoryLedger>,
        limits: &crate::CoreLimits,
    ) -> Result<Self> {
        use crate::program::coordination;

        if projects.keys().ne(lifecycles.keys()) {
            return Err(corrupt(
                "planning and lifecycle projections have different project identities",
            ));
        }
        projection::validate_lifecycle_basis_history_sources(domain, repositories)?;
        validate_repository_span_bijection(lifecycles, repositories)?;
        let mut inputs = Self {
            basis: MachineSourceBasis::from_bytes(&[]),
            candidates: BTreeSet::new(),
            candidate_bases: BTreeSet::new(),
            candidate_basis_complete: BTreeSet::new(),
            candidate_effects: BTreeSet::new(),
            lifecycle_facts: BTreeMap::new(),
        };
        for (key, planning) in projects {
            for basis in planning.persisted_source_bases() {
                validate_historical_source_basis(repositories, key.workspace(), basis)?;
            }
            let accepted_selection = planning.accepted_selection().collect::<Vec<_>>();
            if let Some(candidate) = planning.candidate() {
                let candidate_key = candidate_key(key, candidate.reference());
                inputs
                    .candidates
                    .insert(coordination::candidate_declared::Row {
                        candidate: candidate_key.clone(),
                        project: machine_project_key(key),
                    });
                inputs.candidate_basis_complete.insert(
                    coordination::candidate_basis_complete::Row {
                        candidate: candidate_key.clone(),
                    },
                );
                if let Some(basis) = candidate.basis() {
                    inputs
                        .candidate_bases
                        .insert(coordination::candidate_basis::Row {
                            candidate: candidate_key.clone(),
                            path: crate::lifecycle::machine_planning_revision_key(key),
                            revision: u64::from(basis.get()),
                        });
                }
                let impact_universe = accepted_selection
                    .iter()
                    .map(|(path, _)| *path)
                    .chain(candidate.selection().map(|(path, _)| path))
                    .collect::<BTreeSet<_>>();
                for overlap in
                    expanded_candidate_impact(candidate.delta().affected(), &impact_universe)
                {
                    inputs
                        .candidate_effects
                        .insert(coordination::candidate_affects::Row {
                            candidate: candidate_key.clone(),
                            path: crate::lifecycle::machine_selected_path_key(key, overlap),
                        });
                }
            }
            let lifecycle = lifecycles
                .get(key)
                .expect("matching lifecycle key was checked above");
            for basis in lifecycle.persisted_source_bases() {
                validate_historical_source_basis(repositories, key.workspace(), basis)?;
            }
            validate_current_lifecycle_scopes(planning, lifecycle)?;
            let candidate_packages = planning
                .candidate()
                .into_iter()
                .chain(
                    planning
                        .history()
                        .iter()
                        .map(crate::CandidateHistory::candidate),
                )
                .map(|candidate| (candidate.reference(), candidate.review_package().clone()))
                .collect::<BTreeMap<_, _>>();
            let immutable_revisions = planning
                .immutable_document_revisions()
                .collect::<BTreeSet<_>>();
            match lifecycle_context_for(key, planning, repositories, limits)? {
                Some(context) => {
                    lifecycle.validate_against_context(
                        key,
                        &context,
                        &candidate_packages,
                        &immutable_revisions,
                        limits,
                    )?;
                    inputs
                        .lifecycle_facts
                        .insert(key.clone(), lifecycle.machine_facts(key, &context)?);
                }
                None if lifecycle == &LifecycleState::new(key.project()) => {}
                None => {
                    let context =
                        LifecycleContext::history_only(key.project(), Vec::new(), limits)?;
                    lifecycle.validate_against_context(
                        key,
                        &context,
                        &candidate_packages,
                        &immutable_revisions,
                        limits,
                    )?;
                    inputs
                        .lifecycle_facts
                        .insert(key.clone(), lifecycle.machine_facts(key, &context)?);
                }
            }
        }
        let mut basis = Vec::new();
        frame_machine_relation::<coordination::candidate_declared::Relation>(
            &mut basis,
            &inputs.candidates,
        );
        frame_machine_relation::<coordination::candidate_basis::Relation>(
            &mut basis,
            &inputs.candidate_bases,
        );
        frame_machine_relation::<coordination::candidate_basis_complete::Relation>(
            &mut basis,
            &inputs.candidate_basis_complete,
        );
        frame_machine_relation::<coordination::candidate_affects::Relation>(
            &mut basis,
            &inputs.candidate_effects,
        );
        for facts in inputs.lifecycle_facts.values() {
            facts.append_canonical_frame(&mut basis);
        }
        inputs.basis = MachineSourceBasis::from_bytes(&basis);
        Ok(inputs)
    }

    fn machine(&self) -> Result<crate::program::coordination::Machine> {
        use crate::program::coordination;

        let mut snapshot = coordination::Snapshot::new(self.basis);
        for row in &self.candidates {
            snapshot.insert::<coordination::candidate_declared::Relation>(row.clone());
        }
        for row in &self.candidate_bases {
            snapshot.insert::<coordination::candidate_basis::Relation>(row.clone());
        }
        for row in &self.candidate_basis_complete {
            snapshot.insert::<coordination::candidate_basis_complete::Relation>(row.clone());
        }
        for row in &self.candidate_effects {
            snapshot.insert::<coordination::candidate_affects::Relation>(row.clone());
        }
        for facts in self.lifecycle_facts.values() {
            facts.insert_into(&mut snapshot);
        }
        let machine = coordination::Machine::from_snapshot(snapshot).map_err(|error| {
            CoreError::with_source(
                ErrorKind::CorruptState,
                Phase::Derive,
                "compiled coordination rules rejected authoritative planning",
                error,
            )
        })?;
        validate_machine(&machine)?;
        Ok(machine)
    }

    fn delta_from(&self, previous: &Self) -> crate::program::coordination::Delta {
        use crate::program::coordination;

        let mut delta = coordination::Delta::between(previous.basis, self.basis);
        apply_set_delta::<coordination::candidate_declared::Relation>(
            &mut delta,
            &previous.candidates,
            &self.candidates,
        );
        apply_set_delta::<coordination::candidate_basis::Relation>(
            &mut delta,
            &previous.candidate_bases,
            &self.candidate_bases,
        );
        apply_set_delta::<coordination::candidate_basis_complete::Relation>(
            &mut delta,
            &previous.candidate_basis_complete,
            &self.candidate_basis_complete,
        );
        apply_set_delta::<coordination::candidate_affects::Relation>(
            &mut delta,
            &previous.candidate_effects,
            &self.candidate_effects,
        );
        for key in previous
            .lifecycle_facts
            .keys()
            .chain(self.lifecycle_facts.keys())
            .collect::<BTreeSet<_>>()
        {
            crate::lifecycle::LifecycleMachineFacts::apply_optional_delta(
                previous.lifecycle_facts.get(key),
                self.lifecycle_facts.get(key),
                &mut delta,
            );
        }
        delta
    }
}

fn expanded_candidate_impact(
    affected: &[crate::PlanningPath],
    selected_paths: &BTreeSet<crate::PlanningPath>,
) -> BTreeSet<crate::PlanningPath> {
    selected_paths
        .iter()
        .copied()
        .filter(|selected| {
            affected.iter().copied().any(|changed| {
                *selected == changed
                    || selected.is_descendant_of(changed)
                    || changed.is_descendant_of(*selected)
            })
        })
        .collect()
}

fn frame_machine_relation<R>(basis: &mut Vec<u8>, rows: &BTreeSet<R::Row>)
where
    R: pisct_state_machine::InputRelation<Program = crate::program::coordination::Program>,
    R::Row: Clone + Ord,
{
    use pisct_state_machine::{StateRow, Value};

    basis.extend_from_slice(&R::ID.value().to_be_bytes());
    basis.extend_from_slice(&(rows.len() as u64).to_be_bytes());
    for row in rows {
        let encoded = Value::Tuple(row.clone().into_values()).encode();
        basis.extend_from_slice(&(encoded.len() as u64).to_be_bytes());
        basis.extend_from_slice(&encoded);
    }
}

fn apply_set_delta<R>(
    delta: &mut crate::program::coordination::Delta,
    previous: &BTreeSet<R::Row>,
    next: &BTreeSet<R::Row>,
) where
    R: pisct_state_machine::InputRelation<Program = crate::program::coordination::Program>,
    R::Row: Clone + Ord,
{
    for row in previous.difference(next) {
        delta.retract::<R>(row.clone());
    }
    for row in next.difference(previous) {
        delta.insert::<R>(row.clone());
    }
}

fn validate_machine(machine: &crate::program::coordination::Machine) -> Result<()> {
    use crate::program::coordination;
    if !machine
        .query::<coordination::invalid_action_cycle::Relation>(
            &coordination::invalid_action_cycle::Pattern::default(),
        )
        .map_err(|error| {
            CoreError::with_source(
                ErrorKind::CorruptState,
                Phase::Derive,
                "compiled workflow-cycle query failed",
                error,
            )
        })?
        .is_empty()
    {
        return Err(CoreError::message(
            ErrorKind::InvalidTransition,
            Phase::Derive,
            "proposed coordination state contains a workflow cycle",
        ));
    }
    Ok(())
}

fn machine_project_key(key: &ProjectKey) -> crate::program::coordination::ProjectKey {
    crate::program::coordination::ProjectKey(format!("{}/{}", key.workspace(), key.project()))
}

fn candidate_key(
    key: &ProjectKey,
    candidate: CandidateReference,
) -> crate::program::coordination::CandidateKey {
    crate::program::coordination::CandidateKey(format!(
        "{}/{}/V{:02}",
        key.workspace(),
        candidate.project(),
        candidate.revision().get()
    ))
}

const fn is_fatal(kind: ErrorKind) -> bool {
    matches!(
        kind,
        ErrorKind::CommitOutcomeUnknown | ErrorKind::CorruptState
    )
}

fn guard_repository_revision(
    attachment: &crate::RepositoryAttachment,
    expected: RepositoryRevision,
) -> Result<()> {
    if attachment.current_revision() == expected {
        Ok(())
    } else {
        Err(CoreError::message(
            ErrorKind::Stale,
            Phase::Repository,
            "repository logical revision changed",
        ))
    }
}

fn map_git_error(error: GitError) -> CoreError {
    let kind = match error.kind() {
        pisct_git::ErrorKind::InvalidInput => ErrorKind::InvalidInput,
        pisct_git::ErrorKind::Unsupported => ErrorKind::Unsupported,
        pisct_git::ErrorKind::NotFound => ErrorKind::NotFound,
        pisct_git::ErrorKind::IdentityChanged | pisct_git::ErrorKind::Unstable => ErrorKind::Stale,
        pisct_git::ErrorKind::ResourceLimit => ErrorKind::ResourceLimit,
        pisct_git::ErrorKind::Backend => ErrorKind::Repository,
        pisct_git::ErrorKind::Cancelled => ErrorKind::Cancelled,
        pisct_git::ErrorKind::Shutdown => ErrorKind::Shutdown,
        _ => ErrorKind::Repository,
    };
    let message = format!("passive Git operation failed during {:?}", error.phase());
    CoreError::with_source(kind, Phase::Repository, message, error)
}

async fn canonicalize_repository_worktree(
    worktree: &std::path::Path,
) -> Result<std::path::PathBuf> {
    let worktree = worktree.to_path_buf();
    tokio::task::spawn_blocking(move || std::fs::canonicalize(worktree))
        .await
        .map_err(|error| {
            CoreError::with_source(
                if error.is_panic() {
                    ErrorKind::Panic
                } else {
                    ErrorKind::Cancelled
                },
                Phase::Repository,
                "repository worktree canonicalization task did not complete",
                error,
            )
        })?
        .map_err(|error| {
            let kind = if error.kind() == std::io::ErrorKind::NotFound {
                ErrorKind::NotFound
            } else {
                ErrorKind::Repository
            };
            CoreError::with_source(
                kind,
                Phase::Repository,
                "repository worktree could not be canonicalized",
                error,
            )
        })
}

fn repository_conflict(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::Conflict, Phase::Repository, message)
}

fn repository_stale(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::Stale, Phase::Repository, message)
}

fn invalid(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::InvalidInput, Phase::Normalize, message)
}

fn not_found(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::NotFound, Phase::Query, message)
}

fn conflict(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::Conflict, Phase::Planning, message)
}

fn retry_conflict() -> CoreError {
    conflict("project mutation identity already has different meaning")
}

fn retry_miss(immediate: bool) -> CoreError {
    if immediate {
        retry_conflict()
    } else {
        stale("project mutation identity is no longer current")
    }
}

fn stale(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::Stale, Phase::Validate, message)
}

fn corrupt(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::CorruptState, Phase::Decode, message)
}

fn shutdown_error() -> CoreError {
    CoreError::message(
        ErrorKind::Shutdown,
        Phase::Admission,
        "core admission is closed",
    )
}

fn owner_unavailable() -> CoreError {
    CoreError::message(
        ErrorKind::Unavailable,
        Phase::Admission,
        "core owner is not serving",
    )
}

#[cfg(test)]
#[path = "actor_tests/mod.rs"]
mod tests;
