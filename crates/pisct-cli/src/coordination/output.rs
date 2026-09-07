use pisct_core::{CommandResult, NavigationResult, ProjectEpoch, RoleAttemptPath, WorkspaceName};
use serde::Serialize;
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Serialize)]
#[serde(untagged)]
enum CommandArgument {
    Text(String),
    Path(PathBuf),
}

fn text_arguments(commands: Vec<Vec<String>>) -> Vec<Vec<CommandArgument>> {
    commands
        .into_iter()
        .map(|command| command.into_iter().map(CommandArgument::Text).collect())
        .collect()
}

#[derive(Serialize)]
pub(super) struct MutationResponse {
    #[serde(flatten, serialize_with = "compact_mutation")]
    result: CommandResult,
    /// Copy-ready argument vectors; presentation never grants or refreshes authority.
    commands: Vec<Vec<CommandArgument>>,
}

fn compact_mutation<S: serde::Serializer>(
    result: &CommandResult,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    #[derive(Serialize)]
    #[serde(tag = "result", content = "value", rename_all = "snake_case")]
    enum Compact<'a> {
        CandidatePublished {
            epoch: ProjectEpoch,
            candidate: pisct_core::CandidateReference,
        },
        RoleCheckedOut {
            epoch: ProjectEpoch,
            attempt: RoleAttemptPath,
            action: pisct_core::ActionKind,
            target: pisct_core::ActionTarget,
            profile: &'a pisct_core::RoleProfile,
        },
        RoleSubmitted {
            epoch: ProjectEpoch,
            attempt: RoleAttemptPath,
            disposition: Disposition,
        },
        LifecycleBasisEstablished {
            epoch: ProjectEpoch,
        },
    }
    #[derive(Serialize)]
    #[serde(tag = "kind", content = "value", rename_all = "snake_case")]
    enum Disposition {
        Implementation(pisct_core::ImplementationStatus),
        Review(pisct_core::ReviewVerdict),
        ArchitecturalReview(pisct_core::ArchitecturalReviewVerdict),
        Adjudication(pisct_core::AdjudicationVerdict),
        Returned(pisct_core::ReturnReason),
    }
    match result {
        CommandResult::CandidatePublished(value) => Compact::CandidatePublished {
            epoch: value.epoch(),
            candidate: value.candidate(),
        }
        .serialize(serializer),
        CommandResult::RoleCheckedOut(value) => Compact::RoleCheckedOut {
            epoch: value.epoch(),
            attempt: value.assignment().attempt(),
            action: value.assignment().action(),
            target: value.assignment().target(),
            profile: value.assignment().profile(),
        }
        .serialize(serializer),
        CommandResult::RoleSubmitted(value) => {
            let disposition = match value.submission() {
                pisct_core::RoleSubmission::Implementation(value) => {
                    Disposition::Implementation(value.status())
                }
                pisct_core::RoleSubmission::Review(value) => Disposition::Review(value.verdict()),
                pisct_core::RoleSubmission::ArchitecturalReview(value) => {
                    Disposition::ArchitecturalReview(value.verdict())
                }
                pisct_core::RoleSubmission::Adjudication(value) => {
                    Disposition::Adjudication(value.verdict())
                }
                pisct_core::RoleSubmission::Returned(value) => {
                    Disposition::Returned(value.reason())
                }
            };
            Compact::RoleSubmitted {
                epoch: value.epoch(),
                attempt: value.submission().attempt(),
                disposition,
            }
            .serialize(serializer)
        }
        CommandResult::LifecycleBasisEstablished(value) => Compact::LifecycleBasisEstablished {
            epoch: value.epoch(),
        }
        .serialize(serializer),
        _ => result.serialize(serializer),
    }
}

#[derive(Serialize)]
pub(super) struct NavigationResponse {
    #[serde(flatten)]
    result: NavigationResult,
    commands: Vec<Vec<CommandArgument>>,
    /// Presentation names resolved by the application's one guidance registry.
    guidance: Vec<Guidance>,
}

