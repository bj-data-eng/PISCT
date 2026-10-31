//! Compact CLI continuations; domain cursors retain their existing shape.
use super::{Cli, Family, ledger, output::Response};
use pisct_ledger::*;
use std::{io, str::FromStr};

#[derive(Clone, Copy, Debug)]
pub(super) struct After {
    revision: WorkspaceRevision,
    position: u16,
}

impl FromStr for After {
    type Err = &'static str;

    fn from_str(value: &str) -> std::result::Result<Self, Self::Err> {
        let invalid =
            "expected REVISION:POSITION with positive decimal numbers (position 1..=65535)";
        let (revision, position) = value.split_once(':').ok_or(invalid)?;
        let revision = revision.parse::<u64>().map_err(|_| invalid)?;
        let position = position.parse::<u16>().map_err(|_| invalid)?;
        if revision == 0 || position == 0 || format!("{revision}:{position}") != value {
            return Err(invalid);
        }
        Ok(Self {
            revision: WorkspaceRevision::new(revision),
            position,
        })
    }
}

impl After {
    pub(super) fn table(self, ledger: &LedgerRevisionPath) -> Result<LedgerTableCursor> {
        LedgerTableCursor::new(
            WorkspaceGuard::new(ledger.path().workspace().clone(), self.revision),
            ledger.clone(),
            DefectCode::new(self.position).expect("positive parsed position"),
        )
    }

    pub(super) fn directory(self, workspace: &WorkspaceName) -> LedgerDirectoryCursor {
        LedgerDirectoryCursor::new(
            WorkspaceGuard::new(workspace.clone(), self.revision),
            LedgerCode::new(self.position).expect("positive parsed position"),
        )
    }
}

pub(super) fn next_command(cli: &Cli, response: &Response) -> io::Result<Option<String>> {
    let (limit, token, selection) = match (&cli.command, response) {
        (
            Family::Ledger(ledger::Command::Table { limit, .. }),
            Response::LedgerNavigation(NavigationResult::Table(page)),
        ) => {
            let Some(cursor) = page.next() else {
                return Ok(None);
            };
            (
                *limit,
                format!(
                    "{}:{}",
                    cursor.guard().revision().get(),
                    cursor.after().get()
                ),
                None,
            )
        }
        (
            Family::Ledger(ledger::Command::Table { limit, .. }),
            Response::LedgerSelection(ledger::selection::SelectionResponse::TableSelection(page)),
        ) => {
            let Some(cursor) = page.next_table() else {
                return Ok(None);
            };
            (
                *limit,
                format!(
                    "{}:{}",
                    cursor.guard().revision().get(),
                    cursor.after().get()
                ),
                Some(page),
            )
        }
        (
            Family::Ledger(ledger::Command::Status { limit, .. }),
            Response::LedgerNavigation(NavigationResult::Directory(page)),
        ) => {
            let Some(cursor) = page.next() else {
                return Ok(None);
            };
            (
                *limit,
                format!(
                    "{}:{}",
                    cursor.guard().revision().get(),
                    cursor.after().get()
                ),
                None,
            )
        }
        _ => return Ok(None),
    };
    let mut command = String::from("pisct");
    if let Some(registry) = &cli.registry {
        let registry = registry.to_str().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "cannot print a pagination command for a non-UTF-8 registry path",
            )
        })?;
        command.push_str(" --registry ");
        command.push_str(&quote(registry));
    }
    if cli.json {
        command.push_str(" --json");
    }
    command.push_str(" --workspace ");
    command.push_str(&quote(
        cli.workspace
            .as_ref()
            .expect("ledger read requires workspace")
            .as_str(),
    ));
    match &cli.command {
        Family::Ledger(ledger::Command::Table { ledger, .. }) => {
            command.push_str(" ledger table ");
            command.push_str(&quote(ledger));
        }
        _ => command.push_str(" ledger status"),
    }
    command.push_str(&format!(" --limit {limit} --after '{}'", token));
    if let Some(page) = selection {
        for filter in page.filters() {
            let value = match filter.value() {
                CellValue::Text(value) => value.clone(),
                CellValue::Choice(value) => value.to_string(),
                CellValue::Reference(value) => value.to_string(),
                CellValue::Integer(value) => value.to_string(),
                CellValue::Boolean(value) => value.to_string(),
            };
            command.push_str(" --filter ");
            command.push_str(&quote(&format!("{}={value}", filter.key())));
        }
        command.push_str(" --columns ");
        command.push_str(&quote(
            &page
                .columns()
                .iter()
                .map(|column| column.key().as_str())
                .collect::<Vec<_>>()
                .join(","),
        ));
    }
    Ok(Some(command))
}

// PowerShell 7.3+ on Windows; POSIX shells (including zsh) elsewhere.
// Never interpolate filter values as code.
fn quote(value: &str) -> String {
    if !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_./-".contains(&byte))
    {
        value.to_owned()
    } else {
        #[cfg(windows)]
        {
            let mut quoted = String::from("'");
            for character in value.chars() {
                quoted.push(character);
                // PowerShell also recognizes these smart apostrophes as
                // delimiters. Doubling retains the original character.
                if matches!(character, '\'' | '‘' | '’' | '‚' | '‛') {
                    quoted.push(character);
                }
            }
            quoted.push('\'');
            quoted
        }
        #[cfg(not(windows))]
        {
            format!("'{}'", value.replace('\'', "'\"'\"'"))
        }
    }
}
