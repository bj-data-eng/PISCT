use super::{
    input::Inputs,
    output::{Failure, Response, Result},
    read::complete,
};
use clap::Subcommand;
use pisct_core::WorkspaceName;
use pisct_host::Application;
use pisct_ledger::*;
use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Subcommand)]
pub(super) enum Command {
    /// Create a typed ledger using an ordered JSON column array.
    #[command(
        after_help = "Example: pisct --workspace demo ledger create --revision 0 --title Defects --schema columns.json\nColumns: [{\"key\":\"title\",\"label\":\"Title\",\"column_type\":{\"kind\":\"text\"},\"required\":true}]\nColumn types: {\"kind\":\"text\"}, {\"kind\":\"integer\"}, {\"kind\":\"boolean\"}, {\"kind\":\"reference\"}, or {\"kind\":\"choice\",\"options\":[\"open\",\"closed\"]}. Column order is presentation order; keys/options are unique. Reference values are opaque validated text, not automatic cross-domain lookups. Obtain --revision from ledger status; zero means no ledger workspace mutations yet."
    )]
    Create {
        #[arg(long)]
        revision: u64,
        #[arg(long)]
        title: String,
        #[arg(long)]
        schema: PathBuf,
    },
    /// Read a ledger's owner-produced progress, or the workspace ledger directory.
    #[command(
        after_help = "Example: pisct --workspace demo ledger status L01\nOmit L01 for the ledger directory and current workspace ledger guard. --continuation reads the exact returned cursor JSON. Counts come from the ledger owner; related: read ledger, read table, read row."
    )]
    Status {
        ledger: Option<String>,
        #[arg(long, default_value_t = 32)]
        limit: u16,
        #[arg(long)]
        continuation: Option<PathBuf>,
    },
    /// Apply a complete atomic batch. Row replacements name their exact L/D/V address.
    #[command(
        after_help = "Batch: {\"definition\":null,\"mutations\":[{\"op\":\"create\",\"row\":[{\"key\":\"title\",\"value\":{\"kind\":\"text\",\"value\":\"Fix parser\"}}]}]}\nReplace: {\"op\":\"replace\",\"address\":\"L01/D01/V01\",\"row\":[...]}\nExample: pisct --workspace demo ledger apply-batch L01/V01 --revision 1 --batch batch.json\nTo change schema/title atomically, definition is {\"title\":\"Defects\",\"schema\":[COLUMN,...]}; see ledger create --help for COLUMN. Cells are key-sorted and unique. Cell value kinds match columns: text/reference/choice use a string value, integer an integer, boolean true/false. Required columns must be present. The complete resulting table must satisfy the proposed schema. '-' reads stdin once. Related: ledger status, read ledger, read table."
    )]
    ApplyBatch {
        ledger: String,
        #[arg(long)]
        revision: u64,
        #[arg(long)]
        batch: PathBuf,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Batch {
    definition: Option<LedgerDefinition>,
    mutations: Vec<RowEdit>,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum RowEdit {
    Create { row: DefectRow },
    Replace { address: String, row: DefectRow },
}

pub(super) fn name(workspace: &WorkspaceName) -> Result<pisct_ledger::WorkspaceName> {
    Ok(pisct_ledger::WorkspaceName::new(workspace.as_str())?)
}

pub(super) fn path(workspace: &WorkspaceName, address: &str) -> Result<LedgerPath> {
    Ok(LedgerPath::new(
        name(workspace)?,
        address.parse().map_err(Failure::input)?,
    ))
}

fn version(value: &str) -> Result<LogicalRevision> {
    let number = value
        .strip_prefix('V')
        .and_then(|value| value.parse::<u64>().ok())
        .and_then(LogicalRevision::new)
        .ok_or_else(|| Failure::input("expected canonical Vnn revision"))?;
    if format!("V{:02}", number.get()) != value {
        return Err(Failure::input("expected canonical Vnn revision"));
    }
    Ok(number)
}

fn split_version(address: &str) -> Result<(&str, Option<LogicalRevision>)> {
    match address.rsplit_once('/') {
        Some((path, suffix)) if suffix.starts_with('V') => Ok((path, Some(version(suffix)?))),
        _ => Ok((address, None)),
    }
}

pub(super) fn defect(
    workspace: &WorkspaceName,
    address: &str,
) -> Result<(DefectPath, Option<LogicalRevision>)> {
    let (address, revision) = split_version(address)?;
    let (ledger, defect) = address
        .split_once('/')
        .ok_or_else(|| Failure::input("expected Lnn/Dnn or Lnn/Dnn/Vnn"))?;
    Ok((
        DefectPath::new(
            path(workspace, ledger)?,
            defect.parse().map_err(Failure::input)?,
        ),
        revision,
    ))
}

pub(super) async fn navigate(
    application: &Application,
    workspace: &WorkspaceName,
    query: NavigationQuery,
) -> Result<Response> {
    let read = application.read_workspace(workspace).await?;
    let result = read
        .navigate_ledger(query)
        .map(Response::LedgerNavigation)
        .map_err(Failure::from);
    let cleanup = read.shutdown().await.map_err(Failure::from);
    complete(result, cleanup)
}

pub(super) async fn definition(
    application: &Application,
    workspace: &WorkspaceName,
    address: &str,
) -> Result<Response> {
    let (address, revision) = split_version(address)?;
    navigate(
        application,
        workspace,
        NavigationQuery::Definition(LedgerQuery::new(path(workspace, address)?, revision)),
    )
    .await
}

pub(super) async fn row(
    application: &Application,
    workspace: &WorkspaceName,
    address: &str,
) -> Result<Response> {
    let (path, revision) = defect(workspace, address)?;
    navigate(
        application,
        workspace,
        NavigationQuery::Defect(DefectQuery::new(path, revision)),
    )
    .await
}

pub(super) async fn table(
    application: &Application,
    workspace: &WorkspaceName,
    address: &str,
    limit: u16,
    continuation: Option<&Path>,
    input: &mut Inputs,
) -> Result<Response> {
    let cursor = continuation.map(|path| input.json(path)).transpose()?;
    let query = LedgerTableQuery::new(
        path(workspace, address)?,
        cursor,
        NavigationPageSize::new(limit)
            .ok_or_else(|| Failure::input("page size must be 1..=128"))?,
    )?;
    navigate(application, workspace, NavigationQuery::Table(query)).await
}

pub(super) async fn execute(
    application: &Application,
    workspace: &WorkspaceName,
    command: &Command,
    input: &mut Inputs,
) -> Result<Response> {
    let command = match command {
        Command::Create {
            revision,
            title,
            schema,
        } => pisct_ledger::Command::CreateLedger(CreateLedger::new(
            WorkspaceGuard::new(name(workspace)?, WorkspaceRevision::new(*revision)),
            LedgerDefinition::new(LedgerTitle::new(title.clone())?, input.json(schema)?),
        )),
        Command::Status {
            ledger,
            limit,
            continuation,
        } => {
            if let Some(ledger) = ledger {
                if continuation.is_some() {
                    return Err(Failure::input(
                        "ledger status has no continuation; use 'read table' for rows",
                    ));
                }
                return navigate(
                    application,
                    workspace,
                    NavigationQuery::Status(path(workspace, ledger)?),
                )
                .await;
            }
            let cursor = continuation
                .as_ref()
                .map(|path| input.json(path))
                .transpose()?;
            return navigate(
                application,
                workspace,
                NavigationQuery::Directory(LedgerDirectoryQuery::new(
                    name(workspace)?,
                    cursor,
                    NavigationPageSize::new(*limit)
                        .ok_or_else(|| Failure::input("page size must be 1..=128"))?,
                )?),
            )
            .await;
        }
        Command::ApplyBatch {
            ledger,
            revision,
            batch,
        } => {
            let (address, selected) = split_version(ledger)?;
            let selected = selected
                .ok_or_else(|| Failure::input("batch requires exact Lnn/Vnn schema revision"))?;
            let ledger = LedgerRevisionPath::new(path(workspace, address)?, selected);
            let batch: Batch = input.json(batch)?;
            let mutations = batch
                .mutations
                .into_iter()
                .map(|mutation| match mutation {
                    RowEdit::Create { row } => Ok(DefectMutation::Create { row }),
                    RowEdit::Replace { address, row } => {
                        let (target, revision) = defect(workspace, &address)?;
                        if target.ledger() != ledger.path() {
                            return Err(Failure::input(
                                "row replacement belongs to another ledger",
                            ));
                        }
                        Ok(DefectMutation::Replace {
                            target: DefectRevisionPath::new(
                                target,
                                revision.ok_or_else(|| {
                                    Failure::input("row replacement requires exact L/D/V revision")
                                })?,
                            ),
                            row,
                        })
                    }
                })
                .collect::<Result<Vec<_>>>()?;
            pisct_ledger::Command::ApplyLedgerBatch(ApplyLedgerBatch::new(
                WorkspaceGuard::new(name(workspace)?, WorkspaceRevision::new(*revision)),
                ledger,
                batch.definition,
                mutations,
            )?)
        }
    };
    Ok(Response::LedgerMutation(
        application.command_ledger(workspace, command).await?,
    ))
}
