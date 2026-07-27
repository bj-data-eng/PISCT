use std::{
    collections::BTreeSet,
    fmt,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use crate::sha256;

use super::{
    check_policy::{
        AcceptedCheckPolicy, CargoProfile, CargoTargetSelector, CheckDefinition, CheckDisposition,
        CheckPolicyError, CheckProvider, WorkingDirectory, load_accepted_policy,
    },
    domain::{
        CargoOperation, ContextDigest, CoordinationRole, GeneratedPlansMode, GitIntegrityOperation,
        RustEdition, WorkspaceId,
    },
    git_adapter::inspect_worktree,
    lifecycle::{ActionRecord, FrozenAssignmentContext, LifecycleError},
    role::{
        CheckDispositionInput, CheckResult, CheckResultClass, ProcessInvocation, VerificationBundle,
    },
    store::P02Store,
};

#[derive(Debug)]
pub(super) enum VerificationError {
    Lifecycle(LifecycleError),
    Policy(CheckPolicyError),
    Serialize(serde_json::Error),
    UnknownCheck(String),
    StalePolicy,
    Join(tokio::task::JoinError),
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
            Self::UnknownCheck(id) => write!(formatter, "check '{id}' is not applicable"),
            Self::StalePolicy => {
                formatter.write_str("accepted check policy no longer matches the frozen assignment")
            }
            Self::Join(error) => write!(formatter, "blocking verification failed: {error}"),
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

#[derive(Debug, Clone)]
pub(super) struct ProcessSpec {
    provider: &'static str,
    executable: PathBuf,
    arguments: Vec<String>,
    working_directory: PathBuf,
}

impl ProcessSpec {
    fn invocation(&self) -> ProcessInvocation {
        ProcessInvocation {
            provider: self.provider.to_owned(),
            executable: self.executable.to_string_lossy().into_owned(),
            arguments: self.arguments.clone(),
            working_directory: self.working_directory.to_string_lossy().into_owned(),
        }
    }
}

pub(super) async fn verify_assignment(
    store: &P02Store,
    workspace_id: &WorkspaceId,
    path: &super::path::HierarchyPath,
    required_role: Option<CoordinationRole>,
    generation: u64,
    context_digest: &ContextDigest,
    check_ids: Option<&[String]>,
) -> Result<VerificationBundle, VerificationError> {
    let (action, frozen) = match required_role {
        Some(role) => {
            store
                .current_action_for_role(workspace_id, path, role)
                .await?
        }
        None => store.current_action_any_role(workspace_id, path).await?,
    };
    validate_frozen(&action, &frozen, generation, context_digest)?;
    store
        .validate_frozen_planning_basis(&action, &frozen)
        .await?;
    let observation = inspect_worktree(Path::new(&frozen.repository_basis.worktree_root))
        .await
        .map_err(|error| VerificationError::Internal(error.to_string()))?;
    if observation.worktree_root().as_str() != frozen.repository_basis.worktree_root
        || observation.head_reference() != frozen.repository_basis.branch
    {
        return Err(VerificationError::Lifecycle(LifecycleError::StaleContext));
    }
    let accepted = load_accepted_policy(
        Path::new(&frozen.repository_basis.worktree_root),
        super::domain::GitObjectId::parse(frozen.repository_basis.base_commit.clone())
            .map_err(|error| VerificationError::Internal(error.to_string()))?,
    )
    .await?;
    if accepted.blob_id().as_str() != frozen.policy_blob_id
        || accepted.digest() != &frozen.policy_digest
    {
        return Err(VerificationError::StalePolicy);
    }
    let selected = select_checks(&accepted, &action, check_ids)?;
    let mut results = Vec::with_capacity(selected.len());
    for definition in selected {
        results.push(run_definition(store, workspace_id, &action, &frozen, definition).await?);
    }
    let required_passed = results.iter().all(|result| {
        result.disposition == CheckDispositionInput::Advisory
            || result.class == CheckResultClass::Passed
    });
    let digest_input = serde_json::to_vec(&(
        path.to_string(),
        generation,
        context_digest.as_str(),
        accepted.blob_id().as_str(),
        accepted.digest().as_str(),
        &results,
    ))?;
    Ok(VerificationBundle {
        path: path.to_string(),
        generation,
        context_digest: context_digest.as_str().to_owned(),
        policy_blob: accepted.blob_id().as_str().to_owned(),
        policy_digest: accepted.digest().as_str().to_owned(),
        role: action.role.into(),
        stage: action.stage.into(),
        results,
        required_passed,
        bundle_digest: sha256::digest_hex(&digest_input),
    })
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
) -> Result<Vec<&'a CheckDefinition>, VerificationError> {
    let applicable = accepted.policy().applicable(action.role, action.stage);
    let Some(check_ids) = check_ids else {
        return Ok(applicable);
    };
    let requested = check_ids.iter().cloned().collect::<BTreeSet<_>>();
    if requested.len() != check_ids.len() {
        return Err(VerificationError::UnknownCheck(
            "duplicate requested check ID".into(),
        ));
    }
    for id in &requested {
        if !applicable.iter().any(|definition| definition.id() == id) {
            return Err(VerificationError::UnknownCheck(id.clone()));
        }
    }
    Ok(applicable
        .into_iter()
        .filter(|definition| requested.contains(definition.id()))
        .collect())
}

async fn run_definition(
    store: &P02Store,
    workspace_id: &WorkspaceId,
    _action: &ActionRecord,
    frozen: &FrozenAssignmentContext,
    definition: &CheckDefinition,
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
            run_process_check(spec, definition).await
        }
    }
}

