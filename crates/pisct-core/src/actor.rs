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

#[cfg(test)]
fn project_git_scope_union(planning: &ProjectPlanning) -> Vec<crate::GitScope> {
    // A candidate may retain accepted scopes unchanged. Planning exposes
    // both sets for impact discovery, so canonicalize their union before
    // constructing the exact source basis.
    planning
        .git_scopes()
        .cloned()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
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
mod tests {
    use super::*;
    use std::process::Command as ProcessCommand;

    use pisct_git::{BlobRequirement, GitLimits, RepoPath, SymlinkPolicy};

    use crate::{
        AbandonCandidate, AcceptedPlanningQuery, AttemptNumber, ClauseNumber, ConfirmCandidate,
        CreateProjectDraft, DeleteDraftProject, DocumentSection, DraftEntity, DraftPlan, Heading,
        MarkdownBody, PlanningDocument, ProjectPath, PublishDraft, PublishedClauseQuery,
        ReplaceDraft, RepositoryName, WorkspaceName,
        api::{
            ConfirmRepository, RepositoryBlobQuery, RepositoryFileReferenceQuery,
            RepositoryPreviewQuery,
        },
    };

    async fn owner() -> (tempfile::TempDir, CoreOwner) {
        let directory = tempfile::tempdir().expect("temporary directory");
        let database = Database::open(directory.path().join("core.db"))
            .await
            .expect("database");
        let git = GitRuntime::new(GitLimits::default()).expect("git runtime");
        let owner = CoreOwner::open(database, git, CoreConfig::default())
            .await
            .expect("core owner");
        (directory, owner)
    }

    fn repository() -> tempfile::TempDir {
        let directory = tempfile::tempdir().expect("temporary repository");
        git(directory.path(), &["init", "-q"]);
        std::fs::write(directory.path().join("tracked.txt"), b"tracked\n")
            .expect("write tracked fixture");
        std::fs::write(directory.path().join("other.txt"), b"other\n")
            .expect("write disjoint fixture");
        git(directory.path(), &["add", "tracked.txt", "other.txt"]);
        git(
            directory.path(),
            &[
                "-c",
                "user.name=PISCT Test",
                "-c",
                "user.email=pisct@example.invalid",
                "commit",
                "-q",
                "-m",
                "fixture",
            ],
        );
        directory
    }

    fn repository_key() -> RepositoryKey {
        RepositoryKey::new(
            WorkspaceName::new("workspace").expect("workspace"),
            RepositoryName::new("source").expect("repository"),
        )
    }

    fn repository_path(directory: &tempfile::TempDir) -> std::path::PathBuf {
        std::fs::canonicalize(directory.path()).expect("canonical repository path")
    }

    fn commit_all(repository: &std::path::Path, message: &str) {
        git(repository, &["add", "-A"]);
        git(
            repository,
            &[
                "-c",
                "user.name=PISCT Test",
                "-c",
                "user.email=pisct@example.invalid",
                "commit",
                "-q",
                "-m",
                message,
            ],
        );
    }

    fn git(repository: &std::path::Path, arguments: &[&str]) {
        let output = ProcessCommand::new("git")
            .current_dir(repository)
            .args(arguments)
            .output()
            .expect("run Git fixture command");
        assert!(
            output.status.success(),
            "Git fixture failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn missing_query() -> Query {
        Query::Project(crate::ProjectQuery::new(ProjectKey::new(
            WorkspaceName::new("workspace").expect("workspace"),
            "P01".parse().expect("project"),
        )))
    }

    fn draft_command() -> (ProjectKey, Command) {
        draft_command_with_body("Exact scope.")
    }

    fn draft_command_with_body(body: &str) -> (ProjectKey, Command) {
        project_draft_command("workspace", "P01", body)
    }

    fn project_draft_command(
        workspace: &str,
        project_code: &str,
        body: &str,
    ) -> (ProjectKey, Command) {
        let project = ProjectKey::new(
            WorkspaceName::new(workspace).expect("workspace"),
            project_code.parse::<ProjectPath>().expect("project"),
        );
        let plan = draft_plan(&project, body);
        let command = Command::CreateProjectDraft(
            CreateProjectDraft::new(project.clone(), plan).expect("valid create request"),
        );
        (project, command)
    }

    fn draft_plan(project: &ProjectKey, body: &str) -> DraftPlan {
        let document = PlanningDocument::new(
            Heading::new("Project").expect("title"),
            vec![DocumentSection::new(
                Heading::new("Scope").expect("heading"),
                MarkdownBody::new(body).expect("body"),
                Vec::new(),
            )],
            &crate::CoreLimits::default(),
        )
        .expect("document");
        DraftPlan::new(
            project.project(),
            vec![DraftEntity::new(project.project().into(), document)],
            Vec::new(),
            Vec::new(),
            Vec::new(),
            &crate::CoreLimits::default(),
        )
        .expect("draft plan")
    }

    fn scoped_draft_plan(
        project: &ProjectKey,
        body: &str,
        scopes: Vec<crate::GitScope>,
    ) -> DraftPlan {
        let document = PlanningDocument::new(
            Heading::new("Project").expect("title"),
            vec![DocumentSection::new(
                Heading::new("Scope").expect("heading"),
                MarkdownBody::new(body).expect("body"),
                Vec::new(),
            )],
            &crate::CoreLimits::default(),
        )
        .expect("document");
        DraftPlan::new(
            project.project(),
            vec![
                DraftEntity::scoped(project.project().into(), document, scopes)
                    .expect("scoped project"),
            ],
            Vec::new(),
            Vec::new(),
            Vec::new(),
            &crate::CoreLimits::default(),
        )
        .expect("scoped draft plan")
    }

    fn single_task_scoped_draft_plan(
        project: &ProjectKey,
        scope: crate::GitScope,
    ) -> (DraftPlan, crate::PlanningPath) {
        let paths = [
            project.project().into(),
            "P01/I01".parse().expect("initiative path"),
            "P01/I01/S01".parse().expect("sequence path"),
            "P01/I01/S01/C01".parse().expect("cycle path"),
            "P01/I01/S01/C01/T01".parse().expect("task path"),
        ];
        let document = |path: crate::PlanningPath| {
            PlanningDocument::new(
                Heading::new(format!("{path} plan")).expect("title"),
                vec![DocumentSection::new(
                    Heading::new("Intent").expect("heading"),
                    MarkdownBody::new(format!("Exercise `{path}`.")).expect("body"),
                    Vec::new(),
                )],
                &crate::CoreLimits::default(),
            )
            .expect("planning document")
        };
        let mut entities = paths
            .iter()
            .copied()
            .map(|path| DraftEntity::new(path, document(path)))
            .collect::<Vec<_>>();
        let task = *paths.last().expect("task path");
        *entities.last_mut().expect("task entity") =
            DraftEntity::scoped(task, document(task), vec![scope]).expect("task scope");
        (
            DraftPlan::new(
                project.project(),
                entities,
                Vec::new(),
                Vec::new(),
                Vec::new(),
                &crate::CoreLimits::default(),
            )
            .expect("single-task plan"),
            task,
        )
    }

    async fn accept_draft_through_handle(
        handle: &CoreHandle,
        project: &ProjectKey,
        epoch: ProjectEpoch,
        draft: crate::DraftRevision,
    ) -> crate::CandidateConfirmed {
        let CommandResult::CandidatePublished(published) = handle
            .command(Command::PublishDraft(
                PublishDraft::new(project.clone(), epoch, draft, None, None)
                    .expect("publication request"),
            ))
            .await
            .expect("publish candidate")
        else {
            panic!("unexpected publication result");
        };
        let CommandResult::RoleCheckedOut(checked_out) = handle
            .command(Command::CheckoutRole(
                crate::CheckoutRole::new(
                    project.clone(),
                    published.epoch(),
                    crate::workflow::candidate_package_action(),
                    crate::ActionTarget::Candidate(published.candidate()),
                    AttemptNumber::INITIAL,
                )
                .expect("planning-review checkout"),
            ))
            .await
            .expect("checkout planning review")
        else {
            panic!("unexpected checkout result");
        };
        let decision = crate::ReviewDecision::new(
            checked_out.assignment().attempt(),
            crate::ReviewVerdict::Accepted,
            Vec::new(),
            &crate::CoreLimits::default(),
        )
        .expect("accepted planning review");
        let CommandResult::RoleSubmitted(submitted) = handle
            .command(Command::SubmitRole(
                crate::SubmitRole::new(
                    project.clone(),
                    checked_out.epoch(),
                    crate::RoleSubmission::Review(decision),
                )
                .expect("planning-review return"),
            ))
            .await
            .expect("submit planning review")
        else {
            panic!("unexpected review result");
        };
        let CommandResult::CandidateConfirmed(confirmed) = handle
            .command(Command::ConfirmCandidate(
                ConfirmCandidate::new(project.clone(), submitted.epoch(), published.candidate())
                    .expect("candidate confirmation"),
            ))
            .await
            .expect("confirm candidate")
        else {
            panic!("unexpected confirmation result");
        };
        confirmed
    }

    async fn seed_foreign_current_attachment(
        database_path: &std::path::Path,
        repository: &RepositoryKey,
        limits: crate::CoreLimits,
    ) -> RepositoryRevision {
        let database = Database::open(database_path)
            .await
            .expect("database reopens");
        let (persistence, state) = Persistence::open(database, limits)
            .await
            .expect("persistence reopens");
        let repositories = crate::repository_projection::rebuild_repositories(&state)
            .expect("repository projection rebuilds");
        let current = repositories
            .get(repository)
            .expect("attached repository")
            .current_basis();
        let next_revision = current
            .revision()
            .checked_next()
            .expect("next repository revision");
        let next_epoch = WorkspaceEpoch::new(
            state
                .workspace_epoch(repository.workspace())
                .expect("workspace epoch")
                .epoch()
                .checked_add(1)
                .expect("next workspace epoch"),
        )
        .expect("valid workspace epoch");

        let mut wire = serde_json::to_value(current).expect("serialize current Git basis");
        wire["revision"] = serde_json::json!(next_revision.get());
        wire["predecessor"] = serde_json::json!(current.revision().get());
        wire["established_workspace_epoch"] = serde_json::json!(next_epoch.get());
        wire["kind"] = serde_json::json!("reattach");
        wire["impact"] = serde_json::json!("none");
        let (platform, root) = if cfg!(windows) {
            ("unix", "/foreign/pisct-source")
        } else {
            ("windows", "C:/foreign/pisct-source")
        };
        for (field, suffix) in [
            ("repository_directory", "/.git"),
            ("worktree_root", ""),
            ("git_directory", "/.git"),
        ] {
            wire["whole_repository_basis"]["observation"]["identity"][field] = serde_json::json!({
                "platform": platform,
                "path": format!("{root}{suffix}"),
            });
        }
        let foreign = serde_json::from_value::<RepositoryBasis>(wire)
            .expect("foreign current attachment is portable");
        let (mutation, _) =
            crate::repository_projection::prepare_repository_update(&persistence, &state, &foreign)
                .expect("prepare foreign attachment seed")
                .into_parts();
        let committed = persistence
            .commit(&state, mutation)
            .await
            .expect("commit foreign attachment seed");
        assert_eq!(committed.disposition(), CommitDisposition::Applied);
        assert_eq!(
            crate::repository_projection::rebuild_repositories(committed.state())
                .expect("foreign projection rebuilds")
                .get(repository)
                .expect("foreign attachment")
                .current_basis()
                .revision(),
            next_revision
        );
        next_revision
    }

    async fn review_and_confirm_current_draft(
        owner: &mut CoreOwner,
        project: &ProjectKey,
        epoch: ProjectEpoch,
        draft: crate::DraftRevision,
        accepted: Option<crate::ProjectRevision>,
    ) -> crate::CandidateConfirmed {
        let CommandResult::CandidatePublished(published) = owner
            .execute(Command::PublishDraft(
                PublishDraft::new(project.clone(), epoch, draft, accepted, None)
                    .expect("publication request"),
            ))
            .await
            .expect("publish candidate")
        else {
            panic!("unexpected publication result");
        };
        let CommandResult::RoleCheckedOut(checked_out) = owner
            .execute(Command::CheckoutRole(
                crate::CheckoutRole::new(
                    project.clone(),
                    published.epoch(),
                    crate::workflow::candidate_package_action(),
                    crate::ActionTarget::Candidate(published.candidate()),
                    AttemptNumber::INITIAL,
                )
                .expect("planning-review checkout"),
            ))
            .await
            .expect("checkout planning review")
        else {
            panic!("unexpected checkout result");
        };
        let decision = crate::ReviewDecision::new(
            checked_out.assignment().attempt(),
            crate::ReviewVerdict::Accepted,
            Vec::new(),
            &crate::CoreLimits::default(),
        )
        .expect("accepted planning review");
        let CommandResult::RoleSubmitted(submitted) = owner
            .execute(Command::SubmitRole(
                crate::SubmitRole::new(
                    project.clone(),
                    checked_out.epoch(),
                    crate::RoleSubmission::Review(decision),
                )
                .expect("planning-review return"),
            ))
            .await
            .expect("submit planning review")
        else {
            panic!("unexpected review result");
        };
        let CommandResult::CandidateConfirmed(confirmed) = owner
            .execute(Command::ConfirmCandidate(
                ConfirmCandidate::new(project.clone(), submitted.epoch(), published.candidate())
                    .expect("candidate confirmation"),
            ))
            .await
            .expect("confirm candidate")
        else {
            panic!("unexpected confirmation result");
        };
        confirmed
    }

    #[test]
    fn semver_none_preserves_an_existing_finalization_plane_exactly() {
        let task = "P01/I01/S01/C01/T01/V01"
            .parse::<crate::RevisionPath>()
            .expect("revision");
        let repository = RepositoryName::new("source").expect("repository");
        let scope = crate::GitScope::new(
            repository,
            crate::GitSelector::Exact(RepoPath::parse("tracked.txt").expect("path")),
        );
        let implementation = SourceBasis::new(vec![SourceRevision::new(
            scope.clone(),
            RepositoryRevision::INITIAL,
        )])
        .expect("implementation source");
        let finalization = SourceBasis::new(vec![SourceRevision::new(
            scope,
            RepositoryRevision::new(2).expect("revision"),
        )])
        .expect("finalization source");
        let before = EvidenceBasis::new(
            vec![task],
            crate::ProjectRevision::INITIAL,
            crate::CheckPolicyBasis::new("checks-v1").expect("check policy"),
            crate::ToolchainBasis::new("toolchain-v1").expect("toolchain"),
            crate::ConfigurationBasis::new("configuration-v1").expect("configuration"),
            implementation,
            Some(finalization.clone()),
        )
        .expect("pre-finalization basis");
        let verification = VerificationEvidence::new(
            crate::VerificationProfile::Project,
            before.clone(),
            crate::EvidenceIdentity::new("project-gate").expect("identity"),
        )
        .expect("verification");
        let proposal = crate::FinalizationProposal::new(
            verification,
            crate::VersionDecision::none(None, finalization),
            crate::ManifestBasis::new("manifests-v1").expect("manifest basis"),
        )
        .expect("SemVer-none proposal");
        let result = rebuild_source_effect_result(
            &crate::SourceEffectProposal::Finalization(proposal),
            before.clone(),
            true,
        )
        .expect("derived finalization result");
        let crate::EffectResult::Finalization(result) = result else {
            panic!("expected finalization result");
        };
        assert_eq!(result.verification().basis(), &before);
        assert!(result.version().is_none());

        let exact_generation =
            crate::SourceEffectProposal::Generation(crate::GenerationProposal::new(
                before.clone(),
                crate::ArtifactIdentity::new("generated-plan").expect("artifact"),
            ));
        assert!(effect_proposal_matches_frozen_basis(
            &before,
            Some(&exact_generation)
        ));
        let changed_pre_effect = EvidenceBasis::new(
            before.revisions().to_vec(),
            before.target_impact_generation(),
            before.check_policy().clone(),
            before.toolchain().clone(),
            before.configuration().clone(),
            before.implementation_source().clone(),
            None,
        )
        .expect("changed pre-effect basis");
        let changed_generation =
            crate::SourceEffectProposal::Generation(crate::GenerationProposal::new(
                changed_pre_effect,
                crate::ArtifactIdentity::new("generated-plan").expect("artifact"),
            ));
        assert!(
            !effect_proposal_matches_frozen_basis(&before, Some(&changed_generation)),
            "lost-ack retry must bind the complete pre-effect finalization plane"
        );
    }

    #[tokio::test]
    async fn repository_preview_confirmation_and_explicit_reads_are_exact() {
        let (_database_directory, owner) = owner().await;
        let repository_directory = repository();
        let repository_path = repository_path(&repository_directory);
        #[cfg(unix)]
        let repository_alias_directory = tempfile::tempdir().expect("repository alias directory");
        #[cfg(unix)]
        let repository_request_path = {
            let alias = repository_alias_directory.path().join("repository-link");
            std::os::unix::fs::symlink(&repository_path, &alias).expect("repository symlink");
            alias
        };
        #[cfg(not(unix))]
        let repository_request_path = repository_path.clone();
        let handle = owner.handle();
        let shutdown = owner.shutdown();
        let serving = tokio::spawn(owner.run());
        let key = repository_key();

        let preview = match handle
            .query(Query::RepositoryPreview(
                RepositoryPreviewQuery::new(key.clone(), repository_request_path.clone())
                    .expect("preview request"),
            ))
            .await
            .expect("preview")
        {
            QueryResult::RepositoryPreview(preview) => preview,
            _ => panic!("unexpected preview result"),
        };
        assert_eq!(preview.kind(), RepositoryChangeKind::Attach);
        assert_eq!(preview.next_revision(), RepositoryRevision::INITIAL);
        let preview: RepositoryChangePreview = serde_json::from_value(
            serde_json::to_value(preview).expect("serialize repository preview"),
        )
        .expect("deserialize repository preview");

        let confirmation = Command::ConfirmRepository(
            ConfirmRepository::new(preview.clone(), repository_request_path.clone())
                .expect("confirmation request"),
        );
        let first = handle
            .command(confirmation.clone())
            .await
            .expect("confirm attachment");
        let CommandResult::RepositoryConfirmed(first) = first else {
            panic!("unexpected confirmation result");
        };
        assert_eq!(
            first.attachment().current_revision(),
            RepositoryRevision::INITIAL
        );
        let attachment_wire =
            serde_json::to_value(first.attachment()).expect("serialize compact attachment");
        let attachment_fields = attachment_wire
            .as_object()
            .expect("attachment is an object")
            .keys()
            .map(String::as_str)
            .collect::<BTreeSet<_>>();
        assert_eq!(
            attachment_fields,
            BTreeSet::from(["current_revision", "repository", "result_workspace_epoch",])
        );
        let preview_wire = serde_json::to_value(&preview).expect("serialize compact preview");
        assert!(
            !preview_wire
                .to_string()
                .contains(repository_path.to_str().expect("UTF-8 repository path")),
            "public preview leaked the physical worktree path"
        );
        let preview_fields = preview_wire.as_object().expect("preview is an object");
        for private_field in [
            "observation",
            "span_proof",
            "object_format",
            "commit",
            "tree",
            "status",
        ] {
            assert!(
                !preview_fields.contains_key(private_field),
                "public preview leaked {private_field}"
            );
        }

        let retried = handle.command(confirmation).await.expect("exact retry");
        let CommandResult::RepositoryConfirmed(retried) = retried else {
            panic!("unexpected retry result");
        };
        assert_eq!(retried, first);

        let path = RepoPath::parse("tracked.txt").expect("path");
        assert!(matches!(
            handle
                .query(Query::RepositoryFileReference(
                    RepositoryFileReferenceQuery::new(
                        key.clone(),
                        RepositoryRevision::INITIAL,
                        path.clone(),
                        SymlinkPolicy::Reject,
                    ),
                ))
                .await
                .expect("file reference"),
            QueryResult::RepositoryFileReference(_)
        ));
        let blob = handle
            .query(Query::RepositoryBlob(RepositoryBlobQuery::new(
                key.clone(),
                RepositoryRevision::INITIAL,
                path,
                BlobRequirement::Regular,
            )))
            .await
            .expect("blob");
        let QueryResult::RepositoryBlob(blob) = blob else {
            panic!("unexpected blob result");
        };
        assert_eq!(blob.content(), b"tracked\n");
        let blob_wire = serde_json::to_value(&blob).expect("serialize compact blob result");
        assert!(
            !blob_wire
                .as_object()
                .expect("blob result object")
                .contains_key("blob"),
            "public blob result leaked its Git object ID"
        );
        let round_trip: crate::RepositoryBlobEvidence =
            serde_json::from_value(blob_wire).expect("round-trip compact blob result");
        assert_eq!(round_trip, blob);

        assert_eq!(
            handle
                .query(Query::RepositoryPreview(
                    RepositoryPreviewQuery::new(key, repository_request_path)
                        .expect("preview request"),
                ))
                .await
                .expect_err("unchanged repository is a no-op")
                .kind(),
            ErrorKind::Conflict
        );

        shutdown.cancel();
        assert_eq!(
            serving.await.expect("owner task").expect("shutdown"),
            ServeExit::ShutdownRequested
        );
    }

    #[tokio::test]
    async fn repository_confirmation_rejects_changed_meaning_and_changed_observation() {
        let (_database_directory, mut owner) = owner().await;
        let first_repository = repository();
        let other_repository = repository();
        std::fs::write(other_repository.path().join("tracked.txt"), b"different\n")
            .expect("change alternate repository");
        commit_all(other_repository.path(), "different fixture");
        let first_path = repository_path(&first_repository);
        let other_path = repository_path(&other_repository);
        let key = repository_key();

        let accepted = owner
            .preview_repository(&key, &first_path)
            .await
            .expect("first preview");
        let conflicting = owner
            .preview_repository(&key, &other_path)
            .await
            .expect("alternate preview");
        owner
            .confirm_repository(accepted, &first_path)
            .await
            .expect("first confirmation");
        assert_eq!(
            owner
                .confirm_repository(conflicting, &other_path)
                .await
                .expect_err("one natural identity cannot acquire changed meaning")
                .kind(),
            ErrorKind::Conflict
        );

        let current = owner
            .preview_repository(&key, &other_path)
            .await
            .expect("reattachment preview");
        std::fs::write(
            other_repository.path().join("tracked.txt"),
            b"changed again\n",
        )
        .expect("invalidate preview");
        commit_all(other_repository.path(), "invalidate preview");
        assert_eq!(
            owner
                .confirm_repository(current, &other_path)
                .await
                .expect_err("changed observation must invalidate confirmation")
                .kind(),
            ErrorKind::Stale
        );

        owner.git.shutdown().await.expect("Git shutdown");
    }

    #[tokio::test]
    async fn repository_confirmation_retry_binds_the_exact_commit_identity() {
        let (_database_directory, mut owner) = owner().await;
        let repository = repository();
        let path = repository_path(&repository);
        let key = repository_key();
        let attach = owner
            .preview_repository(&key, &path)
            .await
            .expect("attachment preview");
        owner
            .confirm_repository(attach, &path)
            .await
            .expect("attachment");

        std::fs::write(repository.path().join("tracked.txt"), b"candidate-a\n")
            .expect("write candidate A");
        commit_all(repository.path(), "candidate A");
        let preview_a = owner
            .preview_repository(&key, &path)
            .await
            .expect("candidate A preview");

        std::fs::write(repository.path().join("tracked.txt"), b"candidate-b\n")
            .expect("write candidate B");
        commit_all(repository.path(), "candidate B");
        let preview_b = owner
            .preview_repository(&key, &path)
            .await
            .expect("candidate B preview");
        assert_eq!(preview_a.impact(), preview_b.impact());
        assert_ne!(preview_a.head(), preview_b.head());
        let confirmed_b = owner
            .confirm_repository(preview_b.clone(), &path)
            .await
            .expect("confirm candidate B");

        std::fs::write(repository.path().join("tracked.txt"), b"candidate-c\n")
            .expect("write candidate C");
        commit_all(repository.path(), "candidate C");
        let preview_c = owner
            .preview_repository(&key, &path)
            .await
            .expect("candidate C preview");
        owner
            .confirm_repository(preview_c, &path)
            .await
            .expect("confirm candidate C");
        assert_eq!(
            owner
                .confirm_repository(preview_b, &path)
                .await
                .expect("historical exact retry"),
            confirmed_b,
        );
        assert_eq!(
            owner
                .confirm_repository(preview_a, &path)
                .await
                .expect_err("candidate A cannot alias candidate B's retry identity")
                .kind(),
            ErrorKind::Conflict
        );

        owner.git.shutdown().await.expect("Git shutdown");
    }

    #[tokio::test]
    async fn manual_repository_retry_does_not_alias_owner_provenance() {
        let (_database_directory, mut owner) = owner().await;
        let repository = repository();
        let path = repository_path(&repository);
        let key = repository_key();
        let attach = owner
            .preview_repository(&key, &path)
            .await
            .expect("attachment preview");
        owner
            .confirm_repository(attach, &path)
            .await
            .expect("attachment");

        std::fs::write(repository.path().join("tracked.txt"), b"owned change\n")
            .expect("write owned change");
        commit_all(repository.path(), "owned change");
        let preview = owner
            .preview_repository(&key, &path)
            .await
            .expect("manual preview");
        let prepared = owner
            .repository_previews
            .values()
            .find(|prepared| prepared.preview == preview)
            .cloned()
            .expect("prepared preview");
        let attempt = "P01/I01/S01/C01/T01/V01/W01"
            .parse()
            .expect("worker attempt");
        let owned = RepositoryBasis::new(RepositoryBasisParts {
            repository: key.clone(),
            revision: preview.next_revision(),
            predecessor: preview.previous_revision(),
            established_workspace_epoch: preview.guard().result_epoch().expect("result epoch"),
            kind: preview.kind(),
            observation: prepared.observation,
            impact: preview.impact().clone(),
            provenance: Some(RepositoryChangeProvenance::Role(attempt)),
        })
        .expect("owner-provenanced basis");
        let mut history = owner
            .repository(&key)
            .expect("repository ledger")
            .history()
            .to_vec();
        history.push(owned.clone());
        owner.repositories.insert(
            key,
            RepositoryLedger::new(crate::RepositoryAttachment::from_basis(&owned), history)
                .expect("owned repository ledger"),
        );

        assert_eq!(
            owner
                .confirm_repository(preview, &path)
                .await
                .expect_err("manual retry cannot claim owner provenance")
                .kind(),
            ErrorKind::Conflict,
        );
        owner.git.shutdown().await.expect("Git shutdown");
    }

    #[tokio::test]
    async fn historical_repository_retry_survives_a_missing_canonical_worktree() {
        let (_database_directory, mut owner) = owner().await;
        let repository = repository();
        let path = repository_path(&repository);
        let key = repository_key();
        let preview = owner
            .preview_repository(&key, &path)
            .await
            .expect("attachment preview");
        let confirmed = owner
            .confirm_repository(preview.clone(), &path)
            .await
            .expect("attachment confirmation");

        let moved_parent = tempfile::tempdir().expect("moved repository parent");
        let moved = moved_parent.path().join("moved-repository");
        std::fs::rename(&path, moved).expect("move canonical worktree away");
        assert!(!path.exists());
        assert_eq!(
            owner
                .confirm_repository(preview, &path)
                .await
                .expect("missing-path historical retry"),
            confirmed,
        );
        owner.git.shutdown().await.expect("Git shutdown");
    }

    #[tokio::test]
    async fn equivalent_reattachment_and_changed_adoption_are_distinct() {
        let (_database_directory, mut owner) = owner().await;
        let original = repository();
        let original_path = repository_path(&original);
        let clone_parent = tempfile::tempdir().expect("clone parent");
        let clone = clone_parent.path().join("equivalent");
        let output = ProcessCommand::new("git")
            .args(["clone", "-q", "--no-hardlinks"])
            .arg(&original_path)
            .arg(&clone)
            .output()
            .expect("clone fixture repository");
        assert!(
            output.status.success(),
            "Git clone failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let clone = std::fs::canonicalize(clone).expect("canonical clone path");
        let key = repository_key();

        let attach = owner
            .preview_repository(&key, &original_path)
            .await
            .expect("attachment preview");
        owner
            .confirm_repository(attach, &original_path)
            .await
            .expect("attachment");
        let original_observation = owner
            .git
            .inspect_worktree(&original_path)
            .await
            .expect("original observation");
        let assignment_scope = crate::GitScope::new(
            key.repository().clone(),
            crate::GitSelector::Exact(RepoPath::parse("tracked.txt").expect("tracked path")),
        );
        let assignment_source = SourceBasis::new(vec![SourceRevision::new(
            assignment_scope.clone(),
            RepositoryRevision::INITIAL,
        )])
        .expect("assignment source");
        let assignment = RepositorySpanBasis::new(
            key.clone(),
            assignment_source,
            pisct_git::SpanBasis::capture(
                &original_observation,
                crate::repository::change_scope(std::slice::from_ref(&assignment_scope))
                    .expect("assignment physical scope"),
            )
            .expect("assignment physical basis"),
        )
        .expect("assignment span");
        let equivalent = owner
            .preview_repository(&key, &clone)
            .await
            .expect("equivalent reattachment preview");
        assert_eq!(equivalent.kind(), RepositoryChangeKind::Reattach);
        assert_eq!(equivalent.impact(), &RepositoryImpact::None);
        owner
            .confirm_repository(equivalent, &clone)
            .await
            .expect("equivalent reattachment");

        let back_to_original = owner
            .preview_repository(&key, &original_path)
            .await
            .expect("equivalent return preview");
        assert_eq!(back_to_original.impact(), &RepositoryImpact::None);
        owner
            .confirm_repository(back_to_original, &original_path)
            .await
            .expect("equivalent return to original");
        owner
            .repository(&key)
            .expect("repository ledger")
            .validate_assignment_span(&assignment)
            .expect("repeated physical observation remains a valid assignment baseline");

        let back_to_clone = owner
            .preview_repository(&key, &clone)
            .await
            .expect("second equivalent clone preview");
        owner
            .confirm_repository(back_to_clone, &clone)
            .await
            .expect("second equivalent clone reattachment");

        std::fs::write(clone.join("tracked.txt"), b"adopted\n").expect("change attached worktree");
        let dirty = owner
            .preview_repository(&key, &clone)
            .await
            .expect_err("manual adoption cannot freeze a dirty worktree");
        assert_eq!(dirty.kind(), ErrorKind::InvalidTransition);
        assert_eq!(dirty.phase(), Phase::Repository);
        commit_all(&clone, "adopt change");
        let changed = owner
            .preview_repository(&key, &clone)
            .await
            .expect("adoption preview");
        assert_eq!(changed.kind(), RepositoryChangeKind::Adopt);
        assert!(matches!(changed.impact(), RepositoryImpact::Paths(_)));
        owner
            .confirm_repository(changed, &clone)
            .await
            .expect("adoption");

        owner.git.shutdown().await.expect("Git shutdown");
    }

    #[tokio::test]
    async fn path_adoption_advances_only_intersecting_source_authority() {
        let (database_directory, mut owner) = owner().await;
        let repository_directory = repository();
        let repository_path = repository_path(&repository_directory);
        let key = repository_key();
        let attach = owner
            .preview_repository(&key, &repository_path)
            .await
            .expect("attachment preview");
        owner
            .confirm_repository(attach, &repository_path)
            .await
            .expect("attachment");

        let tracked = crate::GitScope::new(
            key.repository().clone(),
            crate::GitSelector::Exact(RepoPath::parse("tracked.txt").expect("tracked path")),
        );
        let disjoint = crate::GitScope::new(
            key.repository().clone(),
            crate::GitSelector::Exact(RepoPath::parse("other.txt").expect("disjoint path")),
        );
        let before = source_basis_from_repositories(
            &owner.repositories,
            key.workspace(),
            [&tracked, &disjoint],
        )
        .expect("initial source authority");
        assert!(
            before
                .revisions()
                .iter()
                .all(|revision| { revision.repository_revision() == RepositoryRevision::INITIAL })
        );

        std::fs::write(
            repository_directory.path().join("tracked.txt"),
            b"adopted\n",
        )
        .expect("change selected path");
        commit_all(repository_directory.path(), "path adoption");
        let next = RepositoryRevision::INITIAL
            .checked_next()
            .expect("next repository revision");
        let preview = owner
            .preview_repository(&key, &repository_path)
            .await
            .expect("path adoption preview");
        assert_eq!(
            preview.impact(),
            &RepositoryImpact::Paths(
                crate::RepositoryPaths::new(vec![
                    RepoPath::parse("tracked.txt").expect("tracked path"),
                ])
                .expect("path impact"),
            )
        );
        owner
            .confirm_repository(preview, &repository_path)
            .await
            .expect("path adoption");

        let after = source_basis_from_repositories(
            &owner.repositories,
            key.workspace(),
            [&tracked, &disjoint],
        )
        .expect("updated source authority");
        assert_eq!(after.revision_for(&tracked), Some(next));
        assert_eq!(
            after.revision_for(&disjoint),
            Some(RepositoryRevision::INITIAL)
        );
        let ledger = owner.repositories.get(&key).expect("repository ledger");
        ledger
            .validate_historical_source_revision(&SourceRevision::new(
                tracked.clone(),
                RepositoryRevision::INITIAL,
            ))
            .expect(
                "retained lifecycle evidence may cite an older effective revision after adoption",
            );
        ledger
            .validate_historical_source_revision(&SourceRevision::new(tracked.clone(), next))
            .expect("intersecting adopted revision is historical authority");
        assert_eq!(
            ledger
                .validate_historical_source_revision(&SourceRevision::new(disjoint.clone(), next,))
                .expect_err("a path adoption cannot fabricate authority for another scope")
                .kind(),
            ErrorKind::CorruptState
        );
        assert_eq!(
            ledger
                .validate_historical_source_revision(&SourceRevision::new(
                    tracked.clone(),
                    RepositoryRevision::new(99).expect("tampered revision"),
                ))
                .expect_err("nonexistent repository revision is not historical authority")
                .kind(),
            ErrorKind::CorruptState
        );

        owner.git.shutdown().await.expect("Git shutdown");
        drop(owner);
        let database = Database::open(database_directory.path().join("core.db"))
            .await
            .expect("reopen database");
        let git = GitRuntime::new(GitLimits::default()).expect("Git runtime");
        let reopened = CoreOwner::open(database, git, CoreConfig::default())
            .await
            .expect("reopen core");
        let after_reload = source_basis_from_repositories(
            &reopened.repositories,
            key.workspace(),
            [&tracked, &disjoint],
        )
        .expect("reloaded source authority");
        assert_eq!(after_reload.revision_for(&tracked), Some(next));
        assert_eq!(
            after_reload.revision_for(&disjoint),
            Some(RepositoryRevision::INITIAL)
        );
        reopened.git.shutdown().await.expect("Git shutdown");
    }

    #[test]
    fn worker_span_advances_only_scopes_intersecting_derived_paths() {
        let key = repository_key();
        let tracked = crate::GitScope::new(
            key.repository().clone(),
            crate::GitSelector::Exact(RepoPath::parse("tracked.txt").expect("tracked path")),
        );
        let disjoint = crate::GitScope::new(
            key.repository().clone(),
            crate::GitSelector::Exact(RepoPath::parse("other.txt").expect("disjoint path")),
        );
        let before = SourceBasis::new(vec![
            SourceRevision::new(tracked.clone(), RepositoryRevision::INITIAL),
            SourceRevision::new(disjoint.clone(), RepositoryRevision::INITIAL),
        ])
        .expect("source basis");
        let next = RepositoryRevision::INITIAL
            .checked_next()
            .expect("next repository revision");
        let impact = RepositoryImpact::Paths(
            crate::RepositoryPaths::new(vec![
                RepoPath::parse("tracked.txt").expect("tracked path"),
            ])
            .expect("path impact"),
        );

        let after = advance_source_basis_for_impact(&before, next, &impact)
            .expect("impact-scoped source advance");

        assert_eq!(after.revision_for(&tracked), Some(next));
        assert_eq!(
            after.revision_for(&disjoint),
            Some(RepositoryRevision::INITIAL)
        );
    }

    #[tokio::test]
    async fn completed_multi_repository_worker_retains_only_changed_span_evidence() {
        let (_database_directory, owner) = owner().await;
        let first_repository = repository();
        let second_repository = repository();
        let first_path = repository_path(&first_repository);
        let second_path = repository_path(&second_repository);
        let workspace = WorkspaceName::new("workspace").expect("workspace");
        let first_key = RepositoryKey::new(
            workspace.clone(),
            RepositoryName::new("source-a").expect("repository"),
        );
        let second_key = RepositoryKey::new(
            workspace,
            RepositoryName::new("source-b").expect("repository"),
        );
        let first_scope = crate::GitScope::new(
            first_key.repository().clone(),
            crate::GitSelector::Exact(RepoPath::parse("tracked.txt").expect("tracked path")),
        );
        let second_scope = crate::GitScope::new(
            second_key.repository().clone(),
            crate::GitSelector::Exact(RepoPath::parse("tracked.txt").expect("tracked path")),
        );
        let first_source = SourceBasis::new(vec![SourceRevision::new(
            first_scope.clone(),
            RepositoryRevision::INITIAL,
        )])
        .expect("first source");
        let second_source = SourceBasis::new(vec![SourceRevision::new(
            second_scope.clone(),
            RepositoryRevision::INITIAL,
        )])
        .expect("second source");
        let before = SourceBasis::new(vec![
            SourceRevision::new(first_scope, RepositoryRevision::INITIAL),
            SourceRevision::new(second_scope, RepositoryRevision::INITIAL),
        ])
        .expect("combined source");
        let first_observation = owner
            .git
            .inspect_worktree(&first_path)
            .await
            .expect("first observation");
        let second_observation = owner
            .git
            .inspect_worktree(&second_path)
            .await
            .expect("second observation");
        let first_physical = pisct_git::SpanBasis::capture(
            &first_observation,
            crate::repository::change_scope(&first_source.scopes().cloned().collect::<Vec<_>>())
                .expect("first scope"),
        )
        .expect("first physical basis");
        let second_physical = pisct_git::SpanBasis::capture(
            &second_observation,
            crate::repository::change_scope(&second_source.scopes().cloned().collect::<Vec<_>>())
                .expect("second scope"),
        )
        .expect("second physical basis");
        let assignment_spans = vec![
            RepositorySpanBasis::new(
                first_key.clone(),
                first_source.clone(),
                first_physical.clone(),
            )
            .expect("first assignment span"),
            RepositorySpanBasis::new(second_key, second_source, second_physical)
                .expect("second assignment span"),
        ];
        let target = "P01/I01/S01/C01/T01/V01"
            .parse::<crate::RevisionPath>()
            .expect("task revision");
        let mut selected_paths = Vec::new();
        let mut selected_path = Some(target.path());
        while let Some(path) = selected_path {
            selected_paths.push(path);
            selected_path = path.parent();
        }
        selected_paths.sort_unstable();
        let selected = selected_paths
            .iter()
            .copied()
            .map(|path| crate::RevisionPath::new(path, crate::PathVersion::INITIAL))
            .collect::<Vec<_>>();
        let project_revision = crate::RevisionPath::new(
            crate::PlanningPath::Project(target.path().project()),
            crate::PathVersion::INITIAL,
        );
        let planning_review = crate::RoleAttemptPath::new(
            project_revision,
            crate::RoleKind::Reviewer,
            AttemptNumber::INITIAL,
        );
        let expected_candidate = crate::CandidateReference::new(
            target.path().project(),
            crate::ProjectRevision::INITIAL,
        );
        let planning_prerequisite =
            crate::PrerequisiteEvidence::planning_review(expected_candidate, planning_review)
                .expect("planning prerequisite");
        let frozen_basis = EvidenceBasis::new(
            selected.clone(),
            crate::ProjectRevision::INITIAL,
            crate::CheckPolicyBasis::new("checks-v1").expect("check policy"),
            crate::ToolchainBasis::new("toolchain-v1").expect("toolchain"),
            crate::ConfigurationBasis::new("configuration-v1").expect("configuration"),
            before.clone(),
            None,
        )
        .expect("frozen basis");
        let package =
            crate::EvidencePackage::new(frozen_basis.clone(), vec![planning_prerequisite])
                .expect("base evidence package")
                .with_repository_spans(assignment_spans)
                .expect("package with two repository spans");
        let attempt =
            crate::RoleAttemptPath::new(target, crate::RoleKind::Worker, AttemptNumber::INITIAL);
        let assignment = RoleAssignment::for_action(
            attempt,
            crate::ActionKind::TaskImplementation,
            crate::ActionTarget::Revision(target),
            AssignmentEvidence::Lifecycle(package),
        )
        .expect("worker assignment");
        let public_assignment = serde_json::to_string(&assignment).expect("public assignment wire");
        assert!(!public_assignment.contains("repository_spans"));
        assert!(!public_assignment.contains(first_path.to_str().expect("UTF-8 path")));

        std::fs::write(first_repository.path().join("tracked.txt"), b"changed\n")
            .expect("change first repository");
        commit_all(first_repository.path(), "first repository only");
        let span = owner
            .git
            .derive_span(&first_physical)
            .await
            .expect("first derived span");
        let next = RepositoryRevision::INITIAL
            .checked_next()
            .expect("next repository revision");
        let first_after = SourceBasis::new(vec![SourceRevision::new(
            first_source.revisions()[0].scope().clone(),
            next,
        )])
        .expect("first after source");
        let after = before
            .replacing(&first_after)
            .expect("combined after source");
        let current_source = after.clone();
        let evidence = RepositorySpanEvidence::new(first_key, first_source, first_after, span)
            .expect("changed repository evidence");
        let verification_basis = EvidenceBasis::new(
            frozen_basis.revisions().to_vec(),
            frozen_basis.target_impact_generation(),
            frozen_basis.check_policy().clone(),
            frozen_basis.toolchain().clone(),
            frozen_basis.configuration().clone(),
            after.clone(),
            None,
        )
        .expect("verification basis");
        let verification = VerificationEvidence::new(
            crate::VerificationProfile::Task,
            verification_basis,
            crate::EvidenceIdentity::new("task-green").expect("evidence identity"),
        )
        .expect("verification");
        let outcome = ImplementationOutcome::with_repository_spans(
            attempt,
            ImplementationStatus::Completed,
            Some(verification),
            vec![evidence],
        )
        .expect("completed outcome");
        let authority = LifecycleBasisAuthority::new(
            frozen_basis.check_policy().clone(),
            frozen_basis.toolchain().clone(),
            frozen_basis.configuration().clone(),
            after,
            None,
        );
        let submission = RoleSubmission::Implementation(outcome);
        let public_submission = serde_json::to_string(&submission).expect("public submission wire");
        assert!(!public_submission.contains("repository_spans"));
        assert!(!public_submission.contains("commits"));
        assert!(!public_submission.contains(first_path.to_str().expect("UTF-8 path")));
        let private_payload = crate::projection::encode_role_outcome_document(
            &submission,
            Some(&BasisObservation::Known(authority.clone())),
        )
        .expect("private persisted outcome");
        let pisct_state_machine::Value::Record { fields, .. } = private_payload else {
            panic!("persisted outcome must use the canonical JSON byte codec");
        };
        let [pisct_state_machine::Value::Bytes(private_payload)] = fields.as_slice() else {
            panic!("persisted outcome must contain one canonical JSON byte payload");
        };
        let private_payload = private_payload.clone();
        let private_payload = String::from_utf8(private_payload).expect("canonical UTF-8 JSON");
        assert_eq!(private_payload.matches("\"commits\":").count(), 1);
        let record = crate::RoleAttemptRecord::new(
            assignment,
            Some(submission),
            Some(BasisObservation::Known(authority.clone())),
        )
        .expect("unchanged assigned repository needs no fabricated span evidence");

        let impacts = selected
            .iter()
            .map(|revision| (revision.path(), crate::ProjectRevision::INITIAL))
            .collect::<Vec<_>>();
        let target_scopes = current_source.scopes().cloned().collect::<Vec<_>>();
        let git_scopes = selected
            .iter()
            .map(|revision| {
                (
                    revision.path(),
                    if revision.path() == target.path() {
                        target_scopes.clone().into_boxed_slice()
                    } else {
                        Box::new([])
                    },
                )
            })
            .collect::<Vec<_>>();
        let planning_entities = selected_paths
            .iter()
            .copied()
            .map(|path| {
                let document = PlanningDocument::new(
                    Heading::new(format!("{path}")).expect("planning title"),
                    vec![DocumentSection::new(
                        Heading::new("Purpose").expect("section heading"),
                        MarkdownBody::new("Lifecycle source-currentness regression fixture.")
                            .expect("section body"),
                        Vec::new(),
                    )],
                    &crate::CoreLimits::default(),
                )
                .expect("planning document");
                DraftEntity::scoped(
                    path,
                    document,
                    if path == target.path() {
                        target_scopes.clone()
                    } else {
                        Vec::new()
                    },
                )
                .expect("scoped planning entity")
            })
            .collect::<Vec<_>>();
        let planning_draft = DraftPlan::new(
            target.path().project(),
            planning_entities,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            &crate::CoreLimits::default(),
        )
        .expect("planning draft");
        let mut planning = crate::ProjectPlanning::new(
            target.path().project(),
            planning_draft,
            crate::CoreLimits::default(),
        )
        .expect("project planning");
        let planning_candidate = planning
            .publish_with_source(
                crate::DraftRevision::INITIAL,
                None,
                &[],
                SourceBasis::empty(),
                before,
            )
            .expect("planning candidate");
        assert_eq!(planning_candidate, expected_candidate);
        let planning_assignment = RoleAssignment::for_action(
            planning_review,
            crate::ActionKind::PlanningReview,
            crate::ActionTarget::Candidate(planning_candidate),
            AssignmentEvidence::Candidate(
                crate::CandidateAssignmentEvidence::new(
                    planning
                        .candidate()
                        .expect("frozen candidate")
                        .review_package()
                        .clone(),
                    Vec::new(),
                )
                .expect("candidate assignment evidence"),
            ),
        )
        .expect("planning-review assignment");
        let planning_submission = RoleSubmission::Review(
            crate::ReviewDecision::new(
                planning_review,
                crate::ReviewVerdict::Accepted,
                Vec::new(),
                &crate::CoreLimits::default(),
            )
            .expect("accepted planning review"),
        );
        let planning_record =
            crate::RoleAttemptRecord::new(planning_assignment, Some(planning_submission), None)
                .expect("planning-review record");
        let context = crate::LifecycleContext::new(
            crate::LifecyclePlanningContext::new(
                target.path().project(),
                selected,
                impacts,
                Vec::new(),
                Vec::new(),
                vec![(crate::ProjectRevision::INITIAL, planning_review)],
                None,
            )
            .with_source(git_scopes, current_source),
            Vec::new(),
            &crate::CoreLimits::default(),
        )
        .expect("source-aware lifecycle context");
        let projection = crate::LifecycleProjection::new(
            target.path().project(),
            LifecycleBasisState::Current(authority),
            vec![planning_record, record],
            Vec::new(),
            Vec::new(),
            &crate::CoreLimits::default(),
        )
        .expect("completed implementation projection");
        let state = LifecycleState::from_projection(&projection, &crate::CoreLimits::default())
            .expect("completed implementation lifecycle");
        let project_key = ProjectKey::new(
            WorkspaceName::new("workspace").expect("workspace"),
            target.path().project(),
        );
        let review_authority = state
            .authority(
                &project_key,
                &context,
                crate::ActionKind::TaskReview,
                crate::ActionTarget::Revision(target),
            )
            .expect("task-review authority");
        let implementation_authority = state
            .authority(
                &project_key,
                &context,
                crate::ActionKind::TaskImplementation,
                crate::ActionTarget::Revision(target),
            )
            .expect("implementation authority");
        assert!(
            review_authority.is_ready(),
            "core-derived post-span implementation basis must unlock task review: review={:?}, implementation={:?}",
            review_authority.blockers(),
            implementation_authority.blockers(),
        );

        owner.git.shutdown().await.expect("Git shutdown");
    }

    #[test]
    fn project_source_observation_deduplicates_unchanged_candidate_scopes() {
        let project = "P01".parse::<ProjectPath>().expect("project");
        let scope = crate::GitScope::new(
            RepositoryName::new("source").expect("repository"),
            crate::GitSelector::Exact(RepoPath::parse("tracked.txt").expect("tracked path")),
        );
        let plan = |body: &str| {
            let document = PlanningDocument::new(
                Heading::new("Project").expect("title"),
                vec![DocumentSection::new(
                    Heading::new("Scope").expect("heading"),
                    MarkdownBody::new(body).expect("body"),
                    Vec::new(),
                )],
                &crate::CoreLimits::default(),
            )
            .expect("document");
            DraftPlan::new(
                project,
                vec![
                    DraftEntity::scoped(project.into(), document, vec![scope.clone()])
                        .expect("scoped entity"),
                ],
                Vec::new(),
                Vec::new(),
                Vec::new(),
                &crate::CoreLimits::default(),
            )
            .expect("scoped plan")
        };
        let source = SourceBasis::new(vec![SourceRevision::new(
            scope.clone(),
            RepositoryRevision::INITIAL,
        )])
        .expect("source basis");
        let mut planning =
            ProjectPlanning::new(project, plan("accepted"), crate::CoreLimits::default())
                .expect("planning");
        let candidate = planning
            .publish_with_source(
                crate::DraftRevision::INITIAL,
                None,
                &[],
                SourceBasis::empty(),
                source.clone(),
            )
            .expect("initial publication");
        let review_target = planning
            .candidate()
            .expect("candidate")
            .selection()
            .find_map(|(path, revision)| (path == project.into()).then_some(revision))
            .expect("project revision");
        let decision = crate::ReviewDecision::new(
            crate::RoleAttemptPath::new(
                review_target,
                crate::RoleKind::Reviewer,
                AttemptNumber::INITIAL,
            ),
            crate::ReviewVerdict::Accepted,
            Vec::new(),
            &crate::CoreLimits::default(),
        )
        .expect("review decision");
        planning
            .record_planning_review(
                crate::PlanningReviewEvidence::new(candidate, decision)
                    .expect("planning review evidence"),
            )
            .expect("record review");
        let preview = planning
            .preview_confirmation(candidate, &[])
            .expect("confirmation preview");
        planning.confirm(&preview, &[]).expect("confirm planning");

        let draft = planning
            .start_draft(Some(crate::ProjectRevision::INITIAL))
            .expect("start replacement draft");
        let draft = planning
            .replace_draft(draft, plan("candidate change"))
            .expect("replace draft");
        planning
            .publish_with_source(
                draft,
                Some(crate::ProjectRevision::INITIAL),
                &[],
                source.clone(),
                source,
            )
            .expect("replacement publication");

        assert_eq!(project_git_scope_union(&planning), vec![scope]);
    }

    #[tokio::test]
    async fn candidate_confirmation_reconciles_changed_scope_selection_atomically() {
        let (database_directory, mut owner) = owner().await;
        let repository_directory = repository();
        let repository_path = repository_path(&repository_directory);
        let repository = repository_key();
        let attach = owner
            .preview_repository(&repository, &repository_path)
            .await
            .expect("attachment preview");
        owner
            .confirm_repository(attach, &repository_path)
            .await
            .expect("attach repository");

        let project = ProjectKey::new(
            repository.workspace().clone(),
            "P01".parse().expect("project"),
        );
        let tracked = crate::GitScope::new(
            repository.repository().clone(),
            crate::GitSelector::Exact(RepoPath::parse("tracked.txt").expect("tracked path")),
        );
        let replacement = crate::GitScope::new(
            repository.repository().clone(),
            crate::GitSelector::Exact(RepoPath::parse("other.txt").expect("other path")),
        );
        let CommandResult::DraftCurrent(created) = owner
            .execute(Command::CreateProjectDraft(
                CreateProjectDraft::new(
                    project.clone(),
                    scoped_draft_plan(&project, "Initial scope.", vec![tracked.clone()]),
                )
                .expect("create scoped project"),
            ))
            .await
            .expect("create project")
        else {
            panic!("unexpected create result");
        };
        let first = review_and_confirm_current_draft(
            &mut owner,
            &project,
            created.epoch(),
            created.draft(),
            None,
        )
        .await;
        let initial_source = owner
            .observed_accepted_source_basis(&project)
            .await
            .expect("initial accepted source");
        assert_eq!(initial_source.scopes().collect::<Vec<_>>(), vec![&tracked]);
        let authority = LifecycleBasisAuthority::new(
            crate::CheckPolicyBasis::new("checks-v1").expect("check policy"),
            crate::ToolchainBasis::new("toolchain-v1").expect("toolchain"),
            crate::ConfigurationBasis::new("configuration-v1").expect("configuration"),
            initial_source,
            None,
        );
        let CommandResult::LifecycleBasisEstablished(established) = owner
            .execute(Command::EstablishLifecycleBasis(
                crate::EstablishLifecycleBasis::new(project.clone(), first.epoch(), authority)
                    .expect("initial lifecycle basis"),
            ))
            .await
            .expect("establish lifecycle")
        else {
            panic!("unexpected lifecycle result");
        };

        std::fs::write(
            repository_directory.path().join("tracked.txt"),
            b"out-of-band adoption\n",
        )
        .expect("change accepted scope");
        commit_all(repository_directory.path(), "adopt accepted scope");
        let adoption = owner
            .preview_repository(&repository, &repository_path)
            .await
            .expect("adoption preview");
        owner
            .confirm_repository(adoption, &repository_path)
            .await
            .expect("adoption retains now-stale lifecycle evidence");
        let LifecycleBasisState::Current(stale) =
            owner.lifecycle(&project).expect("lifecycle").basis_state()
        else {
            panic!("lifecycle authority is not current");
        };
        assert_eq!(
            stale.implementation_source().revision_for(&tracked),
            Some(RepositoryRevision::INITIAL),
            "repository adoption must not rewrite retained lifecycle evidence"
        );

        let CommandResult::DraftCurrent(started) = owner
            .execute(Command::StartDraft(crate::StartDraft::new(
                project.clone(),
                established.epoch(),
                Some(first.accepted()),
            )))
            .await
            .expect("start replacement draft")
        else {
            panic!("unexpected start result");
        };
        let CommandResult::DraftCurrent(replaced) = owner
            .execute(Command::ReplaceDraft(
                ReplaceDraft::new(
                    project.clone(),
                    started.epoch(),
                    started.draft(),
                    scoped_draft_plan(&project, "Replacement scope.", vec![replacement.clone()]),
                )
                .expect("replace draft"),
            ))
            .await
            .expect("replace draft")
        else {
            panic!("unexpected replacement result");
        };
        let second = review_and_confirm_current_draft(
            &mut owner,
            &project,
            replaced.epoch(),
            replaced.draft(),
            Some(first.accepted()),
        )
        .await;
        let LifecycleBasisState::Current(current) =
            owner.lifecycle(&project).expect("lifecycle").basis_state()
        else {
            panic!("lifecycle authority is not current");
        };
        assert_eq!(
            current.implementation_source().scopes().collect::<Vec<_>>(),
            vec![&replacement]
        );
        assert!(current.finalization_source().is_none());
        assert_eq!(
            owner.current_epoch(&project).expect("epoch"),
            second.epoch()
        );

        owner.git.shutdown().await.expect("Git shutdown");
        drop(owner);
        let database = Database::open(database_directory.path().join("core.db"))
            .await
            .expect("reopen database");
        let git = GitRuntime::new(GitLimits::default()).expect("Git runtime");
        let reopened = CoreOwner::open(database, git, CoreConfig::default())
            .await
            .expect("reopen reconciled core");
        let LifecycleBasisState::Current(current) = reopened
            .lifecycle(&project)
            .expect("reloaded lifecycle")
            .basis_state()
        else {
            panic!("reloaded lifecycle authority is not current");
        };
        assert_eq!(
            current.implementation_source().scopes().collect::<Vec<_>>(),
            vec![&replacement]
        );
        reopened.git.shutdown().await.expect("Git shutdown");
    }

    #[tokio::test]
    async fn reload_rejects_an_unclaimed_role_owned_repository_basis() {
        let (_database_directory, owner) = owner().await;
        let repository_directory = repository();
        let repository_path = repository_path(&repository_directory);
        let key = repository_key();
        let first_observation = owner
            .git
            .inspect_worktree(&repository_path)
            .await
            .expect("initial observation");
        let first = RepositoryBasis::new(RepositoryBasisParts {
            repository: key.clone(),
            revision: RepositoryRevision::INITIAL,
            predecessor: None,
            established_workspace_epoch: WorkspaceEpoch::INITIAL,
            kind: RepositoryChangeKind::Attach,
            observation: first_observation,
            impact: RepositoryImpact::EntireRepository,
            provenance: None,
        })
        .expect("attachment basis");

        std::fs::write(
            repository_directory.path().join("tracked.txt"),
            b"changed\n",
        )
        .expect("change fixture");
        commit_all(repository_directory.path(), "role-owned change");
        let second_observation = owner
            .git
            .inspect_worktree(&repository_path)
            .await
            .expect("changed observation");
        let next_revision = RepositoryRevision::INITIAL
            .checked_next()
            .expect("next repository revision");
        let next_epoch = WorkspaceEpoch::INITIAL
            .checked_next()
            .expect("next workspace epoch");
        let attempt = "P01/I01/S01/C01/T01/V01/W01"
            .parse::<crate::RoleAttemptPath>()
            .expect("worker attempt");
        let adopted = RepositoryBasis::new(RepositoryBasisParts {
            repository: key.clone(),
            revision: next_revision,
            predecessor: Some(RepositoryRevision::INITIAL),
            established_workspace_epoch: next_epoch,
            kind: RepositoryChangeKind::Adopt,
            observation: second_observation,
            impact: RepositoryImpact::Paths(
                crate::RepositoryPaths::new(vec![
                    RepoPath::parse("tracked.txt").expect("tracked path"),
                ])
                .expect("path impact"),
            ),
            provenance: Some(RepositoryChangeProvenance::Role(attempt)),
        })
        .expect("role-owned basis");
        let ledger = RepositoryLedger::new(
            crate::RepositoryAttachment::from_basis(&adopted),
            vec![first, adopted],
        )
        .expect("repository ledger");
        let repositories = BTreeMap::from([(key, ledger)]);

        let error = validate_repository_span_bijection(&BTreeMap::new(), &repositories)
            .expect_err("role-owned basis must be claimed by lifecycle span evidence");
        assert_eq!(error.kind(), ErrorKind::CorruptState);

        owner.git.shutdown().await.expect("Git shutdown");
    }

    #[tokio::test]
    async fn equivalent_reattachment_blocks_a_live_physical_worker_owner() {
        let (_database_directory, mut owner) = owner().await;
        let repository_directory = repository();
        let repository_path = repository_path(&repository_directory);
        let key = repository_key();
        let observation = owner
            .git
            .inspect_worktree(&repository_path)
            .await
            .expect("repository observation");
        let scope = crate::GitScope::new(
            key.repository().clone(),
            crate::GitSelector::Exact(RepoPath::parse("tracked.txt").expect("tracked path")),
        );
        let source = SourceBasis::new(vec![SourceRevision::new(
            scope.clone(),
            RepositoryRevision::INITIAL,
        )])
        .expect("source basis");
        let physical = pisct_git::SpanBasis::capture(
            &observation,
            crate::repository::change_scope(std::slice::from_ref(&scope)).expect("physical scope"),
        )
        .expect("span basis");
        let repository_span = RepositorySpanBasis::new(key.clone(), source.clone(), physical)
            .expect("repository span basis");
        let revision = "P01/I01/S01/C01/T01/V01"
            .parse::<crate::RevisionPath>()
            .expect("task revision");
        let evidence_basis = EvidenceBasis::new(
            vec![revision],
            crate::ProjectRevision::INITIAL,
            crate::CheckPolicyBasis::new("checks-v1").expect("check policy"),
            crate::ToolchainBasis::new("toolchain-v1").expect("toolchain"),
            crate::ConfigurationBasis::new("configuration-v1").expect("configuration"),
            source.clone(),
            None,
        )
        .expect("evidence basis");
        let package = crate::EvidencePackage::new(evidence_basis, Vec::new())
            .expect("base evidence package")
            .with_repository_spans(vec![repository_span])
            .expect("package with physical span");
        let attempt =
            crate::RoleAttemptPath::new(revision, crate::RoleKind::Worker, AttemptNumber::INITIAL);
        let assignment = RoleAssignment::for_action(
            attempt,
            crate::ActionKind::TaskImplementation,
            crate::ActionTarget::Revision(revision),
            AssignmentEvidence::Lifecycle(package),
        )
        .expect("source-mutating assignment");
        let record =
            crate::RoleAttemptRecord::new(assignment, None, None).expect("live role record");
        let authority = LifecycleBasisAuthority::new(
            crate::CheckPolicyBasis::new("checks-v1").expect("check policy"),
            crate::ToolchainBasis::new("toolchain-v1").expect("toolchain"),
            crate::ConfigurationBasis::new("configuration-v1").expect("configuration"),
            source,
            None,
        );
        let projection = crate::LifecycleProjection::new(
            revision.path().project(),
            LifecycleBasisState::Current(authority),
            vec![record],
            Vec::new(),
            Vec::new(),
            &crate::CoreLimits::default(),
        )
        .expect("lifecycle projection");
        owner.lifecycles.insert(
            ProjectKey::new(key.workspace().clone(), revision.path().project()),
            LifecycleState::from_projection(&projection, &crate::CoreLimits::default())
                .expect("lifecycle state"),
        );

        let (affected, blockers) = owner.repository_impact(&key, &RepositoryImpact::None);
        assert!(affected.is_empty());
        assert_eq!(blockers.len(), 1);
        assert_eq!(
            blockers[0].owner(),
            crate::LiveLifecycleOwner::Role(attempt)
        );
        RepositoryChangePreview::new(RepositoryChangePreviewParts {
            repository: key,
            guard: WorkspaceGuard::Exact(WorkspaceEpoch::INITIAL),
            previous_revision: Some(RepositoryRevision::INITIAL),
            next_revision: RepositoryRevision::INITIAL
                .checked_next()
                .expect("next revision"),
            kind: RepositoryChangeKind::Reattach,
            head: crate::RepositoryHeadIdentity::new(
                observation.head().reference().clone(),
                observation.head().commit().clone(),
            ),
            impact: RepositoryImpact::None,
            affected_projects: affected,
            blockers,
        })
        .expect("equivalent reattachment may report physical-only blockers");

        owner.git.shutdown().await.expect("Git shutdown");
    }

    #[tokio::test]
    async fn empty_commit_span_cannot_fabricate_repository_impact() {
        let (_database_directory, owner) = owner().await;
        let repository_directory = repository();
        let repository_path = repository_path(&repository_directory);
        let observation = owner
            .git
            .inspect_worktree(&repository_path)
            .await
            .expect("basis observation");
        let basis = pisct_git::SpanBasis::capture(
            &observation,
            pisct_git::ChangeScope::entire_repository(),
        )
        .expect("span basis");
        git(
            repository_directory.path(),
            &[
                "-c",
                "user.name=PISCT Test",
                "-c",
                "user.email=pisct@example.invalid",
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "empty",
            ],
        );
        let evidence = owner.git.derive_span(&basis).await.expect("empty span");
        let error = span_changed_paths(&evidence).expect_err("empty commits have no path impact");
        assert_eq!(error.kind(), ErrorKind::InvalidTransition);
        assert_eq!(error.phase(), Phase::Repository);

        owner.git.shutdown().await.expect("Git shutdown");
    }

    #[tokio::test]
    async fn persisted_physical_spans_decode_without_native_foreign_paths() {
        fn make_identity_foreign(identity: &mut serde_json::Value) {
            let (platform, root) = if cfg!(windows) {
                ("unix", "/foreign/repository")
            } else {
                ("windows", "C:/foreign/repository")
            };
            for (field, suffix) in [
                ("repository_directory", "/.git"),
                ("worktree_root", ""),
                ("git_directory", "/.git"),
            ] {
                identity[field] = serde_json::json!({
                    "platform": platform,
                    "path": format!("{root}{suffix}"),
                });
            }
        }

        let (_database_directory, owner) = owner().await;
        let repository_directory = repository();
        let repository_path = repository_path(&repository_directory);
        let key = repository_key();
        let scope = crate::GitScope::new(
            key.repository().clone(),
            crate::GitSelector::Exact(RepoPath::parse("tracked.txt").expect("tracked path")),
        );
        let before_source = SourceBasis::new(vec![SourceRevision::new(
            scope.clone(),
            RepositoryRevision::INITIAL,
        )])
        .expect("before source");
        let before_observation = owner
            .git
            .inspect_worktree(&repository_path)
            .await
            .expect("before observation");
        let physical = pisct_git::SpanBasis::capture(
            &before_observation,
            crate::repository::change_scope(std::slice::from_ref(&scope)).expect("physical scope"),
        )
        .expect("physical basis");
        let assignment =
            RepositorySpanBasis::new(key.clone(), before_source.clone(), physical.clone())
                .expect("assignment span");

        std::fs::write(
            repository_directory.path().join("tracked.txt"),
            b"changed\n",
        )
        .expect("change fixture");
        commit_all(repository_directory.path(), "portable span");
        let evidence = owner
            .git
            .derive_span(&physical)
            .await
            .expect("span evidence");
        let after_observation = owner
            .git
            .inspect_worktree(&repository_path)
            .await
            .expect("after observation");
        let next = RepositoryRevision::INITIAL
            .checked_next()
            .expect("next revision");
        let after_source =
            SourceBasis::new(vec![SourceRevision::new(scope, next)]).expect("after source");
        let returned =
            RepositorySpanEvidence::new(key.clone(), before_source, after_source, evidence.clone())
                .expect("returned span");

        let mut assignment_wire = serde_json::to_value(&assignment).expect("assignment wire");
        make_identity_foreign(&mut assignment_wire["basis"]["observation"]["identity"]);
        let foreign_assignment = serde_json::from_value::<RepositorySpanBasis>(assignment_wire)
            .expect("foreign assignment history decodes");
        assert_eq!(
            foreign_assignment
                .native_basis()
                .expect_err("foreign operation requires reattachment")
                .kind(),
            ErrorKind::Unavailable
        );

        let mut returned_wire = serde_json::to_value(&returned).expect("returned wire");
        make_identity_foreign(&mut returned_wire["evidence"]["identity"]);
        serde_json::from_value::<RepositorySpanEvidence>(returned_wire)
            .expect("foreign returned-span history decodes");

        let first = RepositoryBasis::new(RepositoryBasisParts {
            repository: key.clone(),
            revision: RepositoryRevision::INITIAL,
            predecessor: None,
            established_workspace_epoch: WorkspaceEpoch::INITIAL,
            kind: RepositoryChangeKind::Attach,
            observation: before_observation,
            impact: RepositoryImpact::EntireRepository,
            provenance: None,
        })
        .expect("initial basis");
        let adopted = RepositoryBasis::new_with_span_proof(
            RepositoryBasisParts {
                repository: key,
                revision: next,
                predecessor: Some(RepositoryRevision::INITIAL),
                established_workspace_epoch: WorkspaceEpoch::INITIAL
                    .checked_next()
                    .expect("next epoch"),
                kind: RepositoryChangeKind::Adopt,
                observation: after_observation.clone(),
                impact: crate::repository::span_impact(&evidence).expect("path impact"),
                provenance: None,
            },
            Some(evidence),
        )
        .expect("manual path basis");
        let mut history_wire = serde_json::to_value(vec![first, adopted]).expect("history wire");
        for basis in history_wire.as_array_mut().expect("history array") {
            make_identity_foreign(&mut basis["whole_repository_basis"]["observation"]["identity"]);
            if !basis["span_proof"].is_null() {
                make_identity_foreign(&mut basis["span_proof"]["identity"]);
            }
        }
        let mut tampered_history_wire = history_wire.clone();
        tampered_history_wire[1]["whole_repository_basis"]["observation"]["identity"]["git_directory"]
            ["path"] = serde_json::json!(if cfg!(windows) {
            "/foreign/other.git"
        } else {
            "C:/foreign/other.git"
        });
        let tampered_history =
            serde_json::from_value::<Vec<RepositoryBasis>>(tampered_history_wire)
                .expect("each portable basis remains intrinsically valid");
        assert_eq!(
            RepositoryLedger::new(
                crate::RepositoryAttachment::from_basis(
                    tampered_history.last().expect("adopted basis exists"),
                ),
                tampered_history,
            )
            .expect_err("path proof must bind the adopted physical identity")
            .kind(),
            ErrorKind::CorruptState,
        );
        let history = serde_json::from_value::<Vec<RepositoryBasis>>(history_wire)
            .expect("foreign repository proof history decodes");
        RepositoryLedger::new(
            crate::RepositoryAttachment::from_basis(history.last().expect("adopted basis exists")),
            history.clone(),
        )
        .expect("foreign portable history validates without native access");

        let third = next.checked_next().expect("third repository revision");
        let third_epoch = WorkspaceEpoch::INITIAL
            .checked_next()
            .and_then(WorkspaceEpoch::checked_next)
            .expect("third workspace epoch");
        let equivalent = RepositoryBasis::new(RepositoryBasisParts {
            repository: assignment.repository().clone(),
            revision: third,
            predecessor: Some(next),
            established_workspace_epoch: third_epoch,
            kind: RepositoryChangeKind::Reattach,
            observation: after_observation.clone(),
            impact: RepositoryImpact::None,
            provenance: None,
        })
        .expect("native equivalent reattachment");
        let mut equivalent_history = history.clone();
        equivalent_history.push(equivalent);
        let equivalent_wire =
            serde_json::to_value(&equivalent_history).expect("portable equivalent history");
        let equivalent_reload = serde_json::from_value::<Vec<RepositoryBasis>>(equivalent_wire)
            .expect("equivalent reattachment reload");
        let equivalent_ledger = RepositoryLedger::new(
            crate::RepositoryAttachment::from_basis(
                equivalent_reload.last().expect("equivalent basis"),
            ),
            equivalent_reload,
        )
        .expect("foreign-to-native equivalent history remains valid");
        assert!(matches!(
            equivalent_ledger.current_basis().impact(),
            RepositoryImpact::None
        ));

        std::fs::write(
            repository_directory.path().join("tracked.txt"),
            b"diverged\n",
        )
        .expect("write divergent fixture");
        commit_all(repository_directory.path(), "divergent native reattachment");
        let divergent_observation = owner
            .git
            .inspect_worktree(&repository_path)
            .await
            .expect("divergent observation");
        let divergent = RepositoryBasis::new(RepositoryBasisParts {
            repository: assignment.repository().clone(),
            revision: third,
            predecessor: Some(next),
            established_workspace_epoch: third_epoch,
            kind: RepositoryChangeKind::Reattach,
            observation: divergent_observation,
            impact: RepositoryImpact::EntireRepository,
            provenance: None,
        })
        .expect("native divergent reattachment");
        let mut divergent_history = history;
        divergent_history.push(divergent);
        let divergent_ledger = RepositoryLedger::new(
            crate::RepositoryAttachment::from_basis(
                divergent_history.last().expect("divergent basis"),
            ),
            divergent_history,
        )
        .expect("foreign-to-native divergent history remains valid");
        assert!(matches!(
            divergent_ledger.current_basis().impact(),
            RepositoryImpact::EntireRepository
        ));

        owner.git.shutdown().await.expect("Git shutdown");
    }

    #[tokio::test]
    async fn foreign_current_attachment_reattaches_through_public_core_flow() {
        let database_directory = tempfile::tempdir().expect("temporary database directory");
        let database_path = database_directory.path().join("core.db");
        let native_repository = repository();
        let native_path = repository_path(&native_repository);
        let repository_key = repository_key();
        let project = ProjectKey::new(
            repository_key.workspace().clone(),
            "P01".parse().expect("project path"),
        );
        let scope = crate::GitScope::new(
            repository_key.repository().clone(),
            crate::GitSelector::Exact(RepoPath::parse("tracked.txt").expect("tracked path")),
        );
        let (plan, task_path) = single_task_scoped_draft_plan(&project, scope.clone());
        let limits = crate::CoreLimits::default();
        let config = CoreConfig::new(limits.clone()).expect("configuration");

        let database = Database::open(&database_path).await.expect("database");
        let git = GitRuntime::new(GitLimits::default()).expect("git runtime");
        let owner = CoreOwner::open(database, git, config.clone())
            .await
            .expect("core owner");
        let handle = owner.handle();
        let serving = tokio::spawn(owner.run());

        let QueryResult::RepositoryPreview(attach) = handle
            .query(Query::RepositoryPreview(
                RepositoryPreviewQuery::new(repository_key.clone(), native_path.clone())
                    .expect("attachment preview request"),
            ))
            .await
            .expect("attachment preview")
        else {
            panic!("unexpected attachment preview result");
        };
        assert_eq!(attach.kind(), RepositoryChangeKind::Attach);
        let CommandResult::RepositoryConfirmed(attached) = handle
            .command(Command::ConfirmRepository(
                ConfirmRepository::new(attach, native_path.clone())
                    .expect("attachment confirmation"),
            ))
            .await
            .expect("attach repository")
        else {
            panic!("unexpected attachment result");
        };
        assert_eq!(
            attached.attachment().current_revision(),
            RepositoryRevision::INITIAL
        );

        let CommandResult::DraftCurrent(created) = handle
            .command(Command::CreateProjectDraft(
                CreateProjectDraft::new(project.clone(), plan).expect("project draft"),
            ))
            .await
            .expect("create project")
        else {
            panic!("unexpected project creation result");
        };
        let confirmed =
            accept_draft_through_handle(&handle, &project, created.epoch(), created.draft()).await;
        let basis = LifecycleBasisAuthority::new(
            crate::CheckPolicyBasis::new("checks-v1").expect("check policy"),
            crate::ToolchainBasis::new("toolchain-v1").expect("toolchain"),
            crate::ConfigurationBasis::new("configuration-v1").expect("configuration basis"),
            SourceBasis::new(vec![SourceRevision::new(
                scope,
                RepositoryRevision::INITIAL,
            )])
            .expect("source basis"),
            None,
        );
        let CommandResult::LifecycleBasisEstablished(established) = handle
            .command(Command::EstablishLifecycleBasis(
                crate::EstablishLifecycleBasis::new(project.clone(), confirmed.epoch(), basis)
                    .expect("lifecycle basis request"),
            ))
            .await
            .expect("establish lifecycle basis")
        else {
            panic!("unexpected lifecycle-basis result");
        };

        let QueryResult::AcceptedPlanning(initial_planning) = handle
            .query(Query::AcceptedPlanning(crate::AcceptedPlanningQuery::new(
                project.clone(),
                established.epoch(),
            )))
            .await
            .expect("accepted planning")
        else {
            panic!("unexpected accepted-planning result");
        };
        let task_revision = initial_planning
            .selection()
            .iter()
            .find_map(|(path, revision)| (*path == task_path).then_some(*revision))
            .expect("selected task revision");
        let QueryResult::Lifecycle(initial_lifecycle) = handle
            .query(Query::Lifecycle(crate::LifecycleQuery::new(
                project.clone(),
            )))
            .await
            .expect("initial lifecycle")
        else {
            panic!("unexpected lifecycle result");
        };
        let QueryResult::ActionAuthority(initial_authority) = handle
            .query(Query::ActionAuthority(
                crate::ActionAuthorityQuery::new(
                    project.clone(),
                    crate::ActionKind::TaskImplementation,
                    crate::ActionTarget::Revision(task_revision),
                )
                .expect("task authority request"),
            ))
            .await
            .expect("initial task authority")
        else {
            panic!("unexpected action-authority result");
        };
        assert!(initial_authority.is_ready());

        handle.shutdown().cancel();
        serving.await.expect("owner task").expect("clean shutdown");

        let foreign_revision =
            seed_foreign_current_attachment(&database_path, &repository_key, limits.clone()).await;

        let database = Database::open(&database_path)
            .await
            .expect("database reopens");
        let git = GitRuntime::new(GitLimits::default()).expect("git runtime");
        let owner = CoreOwner::open(database, git, config.clone())
            .await
            .expect("core opens with foreign current attachment");
        let handle = owner.handle();
        let serving = tokio::spawn(owner.run());

        let QueryResult::AcceptedPlanning(foreign_planning) = handle
            .query(Query::AcceptedPlanning(crate::AcceptedPlanningQuery::new(
                project.clone(),
                established.epoch(),
            )))
            .await
            .expect("planning survives foreign reload")
        else {
            panic!("unexpected accepted-planning result");
        };
        assert_eq!(foreign_planning, initial_planning);
        assert_eq!(
            handle
                .query(Query::Lifecycle(crate::LifecycleQuery::new(
                    project.clone(),
                )))
                .await
                .expect_err("foreign physical authority requires explicit reattachment")
                .kind(),
            ErrorKind::Unavailable
        );

        let QueryResult::RepositoryPreview(equivalent) = handle
            .query(Query::RepositoryPreview(
                RepositoryPreviewQuery::new(repository_key.clone(), native_path.clone())
                    .expect("equivalent reattachment request"),
            ))
            .await
            .expect("equivalent reattachment preview")
        else {
            panic!("unexpected repository-preview result");
        };
        assert_eq!(equivalent.kind(), RepositoryChangeKind::Reattach);
        assert_eq!(equivalent.impact(), &RepositoryImpact::None);
        assert!(equivalent.affected_projects().is_empty());
        let CommandResult::RepositoryConfirmed(equivalent_confirmation) = handle
            .command(Command::ConfirmRepository(
                ConfirmRepository::new(equivalent, native_path.clone())
                    .expect("equivalent confirmation request"),
            ))
            .await
            .expect("confirm equivalent native reattachment")
        else {
            panic!("unexpected repository confirmation result");
        };
        assert_eq!(
            equivalent_confirmation.attachment().current_revision(),
            foreign_revision
                .checked_next()
                .expect("equivalent repository revision")
        );

        let QueryResult::AcceptedPlanning(equivalent_planning) = handle
            .query(Query::AcceptedPlanning(crate::AcceptedPlanningQuery::new(
                project.clone(),
                established.epoch(),
            )))
            .await
            .expect("planning survives equivalent reattachment")
        else {
            panic!("unexpected accepted-planning result");
        };
        let QueryResult::Lifecycle(equivalent_lifecycle) = handle
            .query(Query::Lifecycle(crate::LifecycleQuery::new(
                project.clone(),
            )))
            .await
            .expect("evidence survives equivalent reattachment")
        else {
            panic!("unexpected lifecycle result");
        };
        assert_eq!(equivalent_planning, initial_planning);
        assert_eq!(equivalent_lifecycle, initial_lifecycle);

        handle.shutdown().cancel();
        serving.await.expect("owner task").expect("clean shutdown");

        let database = Database::open(&database_path)
            .await
            .expect("database reopens");
        let git = GitRuntime::new(GitLimits::default()).expect("git runtime");
        let owner = CoreOwner::open(database, git, config)
            .await
            .expect("core reloads after equivalent native reattachment");
        let handle = owner.handle();
        let serving = tokio::spawn(owner.run());
        let QueryResult::AcceptedPlanning(reloaded_planning) = handle
            .query(Query::AcceptedPlanning(crate::AcceptedPlanningQuery::new(
                project.clone(),
                established.epoch(),
            )))
            .await
            .expect("reload preserves planning")
        else {
            panic!("unexpected accepted-planning result");
        };
        let QueryResult::Lifecycle(reloaded_lifecycle) = handle
            .query(Query::Lifecycle(crate::LifecycleQuery::new(
                project.clone(),
            )))
            .await
            .expect("reload preserves evidence")
        else {
            panic!("unexpected lifecycle result");
        };
        assert_eq!(reloaded_planning, initial_planning);
        assert_eq!(reloaded_lifecycle, initial_lifecycle);

        let divergent_repository = repository();
        std::fs::write(
            divergent_repository.path().join("tracked.txt"),
            b"divergent native target\n",
        )
        .expect("write divergent target");
        commit_all(divergent_repository.path(), "divergent native target");
        let divergent_path = repository_path(&divergent_repository);
        let QueryResult::RepositoryPreview(divergent) = handle
            .query(Query::RepositoryPreview(
                RepositoryPreviewQuery::new(repository_key.clone(), divergent_path.clone())
                    .expect("divergent reattachment request"),
            ))
            .await
            .expect("divergent reattachment preview")
        else {
            panic!("unexpected repository-preview result");
        };
        assert_eq!(divergent.kind(), RepositoryChangeKind::Reattach);
        assert_eq!(divergent.impact(), &RepositoryImpact::EntireRepository);
        assert_eq!(
            divergent.affected_projects(),
            std::slice::from_ref(&project)
        );
        let CommandResult::RepositoryConfirmed(_) = handle
            .command(Command::ConfirmRepository(
                ConfirmRepository::new(divergent, divergent_path)
                    .expect("divergent confirmation request"),
            ))
            .await
            .expect("confirm divergent native reattachment")
        else {
            panic!("unexpected repository confirmation result");
        };

        let QueryResult::ActionAuthority(stale_authority) = handle
            .query(Query::ActionAuthority(
                crate::ActionAuthorityQuery::new(
                    project.clone(),
                    crate::ActionKind::TaskImplementation,
                    crate::ActionTarget::Revision(task_revision),
                )
                .expect("task authority request"),
            ))
            .await
            .expect("stale task authority")
        else {
            panic!("unexpected action-authority result");
        };
        assert!(
            stale_authority
                .blockers()
                .contains(&crate::LifecycleBlocker::StaleEvidence),
            "whole-repository divergence must stale the affected lifecycle authority: {:?}",
            stale_authority.blockers()
        );
        let QueryResult::Lifecycle(stale_lifecycle) = handle
            .query(Query::Lifecycle(crate::LifecycleQuery::new(project)))
            .await
            .expect("stale lifecycle remains readable")
        else {
            panic!("unexpected lifecycle result");
        };
        assert_eq!(
            stale_lifecycle.projection().basis(),
            initial_lifecycle.projection().basis(),
            "adoption records new repository authority without fabricating lifecycle evidence"
        );

        handle.shutdown().cancel();
        serving.await.expect("owner task").expect("clean shutdown");
    }

    #[test]
    fn candidate_impact_expands_over_exact_ancestor_and_descendant_selected_paths() {
        let project = "P01".parse::<crate::PlanningPath>().expect("project");
        let initiative = "P01/I01"
            .parse::<crate::PlanningPath>()
            .expect("initiative");
        let sequence = "P01/I01/S01"
            .parse::<crate::PlanningPath>()
            .expect("sequence");
        let cycle = "P01/I01/S01/C01"
            .parse::<crate::PlanningPath>()
            .expect("cycle");
        let task = "P01/I01/S01/C01/T01"
            .parse::<crate::PlanningPath>()
            .expect("task");
        let sibling = "P01/I01/S01/C02/T01"
            .parse::<crate::PlanningPath>()
            .expect("sibling task");
        let selected = BTreeSet::from([project, initiative, sequence, cycle, task, sibling]);

        assert_eq!(
            expanded_candidate_impact(&[task], &selected),
            BTreeSet::from([project, initiative, sequence, cycle, task])
        );
        assert_eq!(
            expanded_candidate_impact(&[cycle], &selected),
            BTreeSet::from([project, initiative, sequence, cycle, task])
        );
        assert!(!expanded_candidate_impact(&[task], &selected).contains(&sibling));
    }

    #[test]
    fn compiled_confirmation_blocks_exact_ancestor_and_descendant_live_owners() {
        use crate::program::coordination as c;

        let key = ProjectKey::new(
            WorkspaceName::new("workspace").expect("workspace"),
            "P01".parse::<ProjectPath>().expect("project"),
        );
        let project = "P01".parse::<crate::PlanningPath>().expect("project");
        let initiative = "P01/I01"
            .parse::<crate::PlanningPath>()
            .expect("initiative");
        let cycle = "P01/I01/S01/C01"
            .parse::<crate::PlanningPath>()
            .expect("cycle");
        let task = "P01/I01/S01/C01/T01"
            .parse::<crate::PlanningPath>()
            .expect("task");
        let sibling = "P01/I01/S01/C02/T01"
            .parse::<crate::PlanningPath>()
            .expect("sibling");
        let selected = BTreeSet::from([project, initiative, cycle, task, sibling]);
        let affected = expanded_candidate_impact(&[cycle], &selected);

        for live_path in [cycle, task, initiative] {
            let candidate = c::CandidateKey("candidate".to_owned());
            let review = c::InstanceKey("review".to_owned());
            let mut snapshot = c::Snapshot::new(MachineSourceBasis::from_bytes(b"overlap"));
            snapshot.insert::<c::candidate_declared::Relation>(c::candidate_declared::Row {
                candidate: candidate.clone(),
                project: machine_project_key(&key),
            });
            snapshot.insert::<c::candidate_basis_complete::Relation>(
                c::candidate_basis_complete::Row {
                    candidate: candidate.clone(),
                },
            );
            snapshot.insert::<c::candidate_review::Relation>(c::candidate_review::Row {
                candidate: candidate.clone(),
                instance: review.clone(),
            });
            snapshot.insert::<c::action_accepted::Relation>(c::action_accepted::Row {
                instance: review,
            });
            for path in &affected {
                snapshot.insert::<c::candidate_affects::Relation>(c::candidate_affects::Row {
                    candidate: candidate.clone(),
                    path: crate::lifecycle::machine_selected_path_key(&key, *path),
                });
            }
            snapshot.insert::<c::live_attempt::Relation>(c::live_attempt::Row {
                attempt: c::AttemptKey("live".to_owned()),
                path: crate::lifecycle::machine_selected_path_key(&key, live_path),
            });
            let machine = c::Machine::from_snapshot(snapshot).expect("compiled state");
            assert!(
                machine
                    .query::<c::candidate_confirmable::Relation>(
                        &c::candidate_confirmable::Pattern::default(),
                    )
                    .expect("confirmation authority")
                    .is_empty(),
                "{live_path} must conflict with the changed cycle",
            );
        }

        assert!(!affected.contains(&sibling));
    }

    #[tokio::test]
    async fn shutdown_closes_admission_and_drains_an_admitted_query() {
        let (_directory, owner) = owner().await;
        let handle = owner.handle();
        let shutdown = owner.shutdown();
        let query = tokio::spawn(async move { handle.query(missing_query()).await });
        tokio::task::yield_now().await;
        shutdown.cancel();

        assert_eq!(
            owner.run().await.expect("drained shutdown"),
            ServeExit::ShutdownRequested
        );
        assert_eq!(
            query
                .await
                .expect("query task")
                .expect_err("missing project")
                .kind(),
            ErrorKind::NotFound
        );
    }

    #[tokio::test]
    async fn dropping_every_handle_ends_the_owner_after_drain() {
        let (_directory, owner) = owner().await;
        let handle = owner.handle();
        drop(handle);
        assert_eq!(
            owner.run().await.expect("owner exit"),
            ServeExit::HandlesDropped
        );
    }

    #[tokio::test]
    async fn post_shutdown_admission_is_rejected() {
        let (_directory, owner) = owner().await;
        let handle = owner.handle();
        owner.shutdown().cancel();
        assert_eq!(
            handle
                .query(missing_query())
                .await
                .expect_err("shutdown")
                .kind(),
            ErrorKind::Shutdown
        );
        owner.run().await.expect("shutdown");
    }

    #[tokio::test]
    async fn cancelling_the_run_waiter_does_not_drop_owned_authority() {
        let (_directory, owner) = owner().await;
        let handle = owner.handle();
        let shutdown = owner.shutdown();
        let waiter = owner.run();
        drop(waiter);

        let (_, command) = draft_command();
        assert!(matches!(
            handle
                .command(command)
                .await
                .expect("detached owner completes admitted command"),
            CommandResult::DraftCurrent(_)
        ));
        shutdown.cancel();
        assert_eq!(
            handle
                .query(missing_query())
                .await
                .expect_err("shutdown closes detached owner admission")
                .kind(),
            ErrorKind::Shutdown
        );
        handle.sender.closed().await;
    }

    #[tokio::test]
    async fn saturated_mailbox_does_not_queue_past_the_configured_bound() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let database = Database::open(directory.path().join("core.db"))
            .await
            .expect("database");
        let git = GitRuntime::new(GitLimits::default()).expect("git runtime");
        let limits = crate::CoreLimits::new(
            4_096,
            128,
            512,
            8,
            1024 * 1024,
            1024 * 1024,
            128,
            1_024,
            64,
            64,
            1,
        )
        .expect("one-slot limits");
        let owner = CoreOwner::open(
            database,
            git,
            CoreConfig::new(limits).expect("configuration"),
        )
        .await
        .expect("core owner");
        let handle = owner.handle();
        let (first_response, first_waiter) = oneshot::channel();
        handle
            .admit(Request::Query {
                query: missing_query(),
                response: first_response,
            })
            .await
            .expect("first admission");

        let blocked_handle = handle.clone();
        let blocked = tokio::spawn(async move { blocked_handle.query(missing_query()).await });
        tokio::task::yield_now().await;
        assert!(!blocked.is_finished());

        owner.shutdown().cancel();
        assert_eq!(
            blocked
                .await
                .expect("blocked caller")
                .expect_err("closed admission")
                .kind(),
            ErrorKind::Shutdown
        );
        assert_eq!(
            owner.run().await.expect("drained shutdown"),
            ServeExit::ShutdownRequested
        );
        assert_eq!(
            first_waiter
                .await
                .expect("first response")
                .expect_err("missing project")
                .kind(),
            ErrorKind::NotFound
        );
    }

    #[tokio::test]
    async fn caller_cancellation_before_mailbox_admission_has_no_authoritative_effect() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let database_path = directory.path().join("core.db");
        let database = Database::open(&database_path).await.expect("database");
        let git = GitRuntime::new(GitLimits::default()).expect("git runtime");
        let limits = crate::CoreLimits::new(
            4_096,
            128,
            512,
            8,
            1024 * 1024,
            1024 * 1024,
            128,
            1_024,
            64,
            64,
            1,
        )
        .expect("one-slot limits");
        let config = CoreConfig::new(limits).expect("configuration");
        let owner = CoreOwner::open(database, git, config.clone())
            .await
            .expect("core owner");
        let handle = owner.handle();

        let (first_response, first_waiter) = oneshot::channel();
        handle
            .admit(Request::Query {
                query: missing_query(),
                response: first_response,
            })
            .await
            .expect("first admission fills the mailbox");

        let (cancelled_project, cancelled_command) =
            project_draft_command("workspace", "P01", "must never be admitted");
        let mut waiting = Box::pin(handle.command(cancelled_command));
        std::future::poll_fn(|context| {
            assert!(
                waiting.as_mut().poll(context).is_pending(),
                "a command cannot be admitted while the sole slot is occupied"
            );
            std::task::Poll::Ready(())
        })
        .await;
        drop(waiting);

        let serving = tokio::spawn(owner.run());
        assert_eq!(
            first_waiter
                .await
                .expect("first response")
                .expect_err("missing project")
                .kind(),
            ErrorKind::NotFound
        );

        let (recovery_project, recovery_command) =
            project_draft_command("workspace", "P02", "capacity recovered");
        assert!(matches!(
            handle
                .command(recovery_command)
                .await
                .expect("next command is admitted in FIFO order"),
            CommandResult::DraftCurrent(_)
        ));
        assert_eq!(
            handle
                .query(Query::Project(crate::ProjectQuery::new(
                    cancelled_project.clone(),
                )))
                .await
                .expect_err("cancelled command did not create its project")
                .kind(),
            ErrorKind::NotFound
        );
        assert!(matches!(
            handle
                .query(Query::Project(crate::ProjectQuery::new(
                    recovery_project.clone(),
                )))
                .await
                .expect("recovery project persisted"),
            QueryResult::Project(_)
        ));

        handle.shutdown().cancel();
        serving.await.expect("owner task").expect("clean shutdown");

        let database = Database::open(database_path)
            .await
            .expect("database reopens");
        let git = GitRuntime::new(GitLimits::default()).expect("git runtime");
        let reloaded = CoreOwner::open(database, git, config)
            .await
            .expect("core reload");
        assert!(reloaded.project(&cancelled_project).is_err());
        assert!(reloaded.project(&recovery_project).is_ok());
        reloaded.git.shutdown().await.expect("Git shutdown");
    }

    #[tokio::test]
    async fn admitted_command_survives_a_dropped_caller_and_restart() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("core.db");
        let database = Database::open(&path).await.expect("database");
        let git = GitRuntime::new(GitLimits::default()).expect("git runtime");
        let owner = CoreOwner::open(database, git, CoreConfig::default())
            .await
            .expect("core owner");
        let handle = owner.handle();
        let (project, command) = draft_command();
        let retry = command.clone();
        let (response, caller) = oneshot::channel();
        handle
            .admit(Request::Command {
                command: Box::new(command),
                response,
            })
            .await
            .expect("admitted command");
        drop(caller);
        drop(handle);
        assert_eq!(
            owner.run().await.expect("owner drain"),
            ServeExit::HandlesDropped
        );

        let database = Database::open(&path).await.expect("reopened database");
        let git = GitRuntime::new(GitLimits::default()).expect("git runtime");
        let owner = CoreOwner::open(database, git, CoreConfig::default())
            .await
            .expect("reopened core");
        let handle = owner.handle();
        let shutdown = owner.shutdown();
        let serving = tokio::spawn(owner.run());
        let recovered = handle
            .command(retry)
            .await
            .expect("equal natural retry recovers prior result");
        let CommandResult::DraftCurrent(recovered) = recovered else {
            panic!("unexpected retry result");
        };
        assert_eq!(recovered.epoch(), ProjectEpoch::INITIAL);
        assert_eq!(recovered.draft(), crate::DraftRevision::INITIAL);

        let (_, conflicting) = draft_command_with_body("Different scope.");
        assert_eq!(
            handle
                .command(conflicting)
                .await
                .expect_err("different meaning conflicts")
                .kind(),
            ErrorKind::Conflict
        );
        let snapshot = match handle
            .query(Query::Project(crate::ProjectQuery::new(project)))
            .await
            .expect("project query")
        {
            QueryResult::Project(snapshot) => snapshot,
            _ => panic!("unexpected query result"),
        };
        assert_eq!(snapshot.epoch(), ProjectEpoch::INITIAL);
        assert_eq!(snapshot.draft(), Some(crate::DraftRevision::INITIAL));
        shutdown.cancel();
        assert_eq!(
            serving.await.expect("owner task").expect("shutdown"),
            ServeExit::ShutdownRequested
        );
    }

    #[tokio::test]
    async fn losing_project_cas_reloads_the_winning_authority_before_serving_again() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("core.db");
        let first_database = Database::open(&path).await.expect("first database");
        // `pisct-db` deliberately has one file owner per process. Two core
        // owners can still model a stale CAS by consuming clones of that one
        // authority handle; independently reopening the file would test an
        // unsupported database topology and can retain a stale Turso view.
        let second_database = first_database.clone();
        let first = CoreOwner::open(
            first_database,
            GitRuntime::new(GitLimits::default()).expect("first git runtime"),
            CoreConfig::default(),
        )
        .await
        .expect("first owner");
        let second = CoreOwner::open(
            second_database,
            GitRuntime::new(GitLimits::default()).expect("second git runtime"),
            CoreConfig::default(),
        )
        .await
        .expect("second owner");
        let first_handle = first.handle();
        let second_handle = second.handle();
        let first_shutdown = first.shutdown();
        let second_shutdown = second.shutdown();
        let first_serving = tokio::spawn(first.run());
        let second_serving = tokio::spawn(second.run());

        let (project, winning_create) = draft_command_with_body("Winning scope.");
        first_handle
            .command(winning_create)
            .await
            .expect("winning creation");
        let (_, losing_create) = draft_command_with_body("Losing scope.");
        assert!(matches!(
            second_handle
                .command(losing_create)
                .await
                .expect_err("competing creation loses its CAS")
                .kind(),
            ErrorKind::Conflict | ErrorKind::Stale
        ));

        let first_draft = first_handle
            .query(Query::Draft(crate::ProjectQuery::new(project.clone())))
            .await
            .expect("winning draft query");
        let second_draft = second_handle
            .query(Query::Draft(crate::ProjectQuery::new(project)))
            .await
            .expect("loser reloads winner before its next query");
        assert_eq!(second_draft, first_draft);

        first_shutdown.cancel();
        second_shutdown.cancel();
        first_serving
            .await
            .expect("first owner task")
            .expect("first shutdown");
        second_serving
            .await
            .expect("second owner task")
            .expect("second shutdown");
    }

    async fn distinct_project_race(
        first_workspace: &str,
        first_code: &str,
        second_workspace: &str,
        second_code: &str,
    ) {
        let directory = tempfile::tempdir().expect("temporary directory");
        let database = Database::open(directory.path().join("core.db"))
            .await
            .expect("database");
        let first = CoreOwner::open(
            database.clone(),
            GitRuntime::new(GitLimits::default()).expect("first git runtime"),
            CoreConfig::default(),
        )
        .await
        .expect("first owner");
        let second = CoreOwner::open(
            database,
            GitRuntime::new(GitLimits::default()).expect("second git runtime"),
            CoreConfig::default(),
        )
        .await
        .expect("second owner");
        let first_handle = first.handle();
        let second_handle = second.handle();
        let first_shutdown = first.shutdown();
        let second_shutdown = second.shutdown();
        let first_serving = tokio::spawn(first.run());
        let second_serving = tokio::spawn(second.run());
        let (first_project, first_command) =
            project_draft_command(first_workspace, first_code, "First scope.");
        let (second_project, second_command) =
            project_draft_command(second_workspace, second_code, "Second scope.");

        first_handle
            .command(first_command)
            .await
            .expect("first creation");
        second_handle
            .command(second_command)
            .await
            .expect("second creation reconciles and replays once");
        for project in [first_project, second_project] {
            second_handle
                .query(Query::Project(crate::ProjectQuery::new(project)))
                .await
                .expect("reloaded authority contains both projects");
        }

        first_shutdown.cancel();
        second_shutdown.cancel();
        first_serving
            .await
            .expect("first owner task")
            .expect("first shutdown");
        second_serving
            .await
            .expect("second owner task")
            .expect("second shutdown");
    }

    #[tokio::test]
    async fn first_projects_in_one_workspace_serialize_through_the_workspace_guard() {
        distinct_project_race("workspace", "P01", "workspace", "P02").await;
    }

    #[tokio::test]
    async fn first_projects_in_distinct_workspaces_serialize_through_the_global_guard() {
        distinct_project_race("first", "P01", "second", "P01").await;
    }

    #[tokio::test]
    async fn retained_draft_history_recovers_an_exact_replacement_retry() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("core.db");
        let database = Database::open(&path).await.expect("database");
        let git = GitRuntime::new(GitLimits::default()).expect("git runtime");
        let owner = CoreOwner::open(database, git, CoreConfig::default())
            .await
            .expect("core owner");
        let handle = owner.handle();
        let shutdown = owner.shutdown();
        let serving = tokio::spawn(owner.run());

        let (project, create) = draft_command();
        let created = handle.command(create).await.expect("create project");
        let CommandResult::DraftCurrent(created) = created else {
            panic!("unexpected creation result");
        };
        let replacement = draft_plan(&project, "Replacement scope.");
        let replace = Command::ReplaceDraft(
            ReplaceDraft::new(
                project.clone(),
                created.epoch(),
                created.draft(),
                replacement.clone(),
            )
            .expect("valid replacement request"),
        );
        let replaced = handle
            .command(replace.clone())
            .await
            .expect("replace draft");
        let CommandResult::DraftCurrent(replaced) = replaced else {
            panic!("unexpected replacement result");
        };
        assert_eq!(replaced.epoch(), ProjectEpoch::new(2).expect("epoch"));
        assert_eq!(
            replaced.draft(),
            crate::DraftRevision::new(2).expect("draft")
        );
        shutdown.cancel();
        serving.await.expect("owner task").expect("shutdown");

        let database = Database::open(&path).await.expect("reopened database");
        let git = GitRuntime::new(GitLimits::default()).expect("git runtime");
        let owner = CoreOwner::open(database, git, CoreConfig::default())
            .await
            .expect("reopened core");
        let handle = owner.handle();
        let shutdown = owner.shutdown();
        let serving = tokio::spawn(owner.run());
        assert_eq!(
            handle.command(replace).await.expect("replacement retry"),
            CommandResult::DraftCurrent(replaced)
        );

        let changed = Command::ReplaceDraft(
            ReplaceDraft::new(
                project,
                created.epoch(),
                created.draft(),
                draft_plan(
                    &ProjectKey::new(
                        WorkspaceName::new("workspace").expect("workspace"),
                        "P01".parse::<ProjectPath>().expect("project"),
                    ),
                    "Conflicting replacement.",
                ),
            )
            .expect("valid conflicting replacement"),
        );
        assert_eq!(
            handle
                .command(changed)
                .await
                .expect_err("changed replacement conflicts")
                .kind(),
            ErrorKind::Conflict
        );
        shutdown.cancel();
        serving.await.expect("owner task").expect("shutdown");
    }

    #[tokio::test]
    async fn planning_review_uses_one_frozen_role_assignment_and_recovers_after_restart() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("core.db");
        let database = Database::open(&path).await.expect("database");
        let git = GitRuntime::new(GitLimits::default()).expect("git runtime");
        let owner = CoreOwner::open(database, git, CoreConfig::default())
            .await
            .expect("core owner");
        let handle = owner.handle();
        let shutdown = owner.shutdown();
        let serving = tokio::spawn(owner.run());

        let (project, create) = draft_command();
        let CommandResult::DraftCurrent(created) =
            handle.command(create).await.expect("create planning draft")
        else {
            panic!("unexpected create result");
        };
        let CommandResult::CandidatePublished(published) = handle
            .command(Command::PublishDraft(
                PublishDraft::new(
                    project.clone(),
                    created.epoch(),
                    created.draft(),
                    None,
                    None,
                )
                .expect("publication request"),
            ))
            .await
            .expect("publish candidate")
        else {
            panic!("unexpected publication result");
        };
        let checkout = Command::CheckoutRole(
            crate::CheckoutRole::new(
                project.clone(),
                published.epoch(),
                crate::workflow::candidate_package_action(),
                crate::ActionTarget::Candidate(published.candidate()),
                AttemptNumber::INITIAL,
            )
            .expect("planning-review checkout request"),
        );
        let CommandResult::RoleCheckedOut(checked_out) = handle
            .command(checkout.clone())
            .await
            .expect("checkout planning reviewer")
        else {
            panic!("unexpected checkout result");
        };
        let crate::AssignmentEvidence::Candidate(package) = checked_out.assignment().evidence()
        else {
            panic!("planning review did not freeze its candidate package");
        };
        assert_eq!(package.package(), published.package());

        let decision = crate::ReviewDecision::new(
            checked_out.assignment().attempt(),
            crate::ReviewVerdict::Accepted,
            Vec::new(),
            &crate::CoreLimits::default(),
        )
        .expect("accepted planning review");
        let submission = Command::SubmitRole(
            crate::SubmitRole::new(
                project.clone(),
                checked_out.epoch(),
                crate::RoleSubmission::Review(decision),
            )
            .expect("planning-review submission"),
        );
        let CommandResult::RoleSubmitted(submitted) = handle
            .command(submission.clone())
            .await
            .expect("submit planning review")
        else {
            panic!("unexpected submission result");
        };
        let confirm = Command::ConfirmCandidate(
            ConfirmCandidate::new(project.clone(), submitted.epoch(), published.candidate())
                .expect("confirmation request"),
        );
        let CommandResult::CandidateConfirmed(confirmed) =
            handle.command(confirm).await.expect("confirm candidate")
        else {
            panic!("unexpected confirmation result");
        };
        shutdown.cancel();
        serving.await.expect("owner task").expect("shutdown");

        let database = Database::open(&path).await.expect("reopened database");
        let git = GitRuntime::new(GitLimits::default()).expect("reopened git runtime");
        let owner = CoreOwner::open(database, git, CoreConfig::default())
            .await
            .expect("reopened owner");
        let handle = owner.handle();
        let shutdown = owner.shutdown();
        let serving = tokio::spawn(owner.run());
        assert_eq!(
            handle.command(checkout).await.expect("checkout retry"),
            CommandResult::RoleCheckedOut(checked_out.clone())
        );
        assert_eq!(
            handle.command(submission).await.expect("submission retry"),
            CommandResult::RoleSubmitted(submitted.clone())
        );
        let QueryResult::RoleAttempt(record) = handle
            .query(Query::RoleAttempt(
                crate::RoleAttemptQuery::new(project.clone(), checked_out.assignment().attempt())
                    .expect("attempt query"),
            ))
            .await
            .expect("persisted attempt")
        else {
            panic!("unexpected attempt query result");
        };
        assert_eq!(record.assignment(), checked_out.assignment());
        assert_eq!(record.submission(), Some(submitted.submission()));
        let QueryResult::AcceptedPlanning(accepted) = handle
            .query(Query::AcceptedPlanning(AcceptedPlanningQuery::new(
                project,
                confirmed.epoch(),
            )))
            .await
            .expect("accepted planning")
        else {
            panic!("unexpected accepted-planning result");
        };
        assert_eq!(accepted.accepted(), confirmed.accepted());
        shutdown.cancel();
        serving.await.expect("owner task").expect("shutdown");
    }

    #[tokio::test]
    async fn abandoned_initial_candidate_retains_review_history_without_live_authority() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("core.db");
        let database = Database::open(&path).await.expect("database");
        let git = GitRuntime::new(GitLimits::default()).expect("git runtime");
        let owner = CoreOwner::open(database, git, CoreConfig::default())
            .await
            .expect("core owner");
        let handle = owner.handle();
        let shutdown = owner.shutdown();
        let serving = tokio::spawn(owner.run());

        let (project, create) = draft_command();
        let CommandResult::DraftCurrent(created) =
            handle.command(create).await.expect("create planning draft")
        else {
            panic!("unexpected create result");
        };
        let CommandResult::CandidatePublished(published) = handle
            .command(Command::PublishDraft(
                PublishDraft::new(
                    project.clone(),
                    created.epoch(),
                    created.draft(),
                    None,
                    None,
                )
                .expect("publication request"),
            ))
            .await
            .expect("publish candidate")
        else {
            panic!("unexpected publication result");
        };
        let CommandResult::RoleCheckedOut(checked_out) = handle
            .command(Command::CheckoutRole(
                crate::CheckoutRole::new(
                    project.clone(),
                    published.epoch(),
                    crate::workflow::candidate_package_action(),
                    crate::ActionTarget::Candidate(published.candidate()),
                    AttemptNumber::INITIAL,
                )
                .expect("review checkout"),
            ))
            .await
            .expect("checkout reviewer")
        else {
            panic!("unexpected checkout result");
        };
        let decision = crate::ReviewDecision::new(
            checked_out.assignment().attempt(),
            crate::ReviewVerdict::Accepted,
            Vec::new(),
            &crate::CoreLimits::default(),
        )
        .expect("accepted review");
        let CommandResult::RoleSubmitted(submitted) = handle
            .command(Command::SubmitRole(
                crate::SubmitRole::new(
                    project.clone(),
                    checked_out.epoch(),
                    crate::RoleSubmission::Review(decision),
                )
                .expect("review submission"),
            ))
            .await
            .expect("submit review")
        else {
            panic!("unexpected submission result");
        };
        handle
            .command(Command::AbandonCandidate(
                AbandonCandidate::new(project.clone(), submitted.epoch(), published.candidate())
                    .expect("abandonment request"),
            ))
            .await
            .expect("abandon reviewed initial candidate");
        let QueryResult::Lifecycle(snapshot) = handle
            .query(Query::Lifecycle(crate::LifecycleQuery::new(
                project.clone(),
            )))
            .await
            .expect("history-only lifecycle")
        else {
            panic!("unexpected lifecycle query result");
        };
        assert_eq!(snapshot.projection().role_attempts().len(), 1);
        assert!(snapshot.live_owners().is_empty());
        shutdown.cancel();
        serving.await.expect("owner task").expect("shutdown");

        let database = Database::open(&path).await.expect("reopened database");
        let git = GitRuntime::new(GitLimits::default()).expect("reopened git runtime");
        let owner = CoreOwner::open(database, git, CoreConfig::default())
            .await
            .expect("history-only authority reopens");
        let handle = owner.handle();
        let shutdown = owner.shutdown();
        let serving = tokio::spawn(owner.run());
        let QueryResult::RoleAttempt(record) = handle
            .query(Query::RoleAttempt(
                crate::RoleAttemptQuery::new(project, checked_out.assignment().attempt())
                    .expect("attempt query"),
            ))
            .await
            .expect("retained role attempt")
        else {
            panic!("unexpected role-attempt result");
        };
        assert_eq!(record.submission(), Some(submitted.submission()));
        shutdown.cancel();
        serving.await.expect("owner task").expect("shutdown");
    }

    #[tokio::test]
    async fn deleted_project_code_requires_its_exact_tombstone_for_reuse() {
        let (_directory, owner) = owner().await;
        let handle = owner.handle();
        let shutdown = owner.shutdown();
        let serving = tokio::spawn(owner.run());

        let (project, first_create) = draft_command();
        let CommandResult::DraftCurrent(created) = handle
            .command(first_create.clone())
            .await
            .expect("first creation")
        else {
            panic!("unexpected creation result");
        };
        let delete = Command::DeleteDraftProject(DeleteDraftProject::new(
            project.clone(),
            created.epoch(),
            created.draft(),
        ));
        assert_eq!(
            handle.command(delete).await.expect("semantic deletion"),
            CommandResult::DraftProjectDeleted
        );
        let tombstone = created.epoch().checked_next().expect("tombstone epoch");

        assert_eq!(
            handle
                .command(first_create)
                .await
                .expect_err("old absent create cannot claim a deleted code")
                .kind(),
            ErrorKind::Conflict
        );
        let wrong_reuse = Command::CreateProjectDraft(
            CreateProjectDraft::reuse(
                project.clone(),
                created.epoch(),
                draft_plan(&project, "Reused scope."),
            )
            .expect("well-formed guarded reuse"),
        );
        assert_eq!(
            handle
                .command(wrong_reuse)
                .await
                .expect_err("stale tombstone cannot reuse code")
                .kind(),
            ErrorKind::Stale
        );

        let reuse = Command::CreateProjectDraft(
            CreateProjectDraft::reuse(
                project.clone(),
                tombstone,
                draft_plan(&project, "Reused scope."),
            )
            .expect("valid guarded reuse"),
        );
        let reused = handle
            .command(reuse.clone())
            .await
            .expect("exact guarded reuse");
        let CommandResult::DraftCurrent(reused_value) = reused.clone() else {
            panic!("unexpected reuse result");
        };
        assert_eq!(
            reused_value.epoch(),
            tombstone.checked_next().expect("reused epoch")
        );
        assert_eq!(
            handle.command(reuse).await.expect("exact reuse retry"),
            reused
        );

        let changed_reuse = Command::CreateProjectDraft(
            CreateProjectDraft::reuse(
                project,
                tombstone,
                draft_plan(
                    &ProjectKey::new(
                        WorkspaceName::new("workspace").expect("workspace"),
                        "P01".parse::<ProjectPath>().expect("project"),
                    ),
                    "Different reused scope.",
                ),
            )
            .expect("well-formed changed reuse"),
        );
        assert_eq!(
            handle
                .command(changed_reuse)
                .await
                .expect_err("same reuse identity cannot change meaning")
                .kind(),
            ErrorKind::Conflict
        );

        shutdown.cancel();
        serving.await.expect("owner task").expect("shutdown");
    }

    #[tokio::test]
    async fn immutable_queries_and_retained_candidate_retries_survive_later_epochs() {
        let (_directory, owner) = owner().await;
        let handle = owner.handle();
        let shutdown = owner.shutdown();
        let serving = tokio::spawn(owner.run());

        let (project, create) = draft_command();
        let CommandResult::DraftCurrent(created) =
            handle.command(create).await.expect("create project")
        else {
            panic!("unexpected create result");
        };
        let publish = Command::PublishDraft(
            PublishDraft::new(
                project.clone(),
                created.epoch(),
                created.draft(),
                None,
                None,
            )
            .expect("valid publication request"),
        );
        let published = handle
            .command(publish.clone())
            .await
            .expect("publish candidate");
        let CommandResult::CandidatePublished(published_value) = &published else {
            panic!("unexpected publication result");
        };
        let revision = published_value.package().documents()[0].0;
        let locator =
            crate::RevisionLocator::new(revision, ClauseNumber::new([1]).expect("clause"));
        let resolved = handle
            .query(Query::PublishedClause(
                PublishedClauseQuery::new(project.clone(), locator.clone())
                    .expect("valid locator query"),
            ))
            .await
            .expect("published clause");
        let QueryResult::PublishedClause(resolved) = resolved else {
            panic!("unexpected clause result");
        };
        assert_eq!(resolved.locator(), &locator);
        assert_eq!(resolved.body().as_str(), "Exact scope.");

        assert_eq!(
            handle
                .command(publish)
                .await
                .expect("late publication retry"),
            published
        );
        shutdown.cancel();
        serving.await.expect("owner task").expect("shutdown");
    }
}

#[cfg(test)]
#[path = "actor_commit5_tests/mod.rs"]
mod commit5_tests;