#[derive(Serialize)]
struct Guidance {
    id: pisct_core::GuidanceId,
    skill: Option<&'static str>,
}

fn prefix(workspace: &WorkspaceName) -> Vec<String> {
    vec![
        "pisct".to_owned(),
        "--workspace".to_owned(),
        workspace.to_string(),
    ]
}
fn addressed(
    workspace: &WorkspaceName,
    family: &str,
    operation: &str,
    address: impl ToString,
) -> Vec<String> {
    let mut command = prefix(workspace);
    command.extend([family.to_owned(), operation.to_owned(), address.to_string()]);
    command
}

fn target_arguments(target: pisct_core::ActionTarget) -> Vec<String> {
    match target {
        pisct_core::ActionTarget::Revision(value) => {
            vec!["--target".to_owned(), value.to_string()]
        }
        pisct_core::ActionTarget::Candidate(value) => {
            vec!["--candidate".to_owned(), value.revision().get().to_string()]
        }
        pisct_core::ActionTarget::Finding(value) => vec![
            "--finding-review".to_owned(),
            value.review().to_string(),
            "--finding-number".to_owned(),
            value.number().get().to_string(),
        ],
    }
}

impl Response {
    /// Retain the resolved application selection without refreshing any domain guard.
    pub(super) fn with_registry(mut self, registry: &Path) -> Self {
        let commands = match &mut self {
            Self::CoreMutation(value) => &mut value.commands,
            Self::CoreNavigation(value) => &mut value.commands,
            _ => return self,
        };
        for command in commands {
            command.splice(
                1..1,
                [
                    CommandArgument::Text("--registry".to_owned()),
                    CommandArgument::Path(registry.to_owned()),
                ],
            );
        }
        self
    }

    pub(super) fn mutation(workspace: &WorkspaceName, result: CommandResult) -> Self {
        let commands = match &result {
            CommandResult::CandidatePublished(value) => vec![addressed(
                workspace,
                "read",
                "candidate",
                value.candidate().project(),
            )],
            CommandResult::RoleCheckedOut(value) => vec![addressed(
                workspace,
                "read",
                "role",
                value.assignment().attempt(),
            )],
            CommandResult::RoleSubmitted(value) => vec![addressed(
                workspace,
                "read",
                "role",
                value.submission().attempt(),
            )],
            _ => Vec::new(),
        };
        Self::CoreMutation(MutationResponse {
            result,
            commands: text_arguments(commands),
        })
    }

    pub(super) fn navigation(result: NavigationResult) -> Self {
        let mut commands = Vec::new();
        let mut guidance = Vec::new();
        match &result {
            NavigationResult::Status(view) => {
                if let pisct_core::StatusEntries::Actions(actions) = view.entries() {
                    for offer in actions {
                        match offer.next() {
                            Some(pisct_core::ReadyAction::Checkout(request)) => {
                                let mut command = addressed(
                                    request.project().workspace(),
                                    "action",
                                    "checkout",
                                    request.project().project(),
                                );
                                command.extend([
                                    "--epoch".to_owned(),
                                    request.epoch().get().to_string(),
                                    "--action".to_owned(),
                                    request.action().canonical_name().to_owned(),
                                    "--attempt".to_owned(),
                                    request.expected_attempt().get().to_string(),
                                ]);
                                command.extend(target_arguments(request.target()));
                                commands.push(command);
                            }
                            Some(pisct_core::ReadyAction::Attestation(offer)) => {
                                let id = offer.prompt().guidance();
                                if !guidance.iter().any(|value: &Guidance| value.id == id) {
                                    guidance.push(Guidance {
                                        id,
                                        skill: pisct_host::skill_name(id),
                                    });
                                }
                                let target = target_arguments(offer.prompt().target());
                                for answer in ["yes", "no"] {
                                    let mut command = addressed(
                                        offer.project().workspace(),
                                        "action",
                                        "attest",
                                        offer.project().project(),
                                    );
                                    command.extend([
                                        "--epoch".to_owned(),
                                        offer.epoch().get().to_string(),
                                        "--action".to_owned(),
                                        offer.prompt().action().canonical_name().to_owned(),
                                        "--contract-revision".to_owned(),
                                        offer.prompt().contract_revision().get().to_string(),
                                        "--answer".to_owned(),
                                        answer.to_owned(),
                                    ]);
                                    command.extend(target.clone());
                                    commands.push(command);
                                }
                            }
                            None => {}
                        }
                    }
                }
            }
            NavigationResult::Confirmation(view) if view.is_ready() => {
                let mut command = addressed(
                    view.project().workspace(),
                    "plan",
                    "confirm-candidate",
                    view.project().project(),
                );
                command.extend([
                    "--epoch".to_owned(),
                    view.epoch().get().to_string(),
                    "--candidate".to_owned(),
                    view.candidate().revision().get().to_string(),
                ]);
                commands.push(command);
            }
            NavigationResult::Role(view) => {
                let mut command = addressed(
                    view.project().workspace(),
                    "action",
                    "return",
                    view.assignment().attempt(),
                );
                command.extend([
                    "--epoch".to_owned(),
                    view.epoch().get().to_string(),
                    "--reason".to_owned(),
                    "returned".to_owned(),
                ]);
                if !matches!(view.disposition(), pisct_core::RoleDisposition::Terminal) {
                    commands.push(command);
                }
            }
            _ => {}
        }
        Self::CoreNavigation(NavigationResponse {
            result,
            commands: text_arguments(commands),
            guidance,
        })
    }
}

