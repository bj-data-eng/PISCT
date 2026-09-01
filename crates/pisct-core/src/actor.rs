//! Single-owner FIFO execution for core commands and queries.

use std::{
    collections::{BTreeMap, BTreeSet},
    future::Future,
    sync::{Arc, Mutex},
};

use pisct_db::Database;
use pisct_git::GitRuntime;
use pisct_state_machine::SourceBasis;
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use crate::{
    CandidateLifecycleContext, CandidateReference, Command, CommandResult, CoreConfig, CoreError,
    ErrorKind, LifecycleBasisState, LifecycleContext, Phase, ProjectEpoch, ProjectKey,
    ProjectPlanning, ProjectSnapshot, Query, QueryResult, Result,
    api::{
        AcceptedPlanning, AcceptedPlanningContent, ArchiveChanged, CandidateAbandoned,
        CandidateConfirmed, CandidatePublished, DraftAbandoned, DraftCurrent, EffectCheckedOut,
        EffectSubmitted, FindingResolved, LifecycleBasisEstablished, LifecycleSnapshot,
        ProjectGuard, PublishedClause, RoleCheckedOut, RoleSubmitted,
    },
    lifecycle::LifecycleState,
    persistence::{CommitDisposition, Persistence},
    projection,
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
        let machine_inputs =
            MachineInputs::from_authority(&projects, &lifecycles, config.limits())?;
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
                let result = self.execute_query(query);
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
                let mut planning = self.project(request.project())?.clone();
                let candidate = match request.supersedes() {
                    Some(superseded) => planning.publish_superseding(
                        superseded,
                        request.draft(),
                        request.accepted(),
                        &live_owners,
                    )?,
                    None => planning.publish(request.draft(), request.accepted(), &live_owners)?,
                };
                let package = Box::new(
                    planning
                        .candidate()
                        .expect("publication installs the returned candidate")
                        .review_package()
                        .clone(),
                );
                let epoch = self
                    .replace_project(request.project().clone(), planning)
                    .await?;
                Ok(CommandResult::CandidatePublished(CandidatePublished::new(
                    epoch, candidate, package,
                )?))
            }
            Command::EstablishLifecycleBasis(request) => {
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
                    .replace_lifecycle(request.project().clone(), lifecycle)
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
                let assignment = lifecycle.checkout_role(
                    request.project(),
                    &context,
                    request.action(),
                    request.target(),
                    request.expected_attempt(),
                    self.domain.limits(),
                )?;
                let epoch = self
                    .replace_lifecycle(request.project().clone(), lifecycle)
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
                    record.submission() == Some(request.submission())
                        && record.basis_after() == request.basis_after()
                });
                if let Some(epoch) = self.lifecycle_retry_epoch(
                    request.project(),
                    request.epoch(),
                    stored_epoch,
                    same,
                )? {
                    return Ok(CommandResult::RoleSubmitted(RoleSubmitted::new(
                        epoch,
                        request.submission().clone(),
                        request.basis_after().cloned(),
                    )));
                }
                self.guard_epoch(request.project(), request.epoch())?;
                let assignment = stored
                    .as_ref()
                    .ok_or_else(|| not_found("role assignment was not found"))?
                    .assignment()
                    .clone();
                let context = self.lifecycle_context(request.project())?;
                let mut lifecycle = self.lifecycle(request.project())?.clone();
                let submission = lifecycle.submit_role(
                    request.project(),
                    &context,
                    request.submission().clone(),
                    request.basis_after().cloned(),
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
                    self.replace_authority(request.project().clone(), planning, lifecycle)
                        .await?
                } else {
                    self.replace_lifecycle(request.project().clone(), lifecycle)
                        .await?
                };
                Ok(CommandResult::RoleSubmitted(RoleSubmitted::new(
                    epoch,
                    submission,
                    request.basis_after().cloned(),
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
                let assignment = lifecycle.checkout_effect(
                    request.project(),
                    &context,
                    request.action(),
                    request.target(),
                    request.expected_attempt(),
                    self.domain.limits(),
                )?;
                let epoch = self
                    .replace_lifecycle(request.project().clone(), lifecycle)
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
                    record.submission() == Some(request.submission())
                        && record.basis_after() == Some(request.basis_after())
                });
                if let Some(epoch) = self.lifecycle_retry_epoch(
                    request.project(),
                    request.epoch(),
                    stored_epoch,
                    same,
                )? {
                    return Ok(CommandResult::EffectSubmitted(EffectSubmitted::new(
                        epoch,
                        request.submission().clone(),
                        request.basis_after().clone(),
                    )));
                }
                self.guard_epoch(request.project(), request.epoch())?;
                let context = self.lifecycle_context(request.project())?;
                let mut lifecycle = self.lifecycle(request.project())?.clone();
                let submission = lifecycle.submit_effect(
                    request.project(),
                    &context,
                    request.submission().clone(),
                    request.basis_after().clone(),
                    self.domain.limits(),
                )?;
                let epoch = self
                    .replace_lifecycle(request.project().clone(), lifecycle)
                    .await?;
                Ok(CommandResult::EffectSubmitted(EffectSubmitted::new(
                    epoch,
                    submission,
                    request.basis_after().clone(),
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
                let mut planning = self.project(request.project())?.clone();
                let live_owners = self.authoritative_live_owners(request.project());
                let preview = planning.preview_confirmation(request.candidate(), &live_owners)?;
                let accepted = planning.confirm(&preview, &live_owners)?;
                let epoch = self
                    .replace_project(request.project().clone(), planning)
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

    fn execute_query(&self, query: Query) -> Result<QueryResult> {
        match query {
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
                let lifecycle = self.lifecycle(request.project())?;
                let projection = lifecycle.to_projection(self.domain.limits())?;
                let authorities = match lifecycle_context_for(
                    request.project(),
                    self.project(request.project())?,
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
                let context = self.lifecycle_context(request.project())?;
                let authority = self.lifecycle(request.project())?.authority(
                    request.project(),
                    &context,
                    request.action(),
                    request.target(),
                )?;
                Ok(QueryResult::ActionAuthority(authority))
            }
            Query::RoleAttempt(request) => Ok(QueryResult::RoleAttempt(
                self.role_record(request.project(), request.attempt())?
                    .ok_or_else(|| not_found("role attempt was not found"))?,
            )),
            Query::Effect(request) => Ok(QueryResult::Effect(
                self.effect_record(request.project(), request.checkout())?
                    .ok_or_else(|| not_found("external effect was not found"))?,
            )),
            Query::FindingResolution(request) => Ok(QueryResult::FindingResolution(
                self.finding_resolution(request.project(), request.finding())?
                    .ok_or_else(|| not_found("finding resolution was not found"))?,
            )),
        }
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
        lifecycle_context_for(key, self.project(key)?, self.domain.limits())?.ok_or_else(|| {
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
        self.persist_project(key.clone(), Some(planning), Some(lifecycle), true)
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
        self.persist_project(key.clone(), Some(planning), Some(lifecycle), false)
            .await?;
        self.current_epoch(&key)
    }

    async fn replace_lifecycle(
        &mut self,
        key: ProjectKey,
        lifecycle: LifecycleState,
    ) -> Result<ProjectEpoch> {
        let planning = self.project(&key)?.clone();
        self.persist_project(key.clone(), Some(planning), Some(lifecycle), false)
            .await?;
        self.current_epoch(&key)
    }

    async fn replace_authority(
        &mut self,
        key: ProjectKey,
        planning: ProjectPlanning,
        lifecycle: LifecycleState,
    ) -> Result<ProjectEpoch> {
        self.persist_project(key.clone(), Some(planning), Some(lifecycle), false)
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
        self.persist_project(key.clone(), None, None, true).await
    }

    async fn persist_project(
        &mut self,
        key: ProjectKey,
        planning: Option<ProjectPlanning>,
        lifecycle: Option<LifecycleState>,
        touch_workspace: bool,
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
        let machine_inputs =
            MachineInputs::from_authority(&expected, &expected_lifecycles, self.domain.limits())?;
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
        if let CommitDisposition::Diverged(kind) = disposition {
            let authoritative_inputs =
                MachineInputs::from_authority(&rebuilt, &rebuilt_lifecycles, domain.limits())?;
            let authoritative_machine = authoritative_inputs.machine()?;
            self.domain = domain;
            self.projects = rebuilt;
            self.lifecycles = rebuilt_lifecycles;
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
        self.domain = domain;
        self.projects = rebuilt;
        self.lifecycles = rebuilt_lifecycles;
        self.machine_inputs = machine_inputs;
        self.machine = machine;
        Ok(())
    }
}

fn lifecycle_context_for(
    key: &ProjectKey,
    planning: &ProjectPlanning,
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
    );
    LifecycleContext::new(planning, Vec::new(), limits).map(Some)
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
    basis: SourceBasis,
    candidates: BTreeSet<crate::program::coordination::candidate_declared::Row>,
    candidate_bases: BTreeSet<crate::program::coordination::candidate_basis::Row>,
    candidate_basis_complete: BTreeSet<crate::program::coordination::candidate_basis_complete::Row>,
    candidate_effects: BTreeSet<crate::program::coordination::candidate_affects::Row>,
    lifecycle_facts: BTreeMap<ProjectKey, crate::lifecycle::LifecycleMachineFacts>,
}

impl MachineInputs {
    fn from_authority(
        projects: &BTreeMap<ProjectKey, ProjectPlanning>,
        lifecycles: &BTreeMap<ProjectKey, LifecycleState>,
        limits: &crate::CoreLimits,
    ) -> Result<Self> {
        use crate::program::coordination;

        if projects.keys().ne(lifecycles.keys()) {
            return Err(corrupt(
                "planning and lifecycle projections have different project identities",
            ));
        }
        let mut inputs = Self {
            basis: SourceBasis::from_bytes(&[]),
            candidates: BTreeSet::new(),
            candidate_bases: BTreeSet::new(),
            candidate_basis_complete: BTreeSet::new(),
            candidate_effects: BTreeSet::new(),
            lifecycle_facts: BTreeMap::new(),
        };
        for (key, planning) in projects {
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
            match lifecycle_context_for(key, planning, limits)? {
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
        inputs.basis = SourceBasis::from_bytes(&basis);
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
    use pisct_git::GitLimits;

    use crate::{
        AbandonCandidate, AcceptedPlanningQuery, AttemptNumber, ClauseNumber, ConfirmCandidate,
        CreateProjectDraft, DeleteDraftProject, DocumentSection, DraftEntity, DraftPlan, Heading,
        MarkdownBody, PlanningDocument, ProjectPath, PublishDraft, PublishedClauseQuery,
        ReplaceDraft, WorkspaceName,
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
            let mut snapshot = c::Snapshot::new(SourceBasis::from_bytes(b"overlap"));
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
                None,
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
                    None,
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
