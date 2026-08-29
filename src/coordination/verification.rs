use std::{
    collections::BTreeSet,
    fmt, fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use super::sha256;

use super::{
    check_policy::{
        AcceptedCheckPolicy, CargoProfile, CargoTargetSelector, CheckDefinition, CheckDisposition,
        CheckPolicyError, CheckProvider, WorkingDirectory, load_accepted_policy,
    },
    domain::{
        CargoOperation, ContextDigest, CoordinationRole, GeneratedPlansMode, GitIntegrityOperation,
        WorkspaceId,
    },
    git_adapter::{
        AcceptedRepositoryExecutable, RepositoryObservation, accepted_repository_executable,
        inspect_worktree,
    },
    lifecycle::{ActionRecord, FrozenAssignmentContext, LifecycleError},
    process::{
        CancellableProcessOutcome, ProcessOutcome, ProcessOutput, ProcessRequest, StreamLimit,
        execute_cancellable_owned,
    },
    request_workspace::RequestCancellation,
    role::{
        CheckDispositionInput, CheckResult, CheckResultClass, OmittedCheck, ProcessInvocation,
        PromptEnvelope, RequiredGateOutcome, VerificationBundle, VerificationCleanupState,
        control_contract::{
            PromptRequestGuard, VerificationEvidenceView, VerificationGuardView,
            VerificationReceipt, VerificationState,
        },
    },
    store::CoordinationStore,
    workflow::active_workflow,
};

#[derive(Debug)]
pub(super) enum VerificationError {
    Lifecycle(LifecycleError),
    Policy(CheckPolicyError),
    Serialize(serde_json::Error),
    EmptyCheckSelection,
    DuplicateCheck(String),
    UnknownCheck(String),
    Workflow(String),
    StalePolicy,
    Cancelled,
    CancelledCleanupIncomplete,
    Internal(String),
}

impl fmt::Display for VerificationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Lifecycle(error) => error.fmt(formatter),
            Self::Policy(error) => error.fmt(formatter),
            Self::Serialize(error) => {
                write!(formatter, "verification serialization failed: {error}")
            }
            Self::EmptyCheckSelection => {
                formatter.write_str("explicit check selection cannot be empty")
            }
            Self::DuplicateCheck(id) => {
                write!(formatter, "check '{id}' is requested more than once")
            }
            Self::UnknownCheck(id) => write!(formatter, "check '{id}' is not applicable"),
            Self::Workflow(error) => {
                write!(formatter, "workflow profile selection failed: {error}")
            }
            Self::StalePolicy => {
                formatter.write_str("accepted check policy no longer matches the frozen assignment")
            }
            Self::Cancelled => formatter.write_str("verification request was cancelled"),
            Self::CancelledCleanupIncomplete => formatter
                .write_str("verification request was cancelled but process cleanup is incomplete"),
            Self::Internal(error) => write!(formatter, "verification failed: {error}"),
        }
    }
}

impl std::error::Error for VerificationError {}

impl From<LifecycleError> for VerificationError {
    fn from(error: LifecycleError) -> Self {
        Self::Lifecycle(error)
    }
}

impl From<CheckPolicyError> for VerificationError {
    fn from(error: CheckPolicyError) -> Self {
        Self::Policy(error)
    }
}

impl From<serde_json::Error> for VerificationError {
    fn from(error: serde_json::Error) -> Self {
        Self::Serialize(error)
    }
}

#[derive(Debug, Clone, Default)]
pub(super) struct VerificationProcessOwners {
    inner: Arc<VerificationProcessOwnersInner>,
}

#[derive(Debug, Default)]
struct VerificationProcessOwnersInner {
    active: AtomicUsize,
    started: AtomicUsize,
    changed: tokio::sync::Notify,
}

impl VerificationProcessOwners {
    pub(super) fn acquire(&self) -> VerificationProcessOwner {
        self.inner.started.fetch_add(1, Ordering::SeqCst);
        self.inner.active.fetch_add(1, Ordering::SeqCst);
        VerificationProcessOwner {
            inner: Arc::clone(&self.inner),
        }
    }

    #[cfg(test)]
    pub(super) fn started(&self) -> usize {
        self.inner.started.load(Ordering::SeqCst)
    }

    pub(super) async fn wait_for_zero_until(&self, deadline: tokio::time::Instant) -> bool {
        if self.inner.active.load(Ordering::SeqCst) == 0 {
            return true;
        }
        tokio::time::timeout_at(deadline, async {
            loop {
                let changed = self.inner.changed.notified();
                if self.inner.active.load(Ordering::SeqCst) == 0 {
                    return;
                }
                changed.await;
            }
        })
        .await
        .is_ok()
    }
}

#[derive(Debug)]
pub(super) struct VerificationProcessOwner {
    inner: Arc<VerificationProcessOwnersInner>,
}

impl Drop for VerificationProcessOwner {
    fn drop(&mut self) {
        let previous = self.inner.active.fetch_sub(1, Ordering::SeqCst);
        debug_assert!(previous != 0, "verification process owner underflow");
        self.inner.changed.notify_waiters();
    }
}

#[derive(Debug, Clone)]
pub(super) struct ProcessSpec {
    provider: &'static str,
    executable: PathBuf,
    arguments: Vec<String>,
    working_directory: PathBuf,
    repository_root: PathBuf,
    accepted_executable: Option<AcceptedRepositoryExecutable>,
}

impl ProcessSpec {
    fn invocation(&self) -> ProcessInvocation {
        ProcessInvocation {
            provider: self.provider.to_owned(),
            executable: self.executable.to_string_lossy().into_owned(),
            arguments: self.arguments.clone(),
            working_directory: self.working_directory.to_string_lossy().into_owned(),
            accepted_blob_id: self
                .accepted_executable
                .as_ref()
                .map(|executable| executable.blob_id().as_str().to_owned()),
        }
    }
}

struct SelectedChecks<'a> {
    definitions: Vec<&'a CheckDefinition>,
    omitted_checks: Vec<OmittedCheck>,
    required_check_count: usize,
}

#[derive(Clone, Copy)]
enum VerificationExecution {
    Platform,
    #[cfg(test)]
    FailedTerminator,
    #[cfg(test)]
    ExecutorOwnerLoss,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum VerificationBoundary {
    Coordinator,
    Worker,
    Reviewer,
}

impl VerificationBoundary {
    pub(super) const fn required_role(self) -> CoordinationRole {
        match self {
            Self::Coordinator => CoordinationRole::Coordinator,
            Self::Worker => CoordinationRole::Worker,
            Self::Reviewer => CoordinationRole::Reviewer,
        }
    }