pub(super) type Result<T> = std::result::Result<T, Failure>;

#[derive(Debug, Serialize)]
pub(super) struct Failure {
    pub(super) kind: &'static str,
    pub(super) message: String,
    pub(super) retryable: bool,
    #[serde(skip)]
    pub(super) exit: u8,
}

impl Failure {
    pub(super) fn input(message: impl Into<String>) -> Self {
        Self {
            kind: "invalid_input",
            message: message.into(),
            retryable: false,
            exit: 2,
        }
    }
    pub(super) fn operational(message: impl Into<String>) -> Self {
        Self {
            kind: "operational",
            message: message.into(),
            retryable: false,
            exit: 1,
        }
    }
    pub(super) fn uncertain(message: impl Into<String>) -> Self {
        Self {
            kind: "outcome_unknown",
            message: message.into(),
            retryable: true,
            exit: 5,
        }
    }
}

impl From<pisct_host::HostError> for Failure {
    fn from(error: pisct_host::HostError) -> Self {
        use pisct_host::ErrorKind;
        let (kind, exit, retryable, recovery) = match error.kind() {
            ErrorKind::InvalidInput if error.phase() == pisct_host::Phase::Invocation => (
                "domain_rejection",
                3,
                false,
                " Inspect current planning or the exact assignment before changing the request.",
            ),
            ErrorKind::InvalidInput | ErrorKind::InvalidConfiguration => {
                ("invalid_input", 2, false, "")
            }
            ErrorKind::Stale => (
                "stale_authority",
                3,
                false,
                " Reread the exact workspace/project status or role assignment; never replace a guard silently.",
            ),
            ErrorKind::Conflict | ErrorKind::Core | ErrorKind::Ledger => (
                "domain_rejection",
                3,
                false,
                " Inspect the relevant status, assignment, or preview before choosing a new request.",
            ),
            ErrorKind::Contention => (
                "contention",
                4,
                true,
                " Retry the original command with unchanged arguments and input files.",
            ),
            ErrorKind::OutcomeUnknown => (
                "outcome_unknown",
                5,
                true,
                " Retry the original command unchanged; success has not been established.",
            ),
            _ => ("operational", 1, false, ""),
        };
        Self {
            kind,
            exit,
            retryable,
            message: format!("{error}{recovery}"),
        }
    }
}

