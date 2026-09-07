//! Syntax and presentation only. Domain owners decide authority and readiness.
mod action;
mod dashboard;
mod input;
mod ledger;
mod output;
mod plan;
mod read;
mod repository;
mod workspace;

use clap::{Args, Parser, Subcommand};
use pisct_core::{ProjectEpoch, ProjectKey, ProjectPath, WorkspaceName};
use pisct_host::Application;
use std::{ffi::OsString, io::Write, path::PathBuf, process::ExitCode};

use output::{Failure, Response, Result};

#[derive(Debug, Parser)]
#[command(
    name = "pisct",
    version,
    about = "Local PISCT coordination and engineering tools",
    after_help = "Use FAMILY --help, then FAMILY COMMAND --help. Commands are noninteractive. Mutations require exact returned guards; a retry repeats the original arguments and unchanged input files. Commands do not grant work or publication authority."
)]
struct Cli {
    /// Absolute registry path; otherwise PISCT_REGISTRY or the user-data default.
    #[arg(long, global = true)]
    registry: Option<PathBuf>,
    /// Explicit logical workspace. Never inferred from the current directory.
    #[arg(long, global = true)]
    workspace: Option<WorkspaceName>,
    /// Emit typed JSON instead of concise text.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Family,
}

#[derive(Debug, Subcommand)]
enum Family {
    /// Register and discover workspace databases (no planning data in the registry).
    #[command(subcommand)]
    Workspace(workspace::Command),
    /// Read a bounded workspace directory or selected planning status collection.
    Status(read::Status),
    /// Read exact documents, assignments, evidence, ledger rows, and repositories.
    #[command(subcommand)]
    Read(read::Command),
    /// Author drafts, review then confirm candidates, and manage planning authority.
    #[command(subcommand)]
    Plan(plan::Command),
    /// Checkout, submit, return a role, or answer an exact Boolean attestation.
    #[command(subcommand)]
    Action(action::Command),
    /// Create or atomically update typed workspace ledgers.
    #[command(subcommand)]
    Ledger(ledger::Command),
    /// Preview passive repository reconciliation, then explicitly confirm it.
    #[command(subcommand)]
    Repository(repository::Command),
    /// Preview and explicitly confirm a destructive planning or ledger purge.
    #[command(subcommand)]
    Purge(repository::Purge),
    /// Launch the installed native read-only dashboard in the foreground.
    Dashboard(dashboard::Command),
    /// Run an authorized command with owned process cleanup; use run --help.
    #[command(disable_help_flag = true)]
    Run {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        arguments: Vec<OsString>,
    },
    /// Validate commit messages; use commit --help.
    #[command(disable_help_flag = true)]
    Commit {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        arguments: Vec<OsString>,
    },
    /// Install/remove the fixed CLI and dashboard pair; use self --help.
    #[command(name = "self", disable_help_flag = true)]
    Install {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        arguments: Vec<OsString>,
    },
}

impl Family {
    /// Output failures cannot make a read-only invocation's outcome uncertain.
    /// This classifies CLI side effects only; owners still decide every transition.
    fn may_change_authority_or_files(&self) -> bool {
        match self {
            Self::Status(_)
            | Self::Read(_)
            | Self::Dashboard(_)
            | Self::Workspace(workspace::Command::List | workspace::Command::Show)
            | Self::Plan(plan::Command::PreviewCandidate { .. })
            | Self::Ledger(ledger::Command::Status { .. })
            | Self::Purge(repository::Purge::Preview { .. }) => false,
            Self::Action(action::Command::Attest { answer, .. }) => answer != "no",
            _ => true,
        }
    }
}

#[derive(Debug, Args)]
struct GuardedProject {
    /// Exact project path, for example P01.
    project: ProjectPath,
    /// Observed project epoch returned by status; never automatically refreshed.
    #[arg(long)]
    epoch: u64,
}

impl GuardedProject {
    fn key(&self, workspace: &WorkspaceName) -> ProjectKey {
        ProjectKey::new(workspace.clone(), self.project)
    }
    fn epoch(&self) -> Result<ProjectEpoch> {
        Ok(ProjectEpoch::new(self.epoch)?)
    }
}