    #[cfg(test)]
    fn accepts(self, role: CoordinationRole) -> bool {
        self.required_role() == role
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum VerificationDecision {
    CoordinatorObserve,
    CoordinatorPersist,
    WorkerObserve,
    ReviewerObserve,
}

impl VerificationDecision {
    pub(super) const fn select(boundary: VerificationBoundary, state: VerificationState) -> Self {
        match boundary {
            VerificationBoundary::Coordinator => match state {
                VerificationState::Passed
                | VerificationState::Failed
                | VerificationState::NotApplicable => Self::CoordinatorPersist,
                VerificationState::Incomplete | VerificationState::UnsafeCleanup => {
                    Self::CoordinatorObserve
                }
            },
            VerificationBoundary::Worker => Self::WorkerObserve,
            VerificationBoundary::Reviewer => Self::ReviewerObserve,
        }
    }

    pub(super) const fn persists(self) -> bool {
        match self {
            Self::CoordinatorPersist => true,
            Self::CoordinatorObserve | Self::WorkerObserve | Self::ReviewerObserve => false,
        }
    }
}

pub(super) struct ValidatedFrozenAssignment {
    pub(super) action: ActionRecord,
    pub(super) frozen: FrozenAssignmentContext,
    pub(super) policy: AcceptedCheckPolicy,
    pub(super) observation: RepositoryObservation,
}

pub(super) struct VerificationRequest<'a> {
    required_role: CoordinationRole,
    generation: u64,
    context_digest: &'a ContextDigest,
    check_ids: Option<&'a [String]>,
    cancellation: RequestCancellation,
    process_owners: &'a VerificationProcessOwners,
}

impl<'a> VerificationRequest<'a> {
    pub(super) const fn new(
        required_role: CoordinationRole,
        generation: u64,
        context_digest: &'a ContextDigest,
        check_ids: Option<&'a [String]>,
        cancellation: RequestCancellation,
        process_owners: &'a VerificationProcessOwners,
    ) -> Self {
        Self {
            required_role,
            generation,
            context_digest,
            check_ids,
            cancellation,
            process_owners,
        }
    }
}

#[derive(Clone)]
struct VerificationRunContext<'a> {
    execution: VerificationExecution,
    cancellation: RequestCancellation,
    process_owners: &'a VerificationProcessOwners,
}

pub(super) async fn validate_frozen_assignment(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    path: &super::path::HierarchyPath,
    required_role: Option<CoordinationRole>,
    generation: u64,
    context_digest: &ContextDigest,
) -> Result<ValidatedFrozenAssignment, VerificationError> {
    let (action, frozen) = store
        .current_action_for_request(workspace_id, path, generation, context_digest)
        .await?;
    if let Some(role) = required_role
        && action.role != role
    {
        return Err(VerificationError::Lifecycle(LifecycleError::WrongRole {
            expected: role,
            observed: action.role,
        }));
    }
    validate_frozen(&action, &frozen, generation, context_digest)?;
    store
        .validate_frozen_planning_basis(&action, &frozen)
        .await?;
    let assignment_id = action
        .assignment_id
        .as_ref()
        .ok_or_else(|| VerificationError::Internal("assignment has no Git basis".into()))?;
    store
        .validate_frozen_git_basis(assignment_id, &frozen.repository_basis)
        .await
        .map_err(|error| VerificationError::Internal(error.to_string()))?;
    let worktree_root = Path::new(&frozen.repository_basis.worktree_root);
    let observation = inspect_worktree(worktree_root)
        .await
        .map_err(|error| VerificationError::Internal(error.to_string()))?;
    if observation.repository_directory().as_str() != frozen.repository_basis.repository_root
        || observation.worktree_root().as_str() != frozen.repository_basis.worktree_root
        || observation.head_reference() != frozen.repository_basis.branch
    {
        return Err(VerificationError::Lifecycle(LifecycleError::StaleContext));
    }
    let accepted = load_accepted_policy(
        worktree_root,
        super::domain::GitObjectId::parse(frozen.repository_basis.base_commit.clone())
            .map_err(|error| VerificationError::Internal(error.to_string()))?,
    )
    .await?;
    if accepted.blob_id().as_str() != frozen.policy_blob_id
        || accepted.digest() != &frozen.policy_digest
    {
        return Err(VerificationError::StalePolicy);
    }
    let prompt: PromptEnvelope = serde_json::from_str(&frozen.prompt_json)?;
    if prompt.path != action.target_path.to_string()
        || prompt.role != action.role.into()
        || prompt.action != action.action.into()
        || prompt.stage != action.stage.into()
        || prompt.context_digest != frozen.context_digest.as_str()
        || prompt.repository_basis != frozen.repository_basis
    {
        return Err(VerificationError::Lifecycle(LifecycleError::StaleContext));
    }
    Ok(ValidatedFrozenAssignment {
        action,
        frozen,
        policy: accepted,
        observation,
    })
}

pub(super) async fn verify_assignment(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    path: &super::path::HierarchyPath,
    request: VerificationRequest<'_>,
) -> Result<VerificationBundle, VerificationError> {
    let validated = validate_frozen_assignment(
        store,
        workspace_id,
        path,
        Some(request.required_role),
        request.generation,
        request.context_digest,
    )
    .await?;
    verify_validated_assignment(store, workspace_id, &validated, request).await
}

pub(super) async fn verify_validated_assignment(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    validated: &ValidatedFrozenAssignment,
    request: VerificationRequest<'_>,
) -> Result<VerificationBundle, VerificationError> {
    let action = &validated.action;
    let frozen = &validated.frozen;
    let accepted = &validated.policy;
    if action.role != request.required_role {
        return Err(VerificationError::Lifecycle(LifecycleError::WrongRole {
            expected: request.required_role,
            observed: action.role,
        }));
    }
    validate_frozen(action, frozen, request.generation, request.context_digest)?;
    let selected = select_checks(accepted, action, request.check_ids)?;
    let (results, mut runtime_omissions) = run_selected_definitions(
        store,
        workspace_id,
        action,
        frozen,
        selected.definitions,
        VerificationRunContext {
            execution: VerificationExecution::Platform,
            cancellation: request.cancellation,
            process_owners: request.process_owners,
        },
    )
    .await?;
    let mut omitted_checks = selected.omitted_checks;
    omitted_checks.append(&mut runtime_omissions);
    let (selected_passed, required_gate) =
        verification_outcome(selected.required_check_count, &results, &omitted_checks);
    let workflow =
        active_workflow().map_err(|error| VerificationError::Workflow(error.to_string()))?;
    let verification_profile = workflow
        .action_verification_profile(action.stage, action.target_path.kind())
        .map_err(|error| VerificationError::Workflow(error.to_string()))?
        .as_str()
        .to_owned();
    let workflow_contract_digest = workflow
        .contract_digest()
        .map_err(|error| VerificationError::Workflow(error.to_string()))?;
    let required_check_count = u32::try_from(selected.required_check_count)
        .map_err(|_| VerificationError::Internal("required check count overflow".into()))?;
    let mut bundle = VerificationBundle {
        workspace_id: workspace_id.to_string(),
        path: action.target_path.to_string(),
        generation: request.generation,
        context_digest: request.context_digest.as_str().to_owned(),
        planning_snapshot_digest: frozen.snapshot_digest.as_str().to_owned(),
        policy_blob: accepted.blob_id().as_str().to_owned(),
        policy_digest: accepted.digest().as_str().to_owned(),
        workflow_contract_digest,
        verification_profile,
        repository_basis: frozen.repository_basis.clone(),
        role: action.role.into(),
        stage: action.stage.into(),
        results,
        omitted_checks,
        selected_passed,
        required_check_count,
        required_gate,
        bundle_digest: String::new(),
    };
    bundle.bundle_digest = verification_bundle_digest(&bundle)?;
    Ok(bundle)
}

async fn run_selected_definitions(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    action: &ActionRecord,
    frozen: &FrozenAssignmentContext,
    definitions: Vec<&CheckDefinition>,
    runtime: VerificationRunContext<'_>,
) -> Result<(Vec<CheckResult>, Vec<OmittedCheck>), VerificationError> {
    let mut results = Vec::with_capacity(definitions.len());
    let mut definitions = definitions.into_iter();
    while let Some(definition) = definitions.next() {
        let result = run_definition(
            store,
            workspace_id,
            action,
            frozen,
            definition,
            runtime.clone(),
        )
        .await?;
        let cleanup_incomplete = result.cleanup == VerificationCleanupState::Incomplete;
        results.push(result);
        if cleanup_incomplete {
            let omitted_checks = definitions.map(omitted_check).collect();
            return Ok((results, omitted_checks));
        }
    }
    Ok((results, Vec::new()))
}

fn omitted_check(definition: &CheckDefinition) -> OmittedCheck {
    OmittedCheck {
        id: definition.id().to_owned(),
        disposition: disposition_input(definition.disposition()),
    }
}

pub(super) fn verification_bundle_digest(
    bundle: &VerificationBundle,
) -> Result<String, serde_json::Error> {
    let cleanup = bundle
        .results
        .iter()
        .map(|result| result.cleanup)
        .collect::<Vec<_>>();
    let digest_input = serde_json::to_vec(&(
        "pisct:verification-bundle:v3",
        &bundle.workspace_id,
        &bundle.path,
        bundle.generation,
        &bundle.context_digest,
        &bundle.planning_snapshot_digest,
        &bundle.policy_blob,
        &bundle.policy_digest,
        &bundle.workflow_contract_digest,
        &bundle.repository_basis,
        &bundle.results,
        cleanup,
        &bundle.omitted_checks,
        bundle.selected_passed,
        bundle.required_check_count,
        bundle.required_gate,
    ))?;
    Ok(sha256::digest_hex(&digest_input))
}

pub(super) fn verification_state(bundle: &VerificationBundle) -> VerificationState {
    if bundle
        .results
        .iter()
        .any(|result| result.cleanup == VerificationCleanupState::Incomplete)
    {
        VerificationState::UnsafeCleanup
    } else {
        match bundle.required_gate {
            RequiredGateOutcome::Passed => VerificationState::Passed,
            RequiredGateOutcome::Failed => VerificationState::Failed,
            RequiredGateOutcome::NotApplicable => VerificationState::NotApplicable,
            RequiredGateOutcome::Incomplete => VerificationState::Incomplete,
        }
    }
}

pub(super) fn verification_receipt(bundle: &VerificationBundle) -> VerificationReceipt {
    let state = verification_state(bundle);
    let submission = matches!(
        state,
        VerificationState::Passed | VerificationState::NotApplicable
    )
    .then(|| PromptRequestGuard {
        path: bundle.path.clone(),
        generation: bundle.generation,
        context_digest: bundle.context_digest.clone(),
    });
    let repository_digest = sha256::digest_hex(
        &serde_json::to_vec(&bundle.repository_basis)
            .expect("repository basis serialization cannot fail"),
    );
    VerificationReceipt {
        state,
        path: bundle.path.clone(),
        generation: bundle.generation,
        context_digest: bundle.context_digest.clone(),
        evidence_digest: bundle.bundle_digest.clone(),
        cleanup_safe: state != VerificationState::UnsafeCleanup,
        evidence: VerificationEvidenceView {
            role: bundle.role,
            stage: bundle.stage,
            verification_profile: bundle.verification_profile.clone(),
            planning_snapshot_digest: bundle.planning_snapshot_digest.clone(),
            policy_blob: bundle.policy_blob.clone(),
            policy_digest: bundle.policy_digest.clone(),
            workflow_contract_digest: bundle.workflow_contract_digest.clone(),
            repository_basis: bundle.repository_basis.clone(),
            results: bundle.results.clone(),
            omitted_checks: bundle.omitted_checks.clone(),
            required_check_count: bundle.required_check_count,
            bundle_digest: bundle.bundle_digest.clone(),
        },
        reusable_guards: vec![
            VerificationGuardView {
                name: "planning_snapshot".into(),
                digest: bundle.planning_snapshot_digest.clone(),
            },
            VerificationGuardView {
                name: "repository_basis".into(),
                digest: repository_digest,
            },
            VerificationGuardView {
                name: "check_policy".into(),
                digest: bundle.policy_digest.clone(),
            },
            VerificationGuardView {
                name: "workflow_definition".into(),
                digest: bundle.workflow_contract_digest.clone(),
            },
        ],
        submission,
    }
}

pub(super) fn verification_outcome(
    required_check_count: usize,
    results: &[CheckResult],
    omitted_checks: &[OmittedCheck],
) -> (bool, RequiredGateOutcome) {
    let selected_passed = !results.is_empty()
        && results
            .iter()
            .all(|result| result.class == CheckResultClass::Passed);
    if required_check_count == 0 {
        return (selected_passed, RequiredGateOutcome::NotApplicable);
    }
    let required_results = results
        .iter()
        .filter(|result| result.disposition == CheckDispositionInput::Required)
        .collect::<Vec<_>>();
    let omitted_required = omitted_checks
        .iter()
        .filter(|check| check.disposition == CheckDispositionInput::Required)
        .count();
    let required_gate = if required_results
        .iter()
        .any(|result| result.class != CheckResultClass::Passed)
    {
        RequiredGateOutcome::Failed
    } else if omitted_required != 0 || required_results.len() != required_check_count {
        RequiredGateOutcome::Incomplete
    } else {
        RequiredGateOutcome::Passed
    };
    (selected_passed, required_gate)
}

fn validate_frozen(
    action: &ActionRecord,
    frozen: &FrozenAssignmentContext,
    generation: u64,
    context_digest: &ContextDigest,
) -> Result<(), VerificationError> {
    if action.generation != generation {
        return Err(VerificationError::Lifecycle(
            LifecycleError::StaleGeneration {
                expected: action.generation,
                observed: generation,
            },
        ));
    }
    if &frozen.context_digest != context_digest {
        return Err(VerificationError::Lifecycle(LifecycleError::StaleContext));
    }
    Ok(())
}

fn select_checks<'a>(
    accepted: &'a AcceptedCheckPolicy,
    action: &ActionRecord,
    check_ids: Option<&[String]>,
) -> Result<SelectedChecks<'a>, VerificationError> {
    let applicable =
        accepted
            .policy()
            .applicable(action.role, action.stage, action.target_path.kind())?;
    let required = applicable
        .iter()
        .filter(|definition| definition.disposition() == CheckDisposition::Required)
        .map(|definition| definition.id())
        .collect::<BTreeSet<_>>();
    let Some(check_ids) = check_ids else {
        return Ok(SelectedChecks {
            definitions: applicable,
            omitted_checks: Vec::new(),
            required_check_count: required.len(),
        });
    };
    if check_ids.is_empty() {
        return Err(VerificationError::EmptyCheckSelection);
    }
    let requested = check_ids.iter().cloned().collect::<BTreeSet<_>>();
    if requested.len() != check_ids.len() {
        let duplicate = check_ids
            .iter()
            .find(|id| {
                check_ids
                    .iter()
                    .filter(|candidate| *candidate == *id)
                    .count()
                    > 1
            })
            .cloned()
            .unwrap_or_else(|| "unknown".into());
        return Err(VerificationError::DuplicateCheck(duplicate));
    }
    for id in &requested {
        if !applicable.iter().any(|definition| definition.id() == id) {
            return Err(VerificationError::UnknownCheck(id.clone()));
        }
    }
    Ok(SelectedChecks {
        definitions: applicable
            .iter()
            .copied()
            .filter(|definition| requested.contains(definition.id()))
            .collect(),
        omitted_checks: applicable
            .into_iter()
            .filter(|definition| !requested.contains(definition.id()))
            .map(omitted_check)
            .collect(),
        required_check_count: required.len(),
    })
}