impl From<pisct_core::CoreError> for Failure {
    fn from(error: pisct_core::CoreError) -> Self {
        Self::input(error.to_string())
    }
}
impl From<pisct_core::PathError> for Failure {
    fn from(error: pisct_core::PathError) -> Self {
        Self::input(error.to_string())
    }
}
impl From<pisct_core::DocumentError> for Failure {
    fn from(error: pisct_core::DocumentError) -> Self {
        Self::input(error.to_string())
    }
}
impl From<pisct_ledger::LedgerError> for Failure {
    fn from(error: pisct_ledger::LedgerError) -> Self {
        Self::input(error.to_string())
    }
}

#[derive(Serialize)]
#[serde(untagged)]
pub(super) enum Response {
    Registry(pisct_host::RegistryDirectory),
    Workspace(pisct_host::RegisteredWorkspace),
    CoreNavigation(NavigationResponse),
    CoreRead(pisct_core::QueryResult),
    CoreMutation(MutationResponse),
    LedgerNavigation(pisct_ledger::NavigationResult),
    LedgerMutation(pisct_ledger::CommandResult),
    LedgerPurgePreview {
        preview: pisct_ledger::PurgePreview,
        owners: pisct_core::WorkspaceQuiescence,
    },
    Generation(pisct_host::GenerationResult),
    RepositoryPreview {
        preview: pisct_core::RepositoryChangePreview,
        file: std::path::PathBuf,
    },
    Message {
        message: String,
    },
}