fn process_spec(
    provider: &CheckProvider,
    working_directory: &WorkingDirectory,
    root: &Path,
    base_commit: &str,
) -> Result<ProcessSpec, VerificationError> {
    let cwd = working_directory.resolve(root);
    let (name, executable, arguments) = match provider {
        CheckProvider::Cargo {
            operation,
            target,
            profile,
            offline,
            locked,
            deny_warnings,
            forbid_unsafe,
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
            if *forbid_unsafe || *deny_warnings {
                arguments.push("--".into());
                if *forbid_unsafe {
                    arguments.extend(["-F".into(), "unsafe-code".into()]);
                }
                if *deny_warnings {
                    arguments.extend(["-D".into(), "warnings".into()]);
                }
            }
            ("cargo", PathBuf::from("cargo"), arguments)
        }
        CheckProvider::Rustfmt { edition, check } => {
            let mut arguments = vec!["fmt".into(), "--all".into(), "--".into()];
            if *check {
                arguments.push("--check".into());
            }
            arguments.extend(["--edition".into(), rust_edition(*edition).into()]);
            ("rustfmt", PathBuf::from("cargo"), arguments)
        }
        CheckProvider::RepositoryTask {
            executable,
            arguments,
        } => (
            "repository_task",
            root.join(executable.as_str()),
            arguments.clone(),
        ),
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

const fn rust_edition(edition: RustEdition) -> &'static str {
    match edition {
        RustEdition::Rust2021 => "2021",
        RustEdition::Rust2024 => "2024",
    }
}

async fn run_generated_plans(
    store: &P02Store,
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
        definition, class, None, false, false, stdout, stderr, invocation,
    ))
}

async fn run_process_check(
    spec: ProcessSpec,
    definition: &CheckDefinition,
) -> Result<CheckResult, VerificationError> {
    let timeout = Duration::from_millis(definition.timeout_ms());
    let limit = usize::try_from(definition.output_limit_bytes())
        .map_err(|_| VerificationError::Internal("output bound overflow".into()))?;
    let definition = definition.clone();
    tokio::task::spawn_blocking(move || run_process_blocking(&spec, &definition, timeout, limit))
        .await
        .map_err(VerificationError::Join)
}

