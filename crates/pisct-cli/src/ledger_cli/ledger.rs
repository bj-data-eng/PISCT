use super::pagination::After;
use super::{
    input::Inputs,
    output::{Failure, Response, Result},
};
use clap::Subcommand;
use pisct_host::Application;
use pisct_ledger::*;
use serde::Deserialize;
use std::path::PathBuf;

mod fields;
pub(super) mod selection;
mod update;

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
        after_help = "Example: pisct --workspace demo ledger status L01\nOmit L01 for the ledger directory and current workspace ledger guard. Directory pagination: run the printed Next command. --after REVISION:POSITION uses the workspace revision and last ledger number; stale continuations require a fresh read. JSON returns value.next_command with --json and the selection preserved; null means the last page. Previously saved cursor files remain accepted by --continuation. Counts come from the ledger owner; related: ledger definition, ledger table, ledger row."
    )]
    Status {
        ledger: Option<String>,
        #[arg(long, default_value_t = 32)]
        limit: u16,
        /// Read a previously saved directory cursor JSON file.
        #[arg(long, value_name = "FILE")]
        continuation: Option<PathBuf>,
        /// Continue after REVISION:POSITION from the printed next-page command.
        #[arg(
            long,
            value_name = "REVISION:POSITION",
            conflicts_with = "continuation"
        )]
        after: Option<After>,
    },
    /// Apply a complete atomic batch. Row replacements name their exact L/R/V address.
    #[command(
        after_help = "Batch: {\"definition\":null,\"mutations\":[{\"op\":\"create\",\"row\":[{\"key\":\"title\",\"value\":{\"kind\":\"text\",\"value\":\"Fix parser\"}}]}]}\nReplace: {\"op\":\"replace\",\"address\":\"L01/R01/V01\",\"row\":[...]}\nExample: pisct --workspace demo ledger apply-batch L01/V01 --revision 1 --batch batch.json\nTo change schema/title atomically, definition is {\"title\":\"Defects\",\"schema\":[COLUMN,...]}; see ledger create --help for COLUMN. Cells are key-sorted and unique. Cell value kinds match columns: text/reference/choice use a string value, integer an integer, boolean true/false. Required columns must be present. The complete resulting table must satisfy the proposed schema. '-' reads stdin once. Related: ledger status, ledger definition, ledger table."
    )]
    ApplyBatch {
        ledger: String,
        #[arg(long)]
        revision: u64,
        #[arg(long)]
        batch: PathBuf,
    },
    /// Read the current or exact Lnn/Vnn ledger definition.
    Definition { address: String },
    /// Read a page of current rows.
    #[command(
        after_help = "Text output uses single-line cell previews of at most 120 Unicode characters, including … when truncated, even for a one-row page. --json preserves complete typed values and line breaks; ledger row also returns complete values.\nPagination: run the printed Next command. --after REVISION:POSITION uses the workspace revision and last row number, with no schema revision. Repeat the filters and columns when using --after; the printed command includes them. A changed workspace requires a fresh read. JSON returns value.next_command with --json and the selection preserved; null means the last page. Previously saved cursor files remain accepted by --continuation.\nSelection: --filter state=open --columns title,state. Filters use exact typed equality: same-column filters match any value; different columns must all match. Integers are signed 64-bit; booleans are true/false; text, choices and references are case-sensitive. Missing optional cells do not match. Selection searches the ledger before applying --limit and returns selected columns, row revisions, and whole-ledger progress counts (table_selection in --json output). A previously saved selection cursor remembers the filters and columns; omit them when resuming, or repeat the same selection. Start a fresh read to change it."
    )]
    Table {
        ledger: String,
        #[arg(long, default_value_t = 32)]
        limit: u16,
        /// Read a previously saved cursor JSON file.
        #[arg(long, value_name = "FILE")]
        continuation: Option<PathBuf>,
        /// Continue after REVISION:POSITION from the printed next-page command.
        #[arg(
            long,
            value_name = "REVISION:POSITION",
            conflicts_with = "continuation"
        )]
        after: Option<After>,
        /// Match a typed column value; repeat for additional values or columns.
        #[arg(long = "filter", value_name = "KEY=VALUE")]
        filters: Vec<String>,
        /// Return these column keys in this order; row revision addresses are always retained.
        #[arg(long, value_delimiter = ',', value_name = "KEY,...")]
        columns: Vec<String>,
    },
    /// Read the current or exact Lnn/Rnn/Vnn row revision.
    Row { address: String },
    /// Change selected fields in one guarded row revision.
    #[command(
        after_help = "Example: pisct --workspace demo ledger update L01/R01/V01 --revision 3 --set state=verified --set 'evidence=Focused checks passed'\nUse the exact row revision and workspace guard from a read. Values use each column's declared type: integers are signed 64-bit; booleans are true/false; text, choices and references retain their exact spelling. Split KEY=VALUE only at the first '='; text permits LF line breaks. Repeat --set to change several fields; --unset removes an optional cell. Unmentioned fields are preserved. At least one edit is required. Duplicate, conflicting or invalid edits are rejected; stale guards are never refreshed. The result is one ordinary atomic batch_applied revision. Use apply-batch for multi-row or schema changes."
    )]
    Update {
        /// Exact Lnn/Rnn/Vnn row revision to edit.
        address: String,
        /// Workspace revision guard from the relevant read.
        #[arg(long)]
        revision: u64,
        /// Set one typed column value; repeat for additional columns.
        #[arg(long, value_name = "KEY=VALUE", required_unless_present = "unset")]
        set: Vec<String>,
        /// Remove one optional cell; repeat for additional columns.
        #[arg(long, value_name = "KEY")]
        unset: Vec<String>,
    },
    /// Preview or confirm a guarded ledger or row purge.
    #[command(subcommand)]
    Purge(Purge),
}

