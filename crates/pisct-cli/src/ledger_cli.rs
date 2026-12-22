//! Syntax and presentation only. Domain owners decide authority and readiness.
mod dashboard;
mod host;
mod input;
mod ledger;
mod output;
mod pagination;
mod workspace;

use clap::{Parser, Subcommand};
use pisct_host::Application;
use pisct_ledger::WorkspaceName;
use std::{ffi::OsString, io::Write, path::PathBuf, process::ExitCode};

use output::{Failure, Response, Result};

#[derive(Debug, Parser)]
#[command(
    name = "pisct",
    version,
    about = "Typed ledgers and local engineering tools",
    after_help = "Use FAMILY --help, then FAMILY COMMAND --help. Commands are noninteractive. Mutations require exact returned guards; a retry repeats the original arguments and unchanged input files. Commands do not grant work or publication authority."
)]
struct Cli {
    /// Absolute registry path; otherwise PISCT_REGISTRY or the user-data default.
    #[arg(long, global = true)]
    registry: Option<PathBuf>,
    /// Explicit logical workspace. Never inferred from the current directory.
    #[arg(long, global = true, value_parser = parse_workspace)]
    workspace: Option<WorkspaceName>,
    /// Emit typed JSON instead of concise text.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Family,
}

#[derive(Debug, Subcommand)]
enum Family {
    /// Count source lines or compare Git revisions without accessing ledger storage.
    Loc(crate::loc::Command),
    /// Validate Markdown without accessing ledger storage.
    #[command(subcommand)]
    Markdown(MarkdownCommand),
    /// Register workspaces and organize them into optional project groups.
    #[command(
        subcommand,
        after_help = "Organization: Project -> Workspace -> Ledger. Projects are optional groups of registered workspaces, derived from membership; no separate project creation is needed. Workspace names remain globally unique. Use workspace list to discover membership and the registry guard, workspace show to inspect one workspace, and workspace set-project --help to assign or clear its group."
    )]
    Workspace(workspace::Command),
    /// Create or atomically update typed workspace ledgers.
    #[command(subcommand)]
    Ledger(ledger::Command),
    /// Open the native read-only dashboard.
    Dashboard(dashboard::Command),
    /// Inspect local host signals without opening ledger storage.
    #[command(subcommand)]
    Host(host::Command),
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
    /// Install/remove the executable or update the complete plugin; use self --help.
    #[command(name = "self", disable_help_flag = true)]
    Install {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        arguments: Vec<OsString>,
    },
}

#[derive(Debug, Subcommand)]
enum MarkdownCommand {
    /// Check UTF-8 text, fenced blocks, reference labels, and local links.
    #[command(
        after_help = "Reads a regular UTF-8 file up to 4 MiB, or each .md file below a folder, without rewriting it or accessing ledger storage. A folder run skips folders whose names start with '.', does not follow symbolic links, and reads at most 10000 files. A run reads at most 64 MiB, the .md link targets read for anchors included; past a limit it reports validation_incomplete, and a checked file over 4 MiB reports file_too_large. LF line breaks are allowed; other control characters are rejected. Full and collapsed reference labels must have definitions; shortcut prose is ignored. Local targets of inline links and inline images, and of the first definition of each reference label, must exist with the exact case, and a #anchor on a .md target or on the file itself must match the GitHub slug of a Markdown heading. Raw HTML, headings that hold an image or a footnote reference, headings in a footnote, each [^ outside code and not escaped and each link label that starts with ^, unless it starts a defined footnote whose label holds only ASCII letters, digits, - and _, a byte order mark, and front matter outside the exact --- form are rejected; autolinks, escaped text, and code are not raw HTML. Links and images with a URL scheme or a leading '/' are not checked. Valid front matter is checked only for UTF-8 text and control characters; the other checks start after it. No other formatting style or remote URL checks.\nExit codes: 0 valid, 3 rejected/incomplete, 2 invalid invocation, 1 file/output failure. JSON validation reports go to stdout; text diagnostics go to stderr. Validation does not establish engineering completeness or guarantee an encoded ledger row fits storage limits."
    )]
    Validate {
        /// A Markdown file, or a folder whose .md files are checked.
        #[arg(long, visible_alias = "file")]
        path: PathBuf,
        /// Folder from which relative link paths resolve; otherwise each file's own folder.
        #[arg(long)]
        base: Option<PathBuf>,
    },
}

impl Family {
    /// Output failures cannot make a read-only invocation's outcome uncertain.
    /// This classifies CLI side effects only; owners still decide every transition.
    fn may_change_authority_or_files(&self) -> bool {
        !matches!(
            self,
            Self::Dashboard(_)
                | Self::Loc(_)
                | Self::Markdown(_)
                | Self::Host(_)
                | Self::Workspace(workspace::Command::List | workspace::Command::Show)
                | Self::Ledger(
                    ledger::Command::Status { .. }
                        | ledger::Command::Definition { .. }
                        | ledger::Command::Table { .. }
                        | ledger::Command::Row { .. }
                        | ledger::Command::Purge(ledger::Purge::Preview { .. }),
                )
        )
    }
}

fn parse_workspace(value: &str) -> std::result::Result<WorkspaceName, String> {
    WorkspaceName::new(value).map_err(|error| error.to_string())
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
    if matches!(&cli.command, Family::Dashboard(command) if command.foreground) && cli.json {
        return report(
            Failure::input("the argument '--foreground' cannot be used with '--json'"),
            true,
        );
    }
    match &cli.command {
        Family::Loc(command) => return crate::loc::execute(command, cli.json),
        Family::Markdown(MarkdownCommand::Validate { path, base }) => {
            return crate::markdown::execute(path, base.as_deref(), cli.json);
        }
        Family::Run { arguments } => return pisct_process::run_cli(arguments.clone()),
        Family::Commit { arguments } => {
            return crate::commit::execute(arguments.clone().into_iter());
        }
        Family::Install { arguments } => {
            let mut arguments = arguments.clone();
            if cli.json
                && arguments.first().is_some_and(|argument| {
                    argument == "update" || argument == "install" || argument == "package"
                })
                && !arguments.iter().any(|argument| argument == "--json")
            {
                arguments.push("--json".into());
            }
            return crate::self_command(arguments.into_iter());
        }
        Family::Dashboard(command) if command.foreground => {
            return match dashboard::foreground(cli.registry.as_deref()) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => report(error, false),
            };
        }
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
        Ok(response) => match output::write(&response, cli.json, || {
            pagination::next_command(&cli, &response)
        }) {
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

pub(super) fn private_dashboard(arguments: Vec<OsString>) -> ExitCode {
    dashboard::private_child(arguments)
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
    if let Family::Host(command) = &cli.command {
        return Ok(Response::Host(host::execute(command)));
    }
    if let Family::Dashboard(_) = &cli.command {
        return dashboard::execute(cli.registry.as_deref()).await;
    }
    let application = Application::from_environment(cli.registry.as_deref())?;
    let mut input = input::Inputs::default();
    let response = match &cli.command {
        Family::Workspace(command) => {
            workspace::execute(&application, command, cli.workspace.as_ref()).await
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
        Family::Run { .. }
        | Family::Loc(_)
        | Family::Markdown(_)
        | Family::Commit { .. }
        | Family::Install { .. }
        | Family::Host(_)
        | Family::Dashboard(_) => unreachable!("handled without storage"),
    }?;
    Ok(response)
}
