use serde::Serialize;
use std::io::Write;

mod text;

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
                " Inspect the current ledger before changing the request.",
            ),
            ErrorKind::InvalidInput | ErrorKind::InvalidConfiguration => {
                ("invalid_input", 2, false, "")
            }
            ErrorKind::Stale => (
                "stale_authority",
                3,
                false,
                " Reread the exact ledger status; never replace a guard silently.",
            ),
            ErrorKind::Conflict | ErrorKind::Ledger => (
                "domain_rejection",
                3,
                false,
                " Inspect the relevant ledger status or purge preview before choosing a new request.",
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

impl From<pisct_ledger::LedgerError> for Failure {
    fn from(error: pisct_ledger::LedgerError) -> Self {
        Self::input(error.to_string())
    }
}

#[derive(Serialize)]
#[serde(untagged)]
pub(super) enum Response {
    Host(super::host::Report),
    Registry(pisct_host::RegistryDirectory),
    Workspace(pisct_host::RegisteredWorkspace),
    LedgerNavigation(pisct_ledger::NavigationResult),
    LedgerSelection(super::ledger::selection::SelectionResponse),
    LedgerMutation(pisct_ledger::CommandResult),
    LedgerPurgePreview(pisct_ledger::PurgePreview),
    Message { message: String },
}

pub(super) fn write(
    response: &Response,
    json: bool,
    next: impl FnOnce() -> std::io::Result<Option<String>>,
) -> std::io::Result<()> {
    let mut output = std::io::stdout().lock();
    let next = next()?;
    write_to(response, json, next.as_deref(), &mut output)
}

fn write_to(
    response: &Response,
    json: bool,
    next: Option<&str>,
    mut output: &mut impl Write,
) -> std::io::Result<()> {
    if json {
        if matches!(
            response,
            Response::LedgerNavigation(
                pisct_ledger::NavigationResult::Directory(_)
                    | pisct_ledger::NavigationResult::Table(_)
            ) | Response::LedgerSelection(_)
        ) {
            let mut value = serde_json::to_value(response)?;
            let fields = value["value"]
                .as_object_mut()
                .expect("ledger page serializes as an object");
            fields.remove("next");
            fields.insert("next_command".to_owned(), serde_json::to_value(next)?);
            serde_json::to_writer(&mut output, &value)?;
        } else {
            serde_json::to_writer(&mut output, response)?;
        }
        writeln!(output)?;
    } else {
        match response {
            Response::Host(report) => report.write_text(&mut output)?,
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
                        "{}  {}{}",
                        workspace.name(),
                        workspace.database().display(),
                        project_annotation(workspace)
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
                "{}  {}{}",
                workspace.name(),
                workspace.database().display(),
                project_annotation(workspace)
            )?,
            Response::Message { message } => writeln!(output, "{message}")?,
            Response::LedgerNavigation(value) => text::navigation(&mut output, value)?,
            Response::LedgerSelection(value) => text::selection(&mut output, value)?,
            Response::LedgerMutation(value) => text::mutation(&mut output, value)?,
            Response::LedgerPurgePreview(value) => text::purge_preview(&mut output, value)?,
        }
    }
    if !json && let Some(command) = next {
        writeln!(output, "Next: {command}")?;
    }
    output.flush()
}

#[cfg(test)]
mod tests;

fn project_annotation(workspace: &pisct_host::RegisteredWorkspace) -> String {
    workspace
        .project()
        .map_or_else(String::new, |project| format!(" [project: {project}]"))
}