#[derive(Debug, Subcommand)]
pub(super) enum Purge {
    Preview {
        target: String,
    },
    Confirm {
        target: String,
        #[arg(long)]
        revision: u64,
    },
}

fn complete<T>(result: Result<T>, cleanup: Result<()>) -> Result<T> {
    match (result, cleanup) {
        (Ok(value), Ok(())) => Ok(value),
        (Err(error), _) | (Ok(_), Err(error)) => Err(error),
    }
}
fn purge_target(workspace: &WorkspaceName, target: &str) -> Result<PurgeTarget> {
    if target.contains('/') {
        let (path, revision) = defect(workspace, target)?;
        if revision.is_some() {
            return Err(Failure::input("purge target must omit the row revision"));
        }
        Ok(PurgeTarget::Defect(path))
    } else {
        Ok(PurgeTarget::Ledger(path(workspace, target)?))
    }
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
    Ok(workspace.clone())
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
        .ok_or_else(|| Failure::input("expected Lnn/Rnn or Lnn/Rnn/Vnn"))?;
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

pub(super) async fn execute(
    application: &Application,
    workspace: &WorkspaceName,
    command: &Command,
    input: &mut Inputs,
) -> Result<Response> {
    let command = match command {
        Command::Definition { address } => {
            return definition(application, workspace, address).await;
        }
        Command::Row { address } => return row(application, workspace, address).await,
        Command::Table {
            ledger,
            limit,
            continuation,
            after,
            filters,
            columns,
        } => {
            return selection::table(
                application,
                workspace,
                ledger,
                selection::PageRequest {
                    limit: *limit,
                    continuation: continuation.as_deref(),
                    after: *after,
                },
                selection::Criteria { filters, columns },
                input,
            )
            .await;
        }
        Command::Update {
            address,
            revision,
            set,
            unset,
        } => {
            return update::execute(application, workspace, address, *revision, set, unset).await;
        }
        Command::Purge(Purge::Preview { target }) => {
            let read = application.read_workspace(workspace).await?;
            let result = read.query_ledger(Query::PurgePreview(purge_target(workspace, target)?));
            let cleanup = read.shutdown().await.map_err(Failure::from);
            let result = result
                .map(|result| {
                    let QueryResult::PurgePreview(preview) = result else {
                        unreachable!()
                    };
                    Response::LedgerPurgePreview(preview)
                })
                .map_err(Failure::from);
            return complete(result, cleanup);
        }
        Command::Purge(Purge::Confirm { target, revision }) => {
            pisct_ledger::Command::Purge(PurgeLedger::new(
                WorkspaceGuard::new(workspace.clone(), WorkspaceRevision::new(*revision)),
                purge_target(workspace, target)?,
            ))
        }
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
            after,
        } => {
            if let Some(ledger) = ledger {
                if continuation.is_some() || after.is_some() {
                    return Err(Failure::input(
                        "ledger status has no continuation; use 'ledger table' for rows",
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
                .transpose()?
                .or_else(|| after.map(|after| after.directory(workspace)));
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
                                    Failure::input("row replacement requires exact L/R/V revision")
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