async fn run_definition(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    _action: &ActionRecord,
    frozen: &FrozenAssignmentContext,
    definition: &CheckDefinition,
    runtime: VerificationRunContext<'_>,
) -> Result<CheckResult, VerificationError> {
    match definition.provider() {
        CheckProvider::GeneratedPlans { project, mode } => {
            run_generated_plans(store, workspace_id, frozen, definition, project, *mode).await
        }
        provider => {
            let spec = process_spec(
                provider,
                definition.working_directory(),
                Path::new(&frozen.repository_basis.worktree_root),
                &frozen.repository_basis.base_commit,
            )?;
            run_process_check_cancellable(
                spec,
                definition,
                runtime.execution,
                runtime.cancellation.cancelled(),
                runtime.process_owners.acquire(),
            )
            .await
        }
    }
}

fn process_spec(
    provider: &CheckProvider,
    working_directory: &WorkingDirectory,
    root: &Path,
    base_commit: &str,
) -> Result<ProcessSpec, VerificationError> {
    let cwd = working_directory.resolve(root)?;
    let (name, executable, arguments) = match provider {
        CheckProvider::Cargo {
            operation,
            target,
            profile,
            offline,
            locked,
            deny_warnings,
            forbid_unsafe,
            lint_levels,
        } => {
            let mut arguments = vec![cargo_operation(*operation).into()];
            if *offline {
                arguments.push("--offline".into());
            }
            if *locked {
                arguments.push("--locked".into());
            }
            match target {
                CargoTargetSelector::AllTargets => arguments.push("--all-targets".into()),
                CargoTargetSelector::Library => arguments.push("--lib".into()),
                CargoTargetSelector::Binary { name } => {
                    arguments.push("--bin".into());
                    arguments.push(name.clone());
                }
            }
            if *profile == CargoProfile::Release {
                arguments.push("--release".into());
            }
            if *forbid_unsafe || *deny_warnings || !lint_levels.is_empty() {
                arguments.push("--".into());
                if *forbid_unsafe {
                    arguments.extend(["-F".into(), "unsafe-code".into()]);
                }
                if *deny_warnings {
                    arguments.extend(["-D".into(), "warnings".into()]);
                }
                for lint_level in lint_levels {
                    arguments.push(lint_level.level().flag().into());
                    arguments.push(lint_level.lint().into());
                }
            }
            ("cargo", PathBuf::from("cargo"), arguments)
        }
        CheckProvider::Rustfmt { check } => {
            let mut arguments = vec!["fmt".into(), "--all".into(), "--".into()];
            if *check {
                arguments.push("--check".into());
            }
            ("rustfmt", PathBuf::from("cargo"), arguments)
        }
        CheckProvider::RepositoryTask { .. } => {
            return repository_task_spec(provider, working_directory, root, base_commit);
        }
        CheckProvider::GitIntegrity { operation } => {
            let arguments = match operation {
                GitIntegrityOperation::Ancestry => vec![
                    "merge-base".into(),
                    "--is-ancestor".into(),
                    base_commit.into(),
                    "HEAD".into(),
                ],
                GitIntegrityOperation::ObjectConnectivity => {
                    vec!["fsck".into(), "--no-dangling".into()]
                }
                GitIntegrityOperation::WorktreeScope => vec![
                    "status".into(),
                    "--porcelain=v1".into(),
                    "--untracked-files=all".into(),
                ],
            };
            ("git_integrity", PathBuf::from("git"), arguments)
        }
        CheckProvider::GeneratedPlans { .. } => {
            return Err(VerificationError::Internal(
                "generated plans do not map to a process".into(),
            ));
        }
    };
    Ok(ProcessSpec {
        provider: name,
        executable,
        arguments,
        working_directory: cwd,
        repository_root: root.to_path_buf(),
        accepted_executable: None,
    })
}

fn repository_task_spec(
    provider: &CheckProvider,
    working_directory: &WorkingDirectory,
    root: &Path,
    base_commit: &str,
) -> Result<ProcessSpec, VerificationError> {
    let CheckProvider::RepositoryTask {
        executable,
        arguments,
    } = provider
    else {
        return Err(VerificationError::Internal(
            "repository task resolver received another provider".into(),
        ));
    };
    let commit = super::domain::GitObjectId::parse(base_commit.to_owned())
        .map_err(|error| VerificationError::Internal(error.to_string()))?;
    let accepted = accepted_repository_executable(root, &commit, executable)
        .map_err(|error| VerificationError::Internal(error.to_string()))?;
    Ok(ProcessSpec {
        provider: "repository_task",
        executable: root.join(executable.as_str()),
        arguments: arguments.clone(),
        working_directory: working_directory.resolve(root)?,
        repository_root: root.to_path_buf(),
        accepted_executable: Some(accepted),
    })
}

const fn cargo_operation(operation: CargoOperation) -> &'static str {
    match operation {
        CargoOperation::Build => "build",
        CargoOperation::Check => "check",
        CargoOperation::Clippy => "clippy",
        CargoOperation::Test => "test",
    }
}

async fn run_generated_plans(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    frozen: &FrozenAssignmentContext,
    definition: &CheckDefinition,
    project: &super::path::HierarchyPath,
    mode: GeneratedPlansMode,
) -> Result<CheckResult, VerificationError> {
    let invocation = ProcessInvocation {
        provider: "generated_plans".into(),
        executable: "internal:generated_plans".into(),
        arguments: vec![
            project.to_string(),
            format!("{mode:?}").to_ascii_lowercase(),
        ],
        working_directory: frozen.repository_basis.worktree_root.clone(),
        accepted_blob_id: None,
    };
    let outcome = async {
        let candidate = store
            .render_project_candidate(workspace_id, project)
            .await
            .map_err(|error| error.to_string())?;
        let project_folder =
            Path::new(&frozen.repository_basis.worktree_root).join(candidate.project_folder());
        let drift = candidate
            .preview_drift(Some(&project_folder))
            .map_err(|error| error.to_string())?;
        let clean = drift.is_clean();
        let detail = format!(
            "clean={clean} added={} removed={} changed={} unexpected={}",
            drift.added().len(),
            drift.removed().len(),
            drift.changed().len(),
            drift.unexpected().len()
        );
        Ok::<_, String>((clean, detail))
    }
    .await;
    let (class, stdout, stderr) = match outcome {
        Ok((true, detail)) => (CheckResultClass::Passed, detail, String::new()),
        Ok((false, detail)) => (CheckResultClass::Failed, detail, String::new()),
        Err(error) => (CheckResultClass::Failed, String::new(), error),
    };
    Ok(check_result(
        definition,
        class,
        VerificationCleanupState::NotApplicable,
        None,
        false,
        false,
        stdout,
        stderr,
        invocation,
    ))
}

#[cfg(test)]
async fn run_process_check(
    spec: ProcessSpec,
    definition: &CheckDefinition,
    execution: VerificationExecution,
) -> Result<CheckResult, VerificationError> {
    run_process_check_cancellable(
        spec,
        definition,
        execution,
        std::future::pending(),
        VerificationProcessOwners::default().acquire(),
    )
    .await
}

async fn run_process_check_cancellable(
    spec: ProcessSpec,
    definition: &CheckDefinition,
    execution: VerificationExecution,
    cancellation: impl Future<Output = ()> + Send + 'static,
    ownership: VerificationProcessOwner,
) -> Result<CheckResult, VerificationError> {
    let timeout = Duration::from_millis(definition.timeout_ms());
    let limit = usize::try_from(definition.output_limit_bytes())
        .map_err(|_| VerificationError::Internal("output bound overflow".into()))?;
    let invocation = spec.invocation();
    if !spec.working_directory.is_dir() {
        return Ok(check_result(
            definition,
            CheckResultClass::InvalidWorkingDirectory,
            VerificationCleanupState::NotApplicable,
            None,
            false,
            false,
            String::new(),
            "working directory is not a directory".into(),
            invocation,
        ));
    }
    let (executable, _materialized) = match executable_for_run(&spec) {
        Ok(executable) => executable,
        Err(error) => {
            let (error, truncated) = bounded_diagnostic(error, limit);
            return Ok(check_result(
                definition,
                CheckResultClass::RejectedExecutable,
                VerificationCleanupState::NotApplicable,
                None,
                false,
                truncated,
                String::new(),
                error,
                invocation,
            ));
        }
    };
    let request = ProcessRequest::new(
        executable.into_os_string(),
        spec.arguments.into_iter().map(Into::into).collect(),
        spec.working_directory,
        timeout,
        StreamLimit::new(limit),
        StreamLimit::new(limit),
        format!("verification check '{}'", definition.id()),
    );
    let outcome = match execution {
        VerificationExecution::Platform => {
            execute_cancellable_owned(request, cancellation, ownership).await
        }
        #[cfg(test)]
        VerificationExecution::FailedTerminator => {
            drop(ownership);
            CancellableProcessOutcome::Completed(
                super::process::execute_with_failed_terminator(request).await,
            )
        }
        #[cfg(test)]
        VerificationExecution::ExecutorOwnerLoss => {
            drop(ownership);
            CancellableProcessOutcome::Completed(
                super::process::execute_with_owner_loss(request).await,
            )
        }
    };
    match outcome {
        CancellableProcessOutcome::Completed(outcome) => {
            Ok(map_process_outcome(definition, invocation, outcome, limit))
        }
        CancellableProcessOutcome::Cancelled { cleanup, .. } if cleanup.is_complete() => {
            Err(VerificationError::Cancelled)
        }
        CancellableProcessOutcome::Cancelled { .. } => {
            Err(VerificationError::CancelledCleanupIncomplete)
        }
    }
}