fn run_process_blocking(
    spec: &ProcessSpec,
    definition: &CheckDefinition,
    timeout: Duration,
    limit: usize,
) -> CheckResult {
    let invocation = spec.invocation();
    if !spec.working_directory.is_dir() {
        return check_result(
            definition,
            CheckResultClass::InvalidWorkingDirectory,
            None,
            false,
            false,
            String::new(),
            "working directory is not a directory".into(),
            invocation,
        );
    }
    let mut child = match Command::new(&spec.executable)
        .args(&spec.arguments)
        .current_dir(&spec.working_directory)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(error) => {
            return check_result(
                definition,
                CheckResultClass::SpawnFailed,
                None,
                false,
                false,
                String::new(),
                error.to_string(),
                invocation,
            );
        }
    };
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let stdout_reader = std::thread::spawn(move || read_bounded(stdout, limit));
    let stderr_reader = std::thread::spawn(move || read_bounded(stderr, limit));
    let started = Instant::now();
    let (status, timed_out) = loop {
        match child.try_wait() {
            Ok(Some(status)) => break (Some(status), false),
            Ok(None) if started.elapsed() < timeout => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Ok(None) => {
                let _ = child.kill();
                break (child.wait().ok(), true);
            }
            Err(_) => break (None, false),
        }
    };
    let (stdout, stdout_truncated) = stdout_reader
        .join()
        .unwrap_or_else(|_| (b"stdout reader failed".to_vec(), true));
    let (stderr, stderr_truncated) = stderr_reader
        .join()
        .unwrap_or_else(|_| (b"stderr reader failed".to_vec(), true));
    let class = if timed_out {
        CheckResultClass::TimedOut
    } else if status
        .as_ref()
        .is_some_and(std::process::ExitStatus::success)
    {
        CheckResultClass::Passed
    } else {
        CheckResultClass::Failed
    };
    check_result(
        definition,
        class,
        status.and_then(|status| status.code()),
        timed_out,
        stdout_truncated || stderr_truncated,
        String::from_utf8_lossy(&stdout).into_owned(),
        String::from_utf8_lossy(&stderr).into_owned(),
        invocation,
    )
}

fn read_bounded<R: Read>(reader: Option<R>, limit: usize) -> (Vec<u8>, bool) {
    let Some(reader) = reader else {
        return (Vec::new(), false);
    };
    let take_limit = u64::try_from(limit).unwrap_or(u64::MAX).saturating_add(1);
    let mut bytes = Vec::with_capacity(limit.min(64 * 1024));
    let _ = reader.take(take_limit).read_to_end(&mut bytes);
    let truncated = bytes.len() > limit;
    bytes.truncate(limit);
    (bytes, truncated)
}

#[expect(
    clippy::too_many_arguments,
    reason = "one complete bounded check result is normalized at this boundary"
)]
fn check_result(
    definition: &CheckDefinition,
    class: CheckResultClass,
    exit_code: Option<i32>,
    timed_out: bool,
    output_truncated: bool,
    stdout: String,
    stderr: String,
    command: ProcessInvocation,
) -> CheckResult {
    CheckResult {
        id: definition.id().to_owned(),
        disposition: match definition.disposition() {
            CheckDisposition::Required => CheckDispositionInput::Required,
            CheckDisposition::Advisory => CheckDispositionInput::Advisory,
        },
        class,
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
    use super::*;

    fn definition() -> CheckDefinition {
        super::super::check_policy::CheckPolicy::parse(include_bytes!(
            "../../.surgeist/checks.json"
        ))
        .expect("repository policy")
        .checks()
        .first()
        .expect("format definition")
        .clone()
    }

    #[test]
    fn process_capture_is_bounded_and_timeout_kills_the_child() {
        let cwd = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let noisy = run_process_blocking(
            &ProcessSpec {
                provider: "test",
                executable: PathBuf::from("yes"),
                arguments: Vec::new(),
                working_directory: cwd.clone(),
            },
            &definition(),
            Duration::from_secs(2),
            256,
        );
        assert!(noisy.output_truncated);
        assert!(noisy.stdout.len() <= 256);

        let timed = run_process_blocking(
            &ProcessSpec {
                provider: "test",
                executable: PathBuf::from("sleep"),
                arguments: vec!["2".into()],
                working_directory: cwd,
            },
            &definition(),
            Duration::from_millis(100),
            256,
        );
        assert_eq!(timed.class, CheckResultClass::TimedOut);
        assert!(timed.timed_out);
    }

    #[test]
    fn process_outcomes_distinguish_spawn_and_working_directory_failures() {
        let missing_cwd = run_process_blocking(
            &ProcessSpec {
                provider: "test",
                executable: PathBuf::from("cargo"),
                arguments: vec!["--version".into()],
                working_directory: PathBuf::from("/definitely/not/a/p02/directory"),
            },
            &definition(),
            Duration::from_secs(1),
            256,
        );
        assert_eq!(missing_cwd.class, CheckResultClass::InvalidWorkingDirectory);

        let missing_program = run_process_blocking(
            &ProcessSpec {
                provider: "test",
                executable: PathBuf::from("surgeist-t04-no-such-program"),
                arguments: Vec::new(),
                working_directory: PathBuf::from(env!("CARGO_MANIFEST_DIR")),
            },
            &definition(),
            Duration::from_secs(1),
            256,
        );
        assert_eq!(missing_program.class, CheckResultClass::SpawnFailed);
    }
}