pub(super) fn write(response: &Response, json: bool) -> std::io::Result<()> {
    let mut output = std::io::stdout().lock();
    if json {
        serde_json::to_writer(&mut output, response)?;
        writeln!(output)?;
    } else {
        match response {
            Response::Registry(directory) => {
                writeln!(
                    output,
                    "Registry revision: {}",
                    directory.revision().map_or_else(
                        || "absent".to_owned(),
                        |revision| revision.get().to_string()
                    )
                )?;
                for workspace in directory.workspaces() {
                    writeln!(
                        output,
                        "{}  {}",
                        workspace.name(),
                        workspace.database().display()
                    )?;
                }
                if directory.workspaces().is_empty() {
                    writeln!(
                        output,
                        "No registered workspaces. Use 'pisct workspace create --help'."
                    )?;
                }
            }
            Response::Workspace(workspace) => writeln!(
                output,
                "{}  {}",
                workspace.name(),
                workspace.database().display()
            )?,
            Response::Message { message } => writeln!(output, "{message}")?,
            Response::CoreMutation(value) => {
                match &value.result {
                    CommandResult::DraftCurrent(value) => writeln!(
                        output,
                        "Draft revision {}; project epoch {}.",
                        value.draft(),
                        value.epoch()
                    )?,
                    CommandResult::CandidatePublished(value) => writeln!(
                        output,
                        "Published candidate {}/V{:02}; project epoch {}. Review and explicit confirmation are still required.",
                        value.candidate().project(),
                        value.candidate().revision().get(),
                        value.epoch()
                    )?,
                    CommandResult::RoleCheckedOut(value) => writeln!(
                        output,
                        "Checked out {}; project epoch {}. Read its exact frozen assignment before work.",
                        value.assignment().attempt(),
                        value.epoch()
                    )?,
                    CommandResult::RoleSubmitted(value) => writeln!(
                        output,
                        "Recorded outcome for {}; project epoch {}.",
                        value.submission().attempt(),
                        value.epoch()
                    )?,
                    CommandResult::CandidateConfirmed(value) => writeln!(
                        output,
                        "Confirmed accepted revision {}; project epoch {}.",
                        value.accepted(),
                        value.epoch()
                    )?,
                    CommandResult::LifecycleBasisEstablished(value) => writeln!(
                        output,
                        "Established lifecycle basis; project epoch {}.",
                        value.epoch()
                    )?,
                    _ => {
                        serde_json::to_writer_pretty(&mut output, value)?;
                        writeln!(output)?;
                    }
                }
                command_lines(&mut output, &value.commands)?;
            }
            Response::CoreNavigation(value) => {
                match &value.result {
                    NavigationResult::Directory(directory) => {
                        writeln!(
                            output,
                            "Workspace {} — {} projects in this page",
                            directory.workspace(),
                            directory.projects().len()
                        )?;
                        for project in directory.projects() {
                            writeln!(
                                output,
                                "{}  epoch {}  {}",
                                project.snapshot().project().project(),
                                project.snapshot().epoch(),
                                project.title().map_or("", pisct_core::Heading::as_str)
                            )?;
                        }
                        if directory.next().is_some() {
                            writeln!(
                                output,
                                "More projects: use --json to retain the exact continuation."
                            )?;
                        }
                    }
                    NavigationResult::Status(status) => {
                        writeln!(
                            output,
                            "{} — {} (project epoch {})",
                            status.scope(),
                            status.title().map_or("", pisct_core::Heading::as_str),
                            status.snapshot().epoch()
                        )?;
                        writeln!(
                            output,
                            "Accepted: {:?}; draft: {:?}; candidate: {:?}",
                            status.snapshot().accepted(),
                            status.snapshot().draft(),
                            status.snapshot().candidate()
                        )?;
                        match status.entries() {
                            pisct_core::StatusEntries::Actions(actions) => {
                                for action in actions {
                                    write!(
                                        output,
                                        "{} {}: ",
                                        action.action().canonical_name(),
                                        action.target().revision()
                                    )?;
                                    if action.next().is_some() {
                                        writeln!(output, "ready (offer, not reservation)")?;
                                    } else {
                                        serde_json::to_writer(&mut output, action.blockers())?;
                                        writeln!(output)?;
                                    }
                                    if let Some(pisct_core::ReadyAction::Attestation(offer)) =
                                        action.next()
                                    {
                                        writeln!(output, "  {}", offer.prompt().question())?;
                                        match pisct_host::skill_name(offer.prompt().guidance()) {
                                            Some(skill) => writeln!(
                                                output,
                                                "  Guidance: ${skill}; completion is attested, not independently verified."
                                            )?,
                                            None => writeln!(
                                                output,
                                                "  Guidance mapping unavailable: do not answer until the package is repaired."
                                            )?,
                                        }
                                    }
                                }
                            }
                            pisct_core::StatusEntries::Children(children) => {
                                for child in children {
                                    writeln!(
                                        output,
                                        "{}  {}",
                                        child.path(),
                                        child.title().as_str()
                                    )?;
                                }
                            }
                            entries => {
                                serde_json::to_writer_pretty(&mut output, entries)?;
                                writeln!(output)?;
                            }
                        }
                        if let Some(preparation) = status.preparation() {
                            serde_json::to_writer_pretty(&mut output, preparation)?;
                            writeln!(output)?;
                        }
                        if status.next().is_some() {
                            writeln!(
                                output,
                                "More entries: use --json to retain the exact continuation."
                            )?;
                        }
                    }
                    _ => {
                        serde_json::to_writer_pretty(&mut output, &value.result)?;
                        writeln!(output)?;
                    }
                }
                command_lines(&mut output, &value.commands)?;
            }
            _ => {
                serde_json::to_writer_pretty(&mut output, response)?;
                writeln!(output)?;
            }
        }
    }
    output.flush()
}

fn command_lines(
    output: &mut impl Write,
    commands: &[Vec<CommandArgument>],
) -> std::io::Result<()> {
    for command in commands {
        let command = command
            .iter()
            .map(|argument| {
                let argument = match argument {
                    CommandArgument::Text(value) => value.as_str(),
                    CommandArgument::Path(value) => value.to_str().ok_or_else(|| {
                        std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            "copy-ready command path is not UTF-8",
                        )
                    })?,
                };
                if argument
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"-_/.@".contains(&byte))
                {
                    Ok(argument.to_owned())
                } else {
                    Ok(format!("'{}'", argument.replace('\'', "'\\''")))
                }
            })
            .collect::<std::io::Result<Vec<_>>>()?
            .join(" ");
        writeln!(output, "  {command}")?;
    }
    Ok(())
}