fn map_process_outcome(
    definition: &CheckDefinition,
    invocation: ProcessInvocation,
    outcome: ProcessOutcome,
    limit: usize,
) -> CheckResult {
    match outcome {
        ProcessOutcome::Success { status, output, .. } => process_output_result(
            definition,
            CheckResultClass::Passed,
            VerificationCleanupState::NotApplicable,
            status.code(),
            false,
            output,
            invocation,
        ),
        ProcessOutcome::NonZeroExit { status, output, .. } => process_output_result(
            definition,
            CheckResultClass::Failed,
            VerificationCleanupState::NotApplicable,
            status.code(),
            false,
            output,
            invocation,
        ),
        ProcessOutcome::SpawnFailure { error, .. } => {
            let (stderr, truncated) = bounded_diagnostic(error.to_string(), limit);
            check_result(
                definition,
                CheckResultClass::SpawnFailed,
                VerificationCleanupState::NotApplicable,
                None,
                false,
                truncated,
                String::new(),
                stderr,
                invocation,
            )
        }
        ProcessOutcome::WaitFailure {
            cleanup, output, ..
        }
        | ProcessOutcome::OutputFailure {
            cleanup, output, ..
        } => process_output_result(
            definition,
            CheckResultClass::Failed,
            cleanup_state(&cleanup),
            None,
            false,
            output,
            invocation,
        ),
        ProcessOutcome::TimedOut {
            cleanup, output, ..
        } => {
            let cleanup = match cleanup {
                super::process::TimeoutCleanup::Complete(_) => VerificationCleanupState::Complete,
                super::process::TimeoutCleanup::Incomplete(_) => {
                    VerificationCleanupState::Incomplete
                }
            };
            process_output_result(
                definition,
                CheckResultClass::TimedOut,
                cleanup,
                None,
                true,
                output,
                invocation,
            )
        }
        ProcessOutcome::ExecutorOwnerLost => {
            let (stderr, truncated) = bounded_diagnostic(
                "process executor owner lost; cleanup is unproven".into(),
                limit,
            );
            check_result(
                definition,
                CheckResultClass::Failed,
                VerificationCleanupState::Incomplete,
                None,
                false,
                truncated,
                String::new(),
                stderr,
                invocation,
            )
        }
    }
}

const fn cleanup_state(cleanup: &super::process::CleanupReport) -> VerificationCleanupState {
    if cleanup.is_complete() {
        VerificationCleanupState::Complete
    } else {
        VerificationCleanupState::Incomplete
    }
}

fn process_output_result(
    definition: &CheckDefinition,
    class: CheckResultClass,
    cleanup: VerificationCleanupState,
    exit_code: Option<i32>,
    timed_out: bool,
    output: ProcessOutput,
    invocation: ProcessInvocation,
) -> CheckResult {
    let output_truncated = output.stdout().truncated() || output.stderr().truncated();
    let stdout = String::from_utf8_lossy(output.stdout().bytes()).into_owned();
    let stderr = String::from_utf8_lossy(output.stderr().bytes()).into_owned();
    check_result(
        definition,
        class,
        cleanup,
        exit_code,
        timed_out,
        output_truncated,
        stdout,
        stderr,
        invocation,
    )
}

fn bounded_diagnostic(mut diagnostic: String, limit: usize) -> (String, bool) {
    if diagnostic.len() <= limit {
        return (diagnostic, false);
    }
    let mut end = limit;
    while !diagnostic.is_char_boundary(end) {
        end -= 1;
    }
    diagnostic.truncate(end);
    (diagnostic, true)
}

struct MaterializedExecutable {
    directory: PathBuf,
    executable: PathBuf,
}

impl Drop for MaterializedExecutable {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.executable);
        let _ = fs::remove_dir(&self.directory);
    }
}

fn executable_for_run(
    spec: &ProcessSpec,
) -> Result<(PathBuf, Option<MaterializedExecutable>), String> {
    let Some(accepted) = &spec.accepted_executable else {
        return Ok((spec.executable.clone(), None));
    };
    validate_worktree_executable(&spec.repository_root, &spec.executable, accepted)?;
    let directory =
        std::env::temp_dir().join(format!("pisct-repository-task-{}", uuid::Uuid::now_v7()));
    fs::create_dir(&directory)
        .map_err(|error| format!("cannot create repository-task materialization: {error}"))?;
    let executable = directory.join("accepted-task");
    let materialized = MaterializedExecutable {
        directory,
        executable: executable.clone(),
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&materialized.directory, fs::Permissions::from_mode(0o700))
            .map_err(|error| format!("cannot secure repository-task materialization: {error}"))?;
    }
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&executable)
        .map_err(|error| format!("cannot create accepted repository task: {error}"))?;
    file.write_all(accepted.content())
        .map_err(|error| format!("cannot materialize accepted repository task: {error}"))?;
    file.sync_all()
        .map_err(|error| format!("cannot sync accepted repository task: {error}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o700))
            .map_err(|error| format!("cannot make accepted repository task executable: {error}"))?;
    }
    #[cfg(not(unix))]
    {
        return Err("repository tasks require executable-mode verification".into());
    }
    Ok((executable, Some(materialized)))
}

fn validate_worktree_executable(
    root: &Path,
    executable: &Path,
    accepted: &AcceptedRepositoryExecutable,
) -> Result<(), String> {
    let expected = root.join(accepted.path().as_str());
    if expected != executable {
        return Err("repository-task path is not bound to the accepted tree".into());
    }
    let mut current = root.to_path_buf();
    for component in Path::new(accepted.path().as_str()).components() {
        current.push(component.as_os_str());
        let metadata = fs::symlink_metadata(&current).map_err(|error| {
            format!(
                "cannot inspect repository task '{}': {error}",
                current.display()
            )
        })?;
        if metadata.file_type().is_symlink() {
            return Err(format!(
                "repository task '{}' contains a worktree symlink",
                accepted.path().as_str()
            ));
        }
    }
    let metadata = fs::symlink_metadata(executable)
        .map_err(|error| format!("cannot inspect repository task: {error}"))?;
    if !metadata.file_type().is_file() {
        return Err("repository task is not a regular worktree file".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 == 0 {
            return Err("repository task lost executable mode".into());
        }
    }
    #[cfg(not(unix))]
    {
        return Err("repository tasks require executable-mode verification".into());
    }
    let observed = fs::read(executable)
        .map_err(|error| format!("cannot read repository task bytes: {error}"))?;
    if observed != accepted.content() {
        return Err(format!(
            "repository task bytes differ from accepted blob {}",
            accepted.blob_id().as_str()
        ));
    }
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    reason = "one complete bounded check result is normalized at this boundary"
)]
fn check_result(
    definition: &CheckDefinition,
    class: CheckResultClass,
    cleanup: VerificationCleanupState,
    exit_code: Option<i32>,
    timed_out: bool,
    output_truncated: bool,
    stdout: String,
    stderr: String,
    command: ProcessInvocation,
) -> CheckResult {
    CheckResult {
        id: definition.id().to_owned(),
        disposition: disposition_input(definition.disposition()),
        class,
        cleanup,
        exit_code,
        timed_out,
        output_truncated,
        stdout_digest: sha256::digest_hex(stdout.as_bytes()),
        stderr_digest: sha256::digest_hex(stderr.as_bytes()),
        stdout,
        stderr,
        command,
    }
}

const fn disposition_input(disposition: CheckDisposition) -> CheckDispositionInput {
    match disposition {
        CheckDisposition::Required => CheckDispositionInput::Required,
        CheckDisposition::Advisory => CheckDispositionInput::Advisory,
    }
}