fn required_workspace(workspace: Option<&WorkspaceName>) -> Result<&WorkspaceName> {
    workspace.ok_or_else(|| {
        Failure::input("this operation requires --workspace NAME; use 'pisct workspace list'")
    })
}

pub(super) fn execute(arguments: Vec<OsString>) -> ExitCode {
    let cli = match Cli::try_parse_from(std::iter::once(OsString::from("pisct")).chain(arguments)) {
        Ok(cli) => cli,
        Err(error) => {
            let code = error.exit_code();
            if error.print().is_err() {
                return ExitCode::from(2);
            }
            return ExitCode::from(code as u8);
        }
    };
    match &cli.command {
        Family::Run { arguments } => return pisct_process::run_cli(arguments.clone()),
        Family::Commit { arguments } => {
            return crate::commit::execute(arguments.clone().into_iter());
        }
        Family::Install { arguments } => return crate::self_command(arguments.clone().into_iter()),
        _ => {}
    }
    let result = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| {
            Failure::operational(format!("cannot construct invocation runtime: {error}"))
        })
        .and_then(|runtime| runtime.block_on(invoke(&cli)));
    match result {
        Ok(response) => match output::write(&response, cli.json) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                let failure = if cli.command.may_change_authority_or_files() {
                    Failure::uncertain(format!(
                        "output failed after the operation: {error}; retry the original request unchanged"
                    ))
                } else {
                    Failure::operational(format!(
                        "cannot write read output: {error}; repeat the read after repairing output"
                    ))
                };
                report(failure, cli.json)
            }
        },
        Err(error) => report(error, cli.json),
    }
}

fn report(failure: Failure, json: bool) -> ExitCode {
    if json {
        let _ = serde_json::to_writer(std::io::stderr().lock(), &failure);
        let _ = writeln!(std::io::stderr().lock());
    } else {
        let _ = writeln!(
            std::io::stderr().lock(),
            "pisct: {}",
            failure.message.escape_default()
        );
    }
    ExitCode::from(failure.exit)
}

async fn invoke(cli: &Cli) -> Result<Response> {
    // Family parsing and help complete before environment resolution or DB access.
    if let Family::Dashboard(command) = &cli.command {
        return dashboard::execute(command, cli.registry.as_deref()).await;
    }
    let application = Application::from_environment(cli.registry.as_deref())?;
    let mut input = input::Inputs::default();
    let response = match &cli.command {
        Family::Workspace(command) => {
            workspace::execute(&application, command, cli.workspace.as_ref()).await
        }
        Family::Status(command) => {
            read::status(
                &application,
                required_workspace(cli.workspace.as_ref())?,
                command,
                &mut input,
            )
            .await
        }
        Family::Read(command) => {
            read::execute(
                &application,
                required_workspace(cli.workspace.as_ref())?,
                command,
                &mut input,
            )
            .await
        }
        Family::Plan(command) => {
            plan::execute(
                &application,
                required_workspace(cli.workspace.as_ref())?,
                command,
                &mut input,
            )
            .await
        }
        Family::Action(command) => {
            action::execute(
                &application,
                required_workspace(cli.workspace.as_ref())?,
                command,
                &mut input,
            )
            .await
        }
        Family::Ledger(command) => {
            ledger::execute(
                &application,
                required_workspace(cli.workspace.as_ref())?,
                command,
                &mut input,
            )
            .await
        }
        Family::Repository(command) => {
            repository::execute(
                &application,
                required_workspace(cli.workspace.as_ref())?,
                command,
                &mut input,
            )
            .await
        }
        Family::Purge(command) => {
            repository::purge(
                &application,
                required_workspace(cli.workspace.as_ref())?,
                command,
                &mut input,
            )
            .await
        }
        Family::Run { .. }
        | Family::Commit { .. }
        | Family::Install { .. }
        | Family::Dashboard(_) => unreachable!("handled without storage"),
    }?;
    Ok(response.with_registry(application.registry().path()))
}