#[cfg(test)]
pub(super) fn mapped_process(
    provider: &CheckProvider,
    cwd: &Path,
    base_commit: &str,
) -> Result<ProcessInvocation, VerificationError> {
    process_spec(
        provider,
        &WorkingDirectory::RepositoryRoot,
        cwd,
        base_commit,
    )
    .map(|spec| spec.invocation())
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        process::{Command, Stdio},
        time::Instant,
    };

    use super::super::{
        check_policy::CheckPolicy,
        domain::{
            AssignmentId, ContentDigest, ContextDigest, LifecycleStage, PlanningSnapshotId,
            RepositoryRelativePath,
        },
        lifecycle::{
            FrozenAssignmentContext, LifecycleError, StoredActionKind, StoredAssignmentState,
        },
        path::HierarchyPath,
        role::{RepositoryBasisView, RoleInput},
        workflow::PublicationKind,
    };
    use super::*;
    use tokio::time::timeout;

    #[tokio::test]
    async fn zero_exit_is_classified_as_passed() {
        let result = run_process_check(
            process_fixture("cargo", &["--version"], fixture_root()),
            &process_definition(2_000, 1_024),
            VerificationExecution::Platform,
        )
        .await
        .expect("successful verification result");

        assert_eq!(result.class, CheckResultClass::Passed);
        assert_eq!(result.cleanup, VerificationCleanupState::NotApplicable);
    }

    #[tokio::test]
    async fn non_zero_exit_is_classified_as_failed() {
        let result = run_process_check(
            process_fixture("git", &["pisct-no-such-subcommand"], fixture_root()),
            &process_definition(2_000, 1_024),
            VerificationExecution::Platform,
        )
        .await
        .expect("non-zero verification result");

        assert_eq!(result.class, CheckResultClass::Failed);
        assert_eq!(result.cleanup, VerificationCleanupState::NotApplicable);
        assert!(result.exit_code.is_some_and(|code| code != 0));
    }

    #[tokio::test]
    async fn missing_working_directory_is_classified_as_invalid() {
        let result = run_process_check(
            process_fixture(
                "cargo",
                &["--version"],
                PathBuf::from("/definitely/not/a/p05/c02/t03/directory"),
            ),
            &process_definition(1_000, 256),
            VerificationExecution::Platform,
        )
        .await
        .expect("invalid-directory verification result");

        assert_eq!(result.class, CheckResultClass::InvalidWorkingDirectory);
        assert_eq!(result.cleanup, VerificationCleanupState::NotApplicable);
    }

    #[tokio::test]
    async fn absent_executable_is_classified_as_spawn_failed() {
        let result = run_process_check(
            process_fixture("pisct-t03-no-such-program", &[], fixture_root()),
            &process_definition(1_000, 256),
            VerificationExecution::Platform,
        )
        .await
        .expect("spawn-failure verification result");

        assert_eq!(result.class, CheckResultClass::SpawnFailed);
        assert_eq!(result.cleanup, VerificationCleanupState::NotApplicable);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn wall_deadline_is_classified_as_timed_out() {
        let result = run_process_check(
            process_fixture("sh", &["-c", "while :; do :; done"], fixture_root()),
            &process_definition(100, 256),
            VerificationExecution::Platform,
        )
        .await
        .expect("timeout verification result");

        assert_eq!(result.class, CheckResultClass::TimedOut);
        assert_eq!(result.cleanup, VerificationCleanupState::Complete);
        assert!(result.timed_out);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn cancelled_stateless_verification_reaps_child_tree() {
        const OBSERVATION_DEADLINE: Duration = Duration::from_secs(4);

        let repository = VerificationRepository::new();
        let readiness = repository.path().join("cancelled-verification-processes");
        let script = format!(
            "(while :; do :; done) & descendant=$!; printf '%s %s\\n' $$ \"$descendant\" > '{}'; while :; do :; done",
            readiness.display()
        );
        let spec = process_fixture("sh", &["-c", &script], repository.path().to_path_buf());
        let definition = process_definition(30_000, 256);
        let (cancel, cancelled) = tokio::sync::oneshot::channel();
        let verification = tokio::spawn(async move {
            run_process_check_cancellable(
                spec,
                &definition,
                VerificationExecution::Platform,
                async move {
                    let _ = cancelled.await;
                },
                VerificationProcessOwners::default().acquire(),
            )
            .await
        });
        let (direct_child, descendant) = timeout(OBSERVATION_DEADLINE, async {
            loop {
                if let Ok(contents) = fs::read_to_string(&readiness) {
                    let mut fields = contents.split_whitespace();
                    if let (Some(direct_child), Some(descendant), None) =
                        (fields.next(), fields.next(), fields.next())
                        && process_is_live(direct_child).await
                        && process_is_live(descendant).await
                    {
                        return (direct_child.to_owned(), descendant.to_owned());
                    }
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("verification process tree readiness deadline");

        cancel.send(()).expect("cancel stateless verification");
        let result = timeout(OBSERVATION_DEADLINE, verification)
            .await
            .expect("cancelled verification completion deadline")
            .expect("cancelled verification task join");
        let reaped = timeout(OBSERVATION_DEADLINE, async {
            loop {
                if !process_is_live(&direct_child).await && !process_is_live(&descendant).await {
                    return;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .is_ok();
        if !reaped {
            terminate_process_group(direct_child.parse().expect("direct child process id"));
        }

        assert!(
            matches!(result, Err(VerificationError::Cancelled)),
            "request cancellation must finish cleanup before returning its terminal state: {result:?}"
        );
        assert!(
            reaped,
            "cancelled verification left direct child {direct_child} or descendant {descendant} live"
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn incomplete_cleanup_stops_required_suffix_and_fails_gate() {
        let run = incomplete_cleanup_run(CheckDispositionInput::Required).await;

        assert_eq!(run.results.len(), 1);
        assert_eq!(run.results[0].cleanup, VerificationCleanupState::Incomplete);
        assert_eq!(
            run.omitted_checks,
            [OmittedCheck {
                id: "b-marker".into(),
                disposition: CheckDispositionInput::Required,
            }]
        );
        assert!(!run.marker.exists(), "omitted required check ran");
        assert_eq!(
            verification_outcome(2, &run.results, &run.omitted_checks),
            (false, RequiredGateOutcome::Failed)
        );
    }

    #[tokio::test]
    async fn owner_loss_stops_required_suffix_and_fails_gate() {
        let run = owner_loss_run().await;

        assert_eq!(run.results.len(), 1);
        assert_eq!(run.results[0].class, CheckResultClass::Failed);
        assert_eq!(run.results[0].cleanup, VerificationCleanupState::Incomplete);
        assert!(!run.results[0].timed_out);
        assert_eq!(
            run.results[0].stderr,
            "process executor owner lost; cleanup is unproven"
        );
        assert_eq!(
            run.omitted_checks,
            [OmittedCheck {
                id: "b-later".into(),
                disposition: CheckDispositionInput::Required,
            }]
        );
        assert_eq!(
            verification_outcome(2, &run.results, &run.omitted_checks),
            (false, RequiredGateOutcome::Failed)
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn advisory_incomplete_cleanup_stops_required_suffix_and_fails_gate() {
        let run = incomplete_cleanup_run(CheckDispositionInput::Advisory).await;

        assert_eq!(run.results.len(), 1);
        assert_eq!(run.results[0].cleanup, VerificationCleanupState::Incomplete);
        assert_eq!(
            run.omitted_checks,
            [OmittedCheck {
                id: "b-marker".into(),
                disposition: CheckDispositionInput::Required,
            }]
        );
        assert!(!run.marker.exists(), "omitted required check ran");
        assert_eq!(
            verification_outcome(1, &run.results, &run.omitted_checks),
            (false, RequiredGateOutcome::Incomplete)
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn stdout_over_limit_sets_combined_truncation_without_changing_stderr() {
        let result = run_process_check(
            process_fixture(
                "sh",
                &["-c", "printf '%0300d' 0; printf ok >&2"],
                fixture_root(),
            ),
            &process_definition(1_000, 256),
            VerificationExecution::Platform,
        )
        .await
        .expect("truncated verification result");

        assert!(result.output_truncated);
        assert_eq!(result.stdout.len(), 256);
        assert_eq!(result.stderr, "ok");
    }

    #[cfg(unix)]
    #[test]
    fn descendant_held_pipe_finishes_within_cleanup_watchdog() {
        use std::os::unix::process::CommandExt as _;

        const WATCHDOG: Duration = Duration::from_secs(7);
        let executable = std::env::current_exe().expect("current test executable");
        let mut helper = Command::new(executable);
        helper
            .args([
                "--ignored",
                "--exact",
                "coordination::verification::tests::descendant_held_pipe_helper",
                "--nocapture",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0);
        let mut helper = helper.spawn().expect("spawn descendant-pipe helper");
        let helper_pid = helper.id();
        let started = Instant::now();
        loop {
            match helper.try_wait().expect("observe descendant-pipe helper") {
                Some(status) => {
                    assert!(status.success(), "descendant-pipe helper failed: {status}");
                    break;
                }
                None if started.elapsed() < WATCHDOG => std::thread::yield_now(),
                None => {
                    terminate_process_group(helper_pid);
                    let _ = helper.wait();
                    panic!("descendant-held verification pipes did not finish within {WATCHDOG:?}");
                }
            }
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    #[ignore = "executed by the bounded diagnostic watchdog"]
    async fn descendant_held_pipe_helper() {
        let result = run_process_check(
            process_fixture(
                "sh",
                &["-c", "(while :; do :; done) & while :; do :; done"],
                fixture_root(),
            ),
            &process_definition(100, 256),
            VerificationExecution::Platform,
        )
        .await
        .expect("descendant-held-pipe verification result");
        assert_eq!(result.class, CheckResultClass::TimedOut);
    }

    #[tokio::test]
    async fn explicit_empty_check_selection_is_rejected() {
        let repository = VerificationRepository::new();
        repository.write_policy(selection_policy());
        repository.commit_all("policy");
        let accepted = load_accepted_policy(repository.path(), repository.head())
            .await
            .expect("accepted policy");
        let action = action(CoordinationRole::Worker, LifecycleStage::Implementation);

        assert!(select_checks(&accepted, &action, Some(&[])).is_err());
    }

    #[test]
    fn verification_boundaries_accept_only_their_exact_role() {
        for boundary in [
            VerificationBoundary::Coordinator,
            VerificationBoundary::Worker,
            VerificationBoundary::Reviewer,
        ] {
            for role in [
                CoordinationRole::Coordinator,
                CoordinationRole::Worker,
                CoordinationRole::Reviewer,
            ] {
                assert_eq!(boundary.accepts(role), boundary.required_role() == role);
            }
        }
        assert!(VerificationBoundary::Coordinator.accepts(CoordinationRole::Coordinator));
        assert!(!VerificationBoundary::Coordinator.accepts(CoordinationRole::Worker));
        assert!(!VerificationBoundary::Coordinator.accepts(CoordinationRole::Reviewer));
        assert!(VerificationBoundary::Worker.accepts(CoordinationRole::Worker));
        assert!(VerificationBoundary::Reviewer.accepts(CoordinationRole::Reviewer));
    }

    #[test]
    fn only_coordinator_owned_terminal_bundles_persist() {
        for state in [
            VerificationState::Passed,
            VerificationState::Failed,
            VerificationState::NotApplicable,
        ] {
            assert!(
                VerificationDecision::select(VerificationBoundary::Coordinator, state).persists()
            );
        }
        for state in [
            VerificationState::Incomplete,
            VerificationState::UnsafeCleanup,
        ] {
            assert!(
                !VerificationDecision::select(VerificationBoundary::Coordinator, state).persists()
            );
        }
        for boundary in [VerificationBoundary::Worker, VerificationBoundary::Reviewer] {
            for state in [
                VerificationState::Passed,
                VerificationState::Failed,
                VerificationState::NotApplicable,
                VerificationState::Incomplete,
                VerificationState::UnsafeCleanup,
            ] {
                assert!(!VerificationDecision::select(boundary, state).persists());
            }
        }
    }

    #[tokio::test]
    async fn check_selection_distinguishes_exploration_from_a_complete_gate() {
        let repository = VerificationRepository::new();
        repository.write_policy(selection_policy());
        repository.commit_all("policy");
        let accepted = load_accepted_policy(repository.path(), repository.head())
            .await
            .expect("accepted policy");
        let action = action(CoordinationRole::Worker, LifecycleStage::Implementation);

        let all = select_checks(&accepted, &action, None).expect("all applicable checks");
        assert_eq!(selected_ids(&all), ["advisory", "required"]);
        assert_eq!(all.required_check_count, 1);

        let partial = select_checks(&accepted, &action, Some(&["advisory".into()]))
            .expect("advisory exploration");
        assert_eq!(selected_ids(&partial), ["advisory"]);
        assert_eq!(partial.required_check_count, 1);
        assert_eq!(
            partial.omitted_checks,
            [OmittedCheck {
                id: "required".into(),
                disposition: CheckDispositionInput::Required,
            }]
        );

        let complete = select_checks(&accepted, &action, Some(&["required".into()]))
            .expect("complete required gate");
        assert_eq!(complete.required_check_count, 1);
        assert_eq!(
            complete.omitted_checks,
            [OmittedCheck {
                id: "advisory".into(),
                disposition: CheckDispositionInput::Advisory,
            }]
        );

        assert!(matches!(
            select_checks(
                &accepted,
                &action,
                Some(&["required".into(), "required".into()])
            ),
            Err(VerificationError::DuplicateCheck(id)) if id == "required"
        ));
        assert!(matches!(
            select_checks(&accepted, &action, Some(&["unknown".into()])),
            Err(VerificationError::UnknownCheck(id)) if id == "unknown"
        ));
    }

    #[test]
    fn verification_profiles_select_task_cycle_initiative_and_project_gates() {
        let cases = [
            (
                LifecycleStage::Implementation,
                "P02/I01/S01/C01/T01",
                "task_focused",
            ),
            (
                LifecycleStage::HolisticCycleReview,
                "P02/I01/S01/C01",
                "cycle_unit",
            ),
            (
                LifecycleStage::InitiativeReview,
                "P02/I01",
                "initiative_full",
            ),
            (LifecycleStage::ProjectReview, "P02", "project_finalization"),
            (
                LifecycleStage::AuthorizedPublication,
                "P02",
                "project_finalization",
            ),
        ];

        for (stage, path, expected) in cases {
            let mut action = action(CoordinationRole::Coordinator, stage);
            action.target_path = HierarchyPath::parse(path).expect("profile target path");
            assert_eq!(
                active_workflow()
                    .expect("production workflow")
                    .action_verification_profile(action.stage, action.target_path.kind())
                    .expect("selected verification profile")
                    .as_str(),
                expected
            );
        }

        let workflow = active_workflow().expect("production workflow");
        assert_eq!(
            workflow
                .publication_profile(PublicationKind::Cycle)
                .expect("cycle publication profile")
                .as_str(),
            "cycle_unit"
        );
        assert_eq!(
            workflow
                .publication_profile(PublicationKind::Project)
                .expect("project publication profile")
                .as_str(),
            "project_finalization"
        );
    }

    #[tokio::test]
    async fn cycle_publication_selection_and_terminal_gate_use_cycle_profile() {
        let repository = VerificationRepository::new();
        repository.write_policy(
            br#"{
              "schema": 2,
              "checks": [{
                "id": "cycle-publication-check",
                "provider": {
                  "kind": "git_integrity",
                  "operation": "object_connectivity"
                },
                "roles": ["coordinator"],
                "profiles": ["cycle_unit"],
                "disposition": "required",
                "working_directory": {"kind": "repository_root"},
                "timeout_ms": 1000,
                "output_limit_bytes": 1024
              }]
            }"#,
        );
        repository.write("README.md", "cycle publication fixture\n");
        repository.commit_all("cycle publication fixture");
        let accepted = load_accepted_policy(repository.path(), repository.head())
            .await
            .expect("accepted cycle publication policy");
        let mut action = action(
            CoordinationRole::Coordinator,
            LifecycleStage::AuthorizedPublication,
        );
        action.target_path =
            HierarchyPath::parse("P02/I01/S01/C01").expect("cycle publication target");
        action.action = StoredActionKind::Publish;

        let selected = select_checks(&accepted, &action, None).expect("execution selection");
        assert_eq!(selected_ids(&selected), ["cycle-publication-check"]);

        let worktree_root = repository
            .path()
            .canonicalize()
            .expect("canonical worktree");
        let frozen = FrozenAssignmentContext {
            assignment_id: action
                .assignment_id
                .clone()
                .expect("publication assignment"),
            context_digest: ContextDigest::parse(super::sha256::digest_hex(b"context"))
                .expect("context digest"),
            policy_blob_id: accepted.blob_id().as_str().to_owned(),
            policy_digest: accepted.digest().clone(),
            snapshot_digest: action
                .planning_snapshot_digest
                .clone()
                .expect("snapshot digest"),
            planning_context_digest: ContextDigest::parse(super::sha256::digest_hex(b"planning"))
                .expect("planning context digest"),
            prompt_json: "{}".into(),
            repository_basis: RepositoryBasisView {
                repository_root: worktree_root.join(".git").to_string_lossy().into_owned(),
                worktree_root: worktree_root.to_string_lossy().into_owned(),
                branch: "refs/heads/main".into(),
                base_commit: repository.head().as_str().to_owned(),
                base_tree: git(repository.path(), &["rev-parse", "HEAD^{tree}"]),
                status_digest: super::sha256::digest_hex(b"clean"),
                authorized_write_paths: Vec::new(),
            },
        };
        let store = CoordinationStore::open_memory_isolated()
            .await
            .expect("store");

        assert!(matches!(
            store
                .require_terminal_verification_gate(&action, &frozen)
                .await,
            Err(LifecycleError::IncompleteVerificationGate)
        ));
    }

    #[test]
    fn zero_required_checks_do_not_pass_a_required_gate() {
        assert_eq!(
            verification_outcome(0, &[], &[]),
            (false, RequiredGateOutcome::NotApplicable)
        );
    }

    #[test]
    fn advisory_only_checks_do_not_pass_a_required_gate() {
        assert_eq!(
            verification_outcome(
                0,
                &[result("advisory", CheckDispositionInput::Advisory, false)],
                &[],
            ),
            (false, RequiredGateOutcome::NotApplicable)
        );
    }

    #[test]
    fn not_applicable_is_cleanup_safe_and_submission_ready() {
        let mut bundle = digest_fixture_bundle();
        bundle.results.clear();
        bundle.omitted_checks.clear();
        bundle.selected_passed = false;
        bundle.required_check_count = 0;
        bundle.required_gate = RequiredGateOutcome::NotApplicable;
        bundle.bundle_digest = verification_bundle_digest(&bundle).expect("not-applicable digest");

        for role in [
            RoleInput::Coordinator,
            RoleInput::Worker,
            RoleInput::Reviewer,
        ] {
            bundle.role = role;
            bundle.bundle_digest =
                verification_bundle_digest(&bundle).expect("role-specific empty digest");
            let receipt = verification_receipt(&bundle);
            assert_eq!(receipt.state, VerificationState::NotApplicable);
            assert!(receipt.cleanup_safe);
            assert!(receipt.submission.is_some());
            assert_eq!(receipt.evidence.required_check_count, 0);
            assert!(receipt.evidence.omitted_checks.is_empty());
            assert_eq!(receipt.evidence.role, role);
        }
    }

    #[test]
    fn failed_and_incomplete_results_do_not_offer_terminal_submission() {
        let mut failed = digest_fixture_bundle();
        failed.results[0].class = CheckResultClass::Failed;
        failed.selected_passed = false;
        failed.required_gate = RequiredGateOutcome::Failed;
        failed.bundle_digest = verification_bundle_digest(&failed).expect("failed digest");
        assert!(verification_receipt(&failed).submission.is_none());

        let mut incomplete = digest_fixture_bundle();
        incomplete.results.clear();
        incomplete.omitted_checks = vec![OmittedCheck {
            id: "required-one".into(),
            disposition: CheckDispositionInput::Required,
        }];
        incomplete.selected_passed = false;
        incomplete.required_gate = RequiredGateOutcome::Incomplete;
        incomplete.bundle_digest =
            verification_bundle_digest(&incomplete).expect("incomplete digest");
        let receipt = verification_receipt(&incomplete);
        assert_eq!(receipt.state, VerificationState::Incomplete);
        assert!(receipt.submission.is_none());
        assert_eq!(receipt.evidence.omitted_checks, incomplete.omitted_checks);
    }

    #[test]
    fn partial_required_selection_is_incomplete() {
        assert_eq!(
            verification_outcome(
                2,
                &[result(
                    "required-one",
                    CheckDispositionInput::Required,
                    true
                )],
                &[],
            ),
            (true, RequiredGateOutcome::Incomplete)
        );
    }

    #[test]
    fn omitted_required_check_is_incomplete_without_cleanup_failure() {
        assert_eq!(
            verification_outcome(
                1,
                &[result("advisory", CheckDispositionInput::Advisory, true,)],
                &[OmittedCheck {
                    id: "required".into(),
                    disposition: CheckDispositionInput::Required,
                }],
            ),
            (true, RequiredGateOutcome::Incomplete)
        );
    }

    #[test]
    fn all_applicable_required_checks_selected_and_passing_pass_the_gate() {
        assert_eq!(
            verification_outcome(
                2,
                &[
                    result("required-one", CheckDispositionInput::Required, true),
                    result("required-two", CheckDispositionInput::Required, true),
                    result("advisory", CheckDispositionInput::Advisory, false),
                ],
                &[],
            ),
            (false, RequiredGateOutcome::Passed)
        );
    }

    #[test]
    fn any_failed_required_check_fails_the_gate() {
        assert_eq!(
            verification_outcome(
                2,
                &[
                    result("required-one", CheckDispositionInput::Required, false),
                    result("advisory", CheckDispositionInput::Advisory, true),
                ],
                &[],
            ),
            (false, RequiredGateOutcome::Failed)
        );
    }

    #[test]
    fn corrected_bundle_digest_is_domain_separated_and_orders_omissions() {
        let mut bundle = digest_fixture_bundle();
        let baseline = verification_bundle_digest(&bundle).expect("baseline digest");
        assert_eq!(
            verification_bundle_digest(&bundle).expect("repeat baseline digest"),
            baseline
        );

        bundle.results[0].cleanup = VerificationCleanupState::Complete;
        let corrected = verification_bundle_digest(&bundle).expect("corrected digest");
        assert_ne!(corrected, baseline);
        assert_eq!(
            verification_bundle_digest(&bundle).expect("repeat corrected digest"),
            corrected
        );

        bundle.omitted_checks = vec![
            OmittedCheck {
                id: "required-two".into(),
                disposition: CheckDispositionInput::Required,
            },
            OmittedCheck {
                id: "advisory-three".into(),
                disposition: CheckDispositionInput::Advisory,
            },
        ];
        let ordered = verification_bundle_digest(&bundle).expect("ordered omissions digest");
        bundle.omitted_checks.reverse();
        assert_ne!(
            verification_bundle_digest(&bundle).expect("reordered omissions digest"),
            ordered
        );

        let before_workflow_change = verification_bundle_digest(&bundle).expect("workflow basis");
        bundle.workflow_contract_digest = super::sha256::digest_hex(b"changed workflow");
        assert_ne!(
            verification_bundle_digest(&bundle).expect("changed workflow digest"),
            before_workflow_change
        );
    }

    #[tokio::test]
    async fn persistence_rejects_outcomes_that_are_not_required_gates() {
        let store = CoordinationStore::open_memory_isolated()
            .await
            .expect("store");
        let repository = VerificationRepository::new();
        repository.write("README.md", "verification fixture\n");
        repository.commit_all("verification fixture");
        let observation = inspect_worktree(
            repository
                .path()
                .canonicalize()
                .expect("canonical verification fixture"),
        )
        .await
        .expect("repository observation");
        let action = action(CoordinationRole::Worker, LifecycleStage::Implementation);
        let context =
            ContextDigest::parse(super::sha256::digest_hex(b"context")).expect("context digest");
        let frozen = FrozenAssignmentContext {
            assignment_id: action.assignment_id.clone().expect("assignment"),
            context_digest: context.clone(),
            policy_blob_id: "1111111111111111111111111111111111111111".into(),
            policy_digest: ContentDigest::parse(super::sha256::digest_hex(b"policy"))
                .expect("policy digest"),
            snapshot_digest: action
                .planning_snapshot_digest
                .clone()
                .expect("snapshot digest"),
            planning_context_digest: context.clone(),
            prompt_json: "{}".into(),
            repository_basis: RepositoryBasisView {
                repository_root: "/tmp/repository/.git".into(),
                worktree_root: "/tmp/repository".into(),
                branch: "refs/heads/main".into(),
                base_commit: "1111111111111111111111111111111111111111".into(),
                base_tree: "2222222222222222222222222222222222222222".into(),
                status_digest: super::sha256::digest_hex(b"status"),
                authorized_write_paths: vec!["src".into()],
            },
        };
        let bundle = VerificationBundle {
            workspace_id: action.workspace_id.to_string(),
            path: action.target_path.to_string(),
            generation: action.generation,
            context_digest: context.as_str().to_owned(),
            planning_snapshot_digest: frozen.snapshot_digest.as_str().to_owned(),
            policy_blob: frozen.policy_blob_id.clone(),
            policy_digest: frozen.policy_digest.as_str().to_owned(),
            workflow_contract_digest: active_workflow()
                .expect("workflow")
                .contract_digest()
                .expect("workflow digest"),
            verification_profile: "task_focused".into(),
            repository_basis: frozen.repository_basis.clone(),
            role: RoleInput::Worker,
            stage: LifecycleStage::Implementation.into(),
            results: vec![result("advisory", CheckDispositionInput::Advisory, true)],
            omitted_checks: Vec::new(),
            selected_passed: true,
            required_check_count: 1,
            required_gate: RequiredGateOutcome::Incomplete,
            bundle_digest: super::sha256::digest_hex(b"partial bundle"),
        };

        for required_gate in [
            RequiredGateOutcome::NotApplicable,
            RequiredGateOutcome::Incomplete,
        ] {
            let mut guarded = bundle.clone();
            guarded.required_gate = required_gate;
            assert!(matches!(
                store
                    .record_verification_bundle(
                        &action.workspace_id,
                        &action,
                        &frozen,
                        &guarded,
                        &observation,
                    )
                    .await,
                Err(LifecycleError::IncompleteVerificationGate)
            ));
        }
        let mut forged_pass = bundle;
        forged_pass.required_gate = RequiredGateOutcome::Passed;
        assert!(matches!(
            store
                .record_verification_bundle(
                    &action.workspace_id,
                    &action,
                    &frozen,
                    &forged_pass,
                    &observation,
                )
                .await,
            Err(LifecycleError::IncompleteVerificationGate)
        ));
        assert_eq!(store.event_count().await.expect("event count"), 0);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn repository_task_executes_the_exact_accepted_executable_blob() {
        use std::os::unix::fs::PermissionsExt;

        let repository = VerificationRepository::new();
        repository.write("checks/run", "#!/bin/sh\nprintf accepted\n");
        fs::set_permissions(
            repository.path().join("checks/run"),
            fs::Permissions::from_mode(0o755),
        )
        .expect("accepted executable mode");
        repository.commit_all("accepted task");
        let spec =
            repository_task_spec_for(&repository, "checks/run").expect("accepted repository task");
        let accepted_blob = spec
            .invocation()
            .accepted_blob_id
            .expect("accepted blob binding");
        let result = run_process_check(
            spec,
            &repository_task_definition(),
            VerificationExecution::Platform,
        )
        .await
        .expect("accepted repository task result");

        assert_eq!(result.class, CheckResultClass::Passed);
        assert_eq!(result.stdout, "accepted");
        assert_eq!(result.command.accepted_blob_id, Some(accepted_blob));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn committed_repository_task_symlink_is_rejected_before_specification() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        let outside = std::env::temp_dir().join(format!(
            "pisct-t03-committed-symlink-{}",
            uuid::Uuid::now_v7()
        ));
        fs::write(&outside, "#!/bin/sh\nprintf escaped\n").expect("outside executable");
        fs::set_permissions(&outside, fs::Permissions::from_mode(0o755))
            .expect("outside executable mode");

        let committed_link = VerificationRepository::new();
        fs::create_dir_all(committed_link.path().join("checks")).expect("checks directory");
        symlink(&outside, committed_link.path().join("checks/run")).expect("committed link");
        committed_link.commit_all("committed link");
        assert!(repository_task_spec_for(&committed_link, "checks/run").is_err());

        fs::remove_file(outside).expect("remove outside executable");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn worktree_repository_task_symlink_is_classified_as_rejected_executable() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        let outside = std::env::temp_dir().join(format!(
            "pisct-t03-worktree-symlink-{}",
            uuid::Uuid::now_v7()
        ));
        fs::write(&outside, "#!/bin/sh\nprintf escaped\n").expect("outside executable");
        fs::set_permissions(&outside, fs::Permissions::from_mode(0o755))
            .expect("outside executable mode");

        let replacement = VerificationRepository::new();
        replacement.write("checks/run", "#!/bin/sh\nprintf accepted\n");
        fs::set_permissions(
            replacement.path().join("checks/run"),
            fs::Permissions::from_mode(0o755),
        )
        .expect("accepted executable mode");
        replacement.commit_all("accepted task");
        let spec =
            repository_task_spec_for(&replacement, "checks/run").expect("accepted repository task");
        fs::remove_file(replacement.path().join("checks/run")).expect("remove worktree task");
        symlink(&outside, replacement.path().join("checks/run")).expect("replacement link");
        let result = run_process_check(
            spec,
            &repository_task_definition(),
            VerificationExecution::Platform,
        )
        .await
        .expect("symlink rejection result");
        assert_eq!(result.class, CheckResultClass::RejectedExecutable);
        assert!(!result.stdout.contains("escaped"));
        fs::remove_file(outside).expect("remove outside executable");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn repository_task_rejects_changed_worktree_executable() {
        use std::os::unix::fs::PermissionsExt;

        let repository = VerificationRepository::new();
        repository.write("checks/run", "#!/bin/sh\nprintf accepted\n");
        fs::set_permissions(
            repository.path().join("checks/run"),
            fs::Permissions::from_mode(0o755),
        )
        .expect("accepted executable mode");
        repository.commit_all("accepted task");
        let base = repository.head();
        repository.write("checks/run", "#!/bin/sh\nprintf changed\n");
        fs::set_permissions(
            repository.path().join("checks/run"),
            fs::Permissions::from_mode(0o755),
        )
        .expect("changed executable mode");
        let provider = CheckProvider::RepositoryTask {
            executable: RepositoryRelativePath::normalize("checks/run")
                .expect("repository task path"),
            arguments: Vec::new(),
        };
        let spec = process_spec(
            &provider,
            &WorkingDirectory::RepositoryRoot,
            repository.path(),
            base.as_str(),
        )
        .expect("repository task process");
        let result = run_process_check(
            spec,
            &repository_task_definition(),
            VerificationExecution::Platform,
        )
        .await
        .expect("changed worktree executable result");

        assert_eq!(result.class, CheckResultClass::RejectedExecutable);
    }

    #[cfg(unix)]
    #[test]
    fn non_executable_repository_task_blob_is_rejected_before_specification() {
        let repository = VerificationRepository::new();
        repository.write("checks/run", "#!/bin/sh\nprintf inactive\n");
        repository.commit_all("non executable task");
        assert!(repository_task_spec_for(&repository, "checks/run").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn absent_repository_task_blob_is_rejected_before_specification() {
        let repository = VerificationRepository::new();
        repository.write("README.md", "repository without task\n");
        repository.commit_all("repository without task");
        assert!(repository_task_spec_for(&repository, "checks/missing").is_err());
    }

    fn action(role: CoordinationRole, stage: LifecycleStage) -> ActionRecord {
        ActionRecord {
            action_id: AssignmentId::generate().to_string(),
            workspace_id: WorkspaceId::generate(),
            project_path: HierarchyPath::parse("P02").expect("project"),
            target_path: HierarchyPath::parse("P02/I01/S01/C01/T01").expect("task"),
            generation: 1,
            role,
            action: StoredActionKind::Implement,
            stage,
            state: StoredAssignmentState::CheckedOut,
            precedence: 4,
            assignment_id: Some(AssignmentId::generate()),
            planning_snapshot_id: Some(PlanningSnapshotId::generate()),
            planning_snapshot_digest: Some(
                ContentDigest::parse(super::sha256::digest_hex(b"snapshot"))
                    .expect("snapshot digest"),
            ),
            dependencies: Vec::new(),
        }
    }

    fn selection_policy() -> &'static [u8] {
        br#"{
          "schema": 2,
          "checks": [
            {
              "id": "required",
              "provider": {
                "kind": "git_integrity",
                "operation": "object_connectivity"
              },
              "roles": ["worker"],
              "profiles": ["task_focused"],
              "disposition": "required",
              "working_directory": {"kind": "repository_root"},
              "timeout_ms": 1000,
              "output_limit_bytes": 1024
            },
            {
              "id": "advisory",
              "provider": {
                "kind": "git_integrity",
                "operation": "worktree_scope"
              },
              "roles": ["worker"],
              "profiles": ["task_focused"],
              "disposition": "advisory",
              "working_directory": {"kind": "repository_root"},
              "timeout_ms": 1000,
              "output_limit_bytes": 1024
            }
          ]
        }"#
    }

    fn selected_ids<'a>(selected: &'a SelectedChecks<'a>) -> Vec<&'a str> {
        selected
            .definitions
            .iter()
            .map(|definition| definition.id())
            .collect()
    }

    fn result(id: &str, disposition: CheckDispositionInput, passed: bool) -> CheckResult {
        CheckResult {
            id: id.into(),
            disposition,
            class: if passed {
                CheckResultClass::Passed
            } else {
                CheckResultClass::Failed
            },
            cleanup: VerificationCleanupState::NotApplicable,
            exit_code: Some(i32::from(!passed)),
            timed_out: false,
            output_truncated: false,
            stdout: String::new(),
            stderr: String::new(),
            stdout_digest: super::sha256::digest_hex(b""),
            stderr_digest: super::sha256::digest_hex(b""),
            command: ProcessInvocation {
                provider: "test".into(),
                executable: "test".into(),
                arguments: Vec::new(),
                working_directory: "/tmp".into(),
                accepted_blob_id: None,
            },
        }
    }

    fn digest_fixture_bundle() -> VerificationBundle {
        VerificationBundle {
            workspace_id: "workspace".into(),
            path: "P02/I01/S01/C01/T01".into(),
            generation: 1,
            context_digest: super::sha256::digest_hex(b"context"),
            planning_snapshot_digest: super::sha256::digest_hex(b"snapshot"),
            policy_blob: "1111111111111111111111111111111111111111".into(),
            policy_digest: super::sha256::digest_hex(b"policy"),
            workflow_contract_digest: super::sha256::digest_hex(b"workflow"),
            verification_profile: "task_focused".into(),
            repository_basis: RepositoryBasisView {
                repository_root: "/repo/.git".into(),
                worktree_root: "/repo".into(),
                branch: "refs/heads/main".into(),
                base_commit: "2222222222222222222222222222222222222222".into(),
                base_tree: "3333333333333333333333333333333333333333".into(),
                status_digest: super::sha256::digest_hex(b"status"),
                authorized_write_paths: vec!["src".into()],
            },
            role: RoleInput::Worker,
            stage: LifecycleStage::Implementation.into(),
            results: vec![result(
                "required-one",
                CheckDispositionInput::Required,
                true,
            )],
            omitted_checks: Vec::new(),
            selected_passed: true,
            required_check_count: 1,
            required_gate: RequiredGateOutcome::Passed,
            bundle_digest: String::new(),
        }
    }

    fn repository_task_definition() -> CheckDefinition {
        CheckPolicy::parse(
            br#"{
              "schema": 2,
              "checks": [{
                "id": "repository-task",
                "provider": {
                  "kind": "repository_task",
                  "executable": "checks/run",
                  "arguments": []
                },
                "roles": ["worker"],
                "profiles": ["task_focused"],
                "disposition": "required",
                "working_directory": {"kind": "repository_root"},
                "timeout_ms": 1000,
                "output_limit_bytes": 1024
              }]
            }"#,
        )
        .expect("repository task policy")
        .checks()
        .first()
        .expect("repository task definition")
        .clone()
    }

    fn process_definition(timeout_ms: u64, output_limit_bytes: u64) -> CheckDefinition {
        CheckPolicy::parse(
            format!(
                r#"{{
                  "schema": 2,
                  "checks": [{{
                    "id": "process-fixture",
                    "provider": {{
                      "kind": "git_integrity",
                      "operation": "object_connectivity"
                    }},
                    "roles": ["worker"],
                    "profiles": ["task_focused"],
                    "disposition": "required",
                    "working_directory": {{"kind": "repository_root"}},
                    "timeout_ms": {timeout_ms},
                    "output_limit_bytes": {output_limit_bytes}
                  }}]
                }}"#
            )
            .as_bytes(),
        )
        .expect("process fixture policy")
        .checks()
        .first()
        .expect("process fixture definition")
        .clone()
    }

    #[cfg(unix)]
    struct IncompleteCleanupRun {
        results: Vec<CheckResult>,
        omitted_checks: Vec<OmittedCheck>,
        marker: PathBuf,
        _repository: VerificationRepository,
    }

    struct OwnerLossRun {
        results: Vec<CheckResult>,
        omitted_checks: Vec<OmittedCheck>,
        _repository: VerificationRepository,
    }

    async fn owner_loss_run() -> OwnerLossRun {
        let repository = VerificationRepository::new();
        repository.write("README.md", "executor owner-loss fixture\n");
        repository.commit_all("executor owner-loss fixture");
        let policy = CheckPolicy::parse(
            br#"{
              "schema": 2,
              "checks": [
                {
                  "id": "a-owner-loss",
                  "provider": {
                    "kind": "git_integrity",
                    "operation": "object_connectivity"
                  },
                  "roles": ["worker"],
                  "profiles": ["task_focused"],
                  "disposition": "required",
                  "working_directory": {"kind": "repository_root"},
                  "timeout_ms": 1000,
                  "output_limit_bytes": 1024
                },
                {
                  "id": "b-later",
                  "provider": {
                    "kind": "git_integrity",
                    "operation": "worktree_scope"
                  },
                  "roles": ["worker"],
                  "profiles": ["task_focused"],
                  "disposition": "required",
                  "working_directory": {"kind": "repository_root"},
                  "timeout_ms": 1000,
                  "output_limit_bytes": 1024
                }
              ]
            }"#,
        )
        .expect("owner-loss cleanup policy");
        let (results, omitted_checks) = run_cleanup_stopping_definitions(
            &repository,
            &policy,
            VerificationExecution::ExecutorOwnerLoss,
        )
        .await;
        OwnerLossRun {
            results,
            omitted_checks,
            _repository: repository,
        }
    }

    #[cfg(unix)]
    async fn incomplete_cleanup_run(
        first_disposition: CheckDispositionInput,
    ) -> IncompleteCleanupRun {
        cleanup_stopping_run(first_disposition, VerificationExecution::FailedTerminator).await
    }

    #[cfg(unix)]
    async fn cleanup_stopping_run(
        first_disposition: CheckDispositionInput,
        execution: VerificationExecution,
    ) -> IncompleteCleanupRun {
        use std::os::unix::fs::PermissionsExt;

        let repository = VerificationRepository::new();
        let marker = repository.path().join("later-check-ran");
        repository.write("checks/a-incomplete", "#!/bin/sh\nwhile :; do :; done\n");
        repository.write(
            "checks/b-marker",
            &format!("#!/bin/sh\nprintf marker > '{}'\n", marker.display()),
        );
        for executable in ["checks/a-incomplete", "checks/b-marker"] {
            fs::set_permissions(
                repository.path().join(executable),
                fs::Permissions::from_mode(0o755),
            )
            .expect("verification fixture executable mode");
        }
        repository.commit_all("incomplete cleanup fixture");
        let first_disposition = match first_disposition {
            CheckDispositionInput::Required => "required",
            CheckDispositionInput::Advisory => "advisory",
        };
        let policy = CheckPolicy::parse(
            format!(
                r#"{{
                  "schema": 2,
                  "checks": [
                    {{
                      "id": "a-incomplete",
                      "provider": {{
                        "kind": "repository_task",
                        "executable": "checks/a-incomplete",
                        "arguments": []
                      }},
                      "roles": ["worker"],
                      "profiles": ["task_focused"],
                      "disposition": "{first_disposition}",
                      "working_directory": {{"kind": "repository_root"}},
                      "timeout_ms": 100,
                      "output_limit_bytes": 1024
                    }},
                    {{
                      "id": "b-marker",
                      "provider": {{
                        "kind": "repository_task",
                        "executable": "checks/b-marker",
                        "arguments": []
                      }},
                      "roles": ["worker"],
                      "profiles": ["task_focused"],
                      "disposition": "required",
                      "working_directory": {{"kind": "repository_root"}},
                      "timeout_ms": 1000,
                      "output_limit_bytes": 1024
                    }}
                  ]
                }}"#
            )
            .as_bytes(),
        )
        .expect("incomplete cleanup policy");
        let (results, omitted_checks) =
            run_cleanup_stopping_definitions(&repository, &policy, execution).await;

        IncompleteCleanupRun {
            results,
            omitted_checks,
            marker,
            _repository: repository,
        }
    }

    async fn run_cleanup_stopping_definitions(
        repository: &VerificationRepository,
        policy: &CheckPolicy,
        execution: VerificationExecution,
    ) -> (Vec<CheckResult>, Vec<OmittedCheck>) {
        let store = CoordinationStore::open_memory_isolated()
            .await
            .expect("store");
        let action = action(CoordinationRole::Worker, LifecycleStage::Implementation);
        let context = ContextDigest::parse(super::sha256::digest_hex(b"cleanup context"))
            .expect("cleanup context digest");
        let frozen = FrozenAssignmentContext {
            assignment_id: action.assignment_id.clone().expect("assignment"),
            context_digest: context.clone(),
            policy_blob_id: repository.head().as_str().to_owned(),
            policy_digest: ContentDigest::parse(super::sha256::digest_hex(b"cleanup policy"))
                .expect("cleanup policy digest"),
            snapshot_digest: action
                .planning_snapshot_digest
                .clone()
                .expect("snapshot digest"),
            planning_context_digest: context,
            prompt_json: "{}".into(),
            repository_basis: RepositoryBasisView {
                repository_root: repository
                    .path()
                    .join(".git")
                    .to_string_lossy()
                    .into_owned(),
                worktree_root: repository.path().to_string_lossy().into_owned(),
                branch: "refs/heads/main".into(),
                base_commit: repository.head().as_str().to_owned(),
                base_tree: git(repository.path(), &["rev-parse", "HEAD^{tree}"]),
                status_digest: super::sha256::digest_hex(b"clean"),
                authorized_write_paths: vec!["checks".into()],
            },
        };
        let definitions = policy.checks().iter().collect();
        let process_owners = VerificationProcessOwners::default();
        let (results, omitted_checks) = run_selected_definitions(
            &store,
            &action.workspace_id,
            &action,
            &frozen,
            definitions,
            VerificationRunContext {
                execution,
                cancellation: RequestCancellation::pending(),
                process_owners: &process_owners,
            },
        )
        .await
        .expect("incomplete cleanup verification run");
        (results, omitted_checks)
    }

    fn fixture_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
    }

    #[cfg(unix)]
    async fn process_is_live(process_id: &str) -> bool {
        let mut command = tokio::process::Command::new("ps");
        command
            .args(["-o", "state=", "-p", process_id])
            .kill_on_drop(true);
        let output = timeout(Duration::from_secs(1), command.output())
            .await
            .expect("process observation deadline")
            .expect("process observation");
        output.status.success()
            && String::from_utf8_lossy(&output.stdout)
                .trim()
                .chars()
                .next()
                .is_some_and(|state| state != 'Z')
    }

    fn process_fixture(executable: &str, arguments: &[&str], cwd: PathBuf) -> ProcessSpec {
        ProcessSpec {
            provider: "test",
            executable: PathBuf::from(executable),
            arguments: arguments
                .iter()
                .map(|argument| (*argument).into())
                .collect(),
            working_directory: cwd.clone(),
            repository_root: cwd,
            accepted_executable: None,
        }
    }

    #[cfg(unix)]
    fn terminate_process_group(process_id: u32) {
        let status = Command::new("kill")
            .args(["-KILL", &format!("-{process_id}")])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .expect("terminate descendant-pipe helper group");
        assert!(status.success(), "could not terminate helper process group");
    }

    fn repository_task_spec_for(
        repository: &VerificationRepository,
        executable: &str,
    ) -> Result<ProcessSpec, VerificationError> {
        let provider = CheckProvider::RepositoryTask {
            executable: RepositoryRelativePath::normalize(executable)
                .expect("repository task path"),
            arguments: Vec::new(),
        };
        process_spec(
            &provider,
            &WorkingDirectory::RepositoryRoot,
            repository.path(),
            repository.head().as_str(),
        )
    }

    struct VerificationRepository {
        root: PathBuf,
    }

    impl VerificationRepository {
        fn new() -> Self {
            let root = std::env::temp_dir()
                .join(format!("pisct-t04-verification-{}", uuid::Uuid::now_v7()));
            fs::create_dir_all(root.join(".pisct")).expect("verification repository");
            git(&root, &["init", "-b", "main"]);
            git(&root, &["config", "user.name", "PISCT Test"]);
            git(&root, &["config", "user.email", "pisct@example.invalid"]);
            Self { root }
        }

        fn path(&self) -> &Path {
            &self.root
        }

        fn write(&self, relative: &str, content: &str) {
            let path = self.root.join(relative);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).expect("file parent");
            }
            fs::write(path, content).expect("write repository file");
        }

        fn write_policy(&self, bytes: &[u8]) {
            fs::write(self.root.join(".pisct/checks.json"), bytes).expect("write policy");
        }

        fn commit_all(&self, message: &str) {
            git(&self.root, &["add", "--all"]);
            git(&self.root, &["commit", "-m", message]);
        }

        fn head(&self) -> super::super::domain::GitObjectId {
            super::super::domain::GitObjectId::parse(git(&self.root, &["rev-parse", "HEAD"]))
                .expect("Git object identity")
        }
    }

    impl Drop for VerificationRepository {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn git(root: &Path, arguments: &[&str]) -> String {
        let output = Command::new("git")
            .args(arguments)
            .current_dir(root)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .expect("run Git");
        assert!(
            output.status.success(),
            "git {arguments:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout)
            .expect("Git UTF-8")
            .trim()
            .to_owned()
    }
}
