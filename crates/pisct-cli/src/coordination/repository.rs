use super::{
    GuardedProject,
    input::Inputs,
    output::{Failure, Response, Result},
};
use clap::Subcommand;
use pisct_core::*;
use pisct_host::{Application, GenerationRequest};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Debug, Subcommand)]
pub(super) enum Command {
    /// Capture a passive attachment/adoption/reattachment proposal as an exact typed file.
    #[command(
        after_help = "Example: pisct --workspace demo repository preview source --root /absolute/repo --output preview.json\nThe file grants no authority. Confirm reobserves source and checks all exact guards and blockers. No current-owner cache is required."
    )]
    Preview {
        name: RepositoryName,
        #[arg(long)]
        root: PathBuf,
        #[arg(long)]
        output: PathBuf,
    },
    /// Confirm exactly a previously saved preview. Changed observations fail.
    #[command(
        after_help = "Example: pisct --workspace demo repository confirm --preview preview.json\nProduce the file with repository preview NAME --root /absolute/repo --output preview.json. Do not edit it; confirmation reobserves the repository and checks guards/live owners. Related: read repository NAME."
    )]
    Confirm {
        #[arg(long)]
        preview: PathBuf,
    },
}

#[derive(Debug, Subcommand)]
pub(super) enum Purge {
    /// Inspect exact subtree impact and blockers; no deletion occurs.
    #[command(
        after_help = "Example: pisct --workspace demo purge preview P01/I02\nTargets are P/I/S/C/T, Lnn, or Lnn/Dnn, without versions. Confirm requires the returned guards and workspace-wide quiescence."
    )]
    Preview {
        target: String,
        #[arg(long, default_value_t = 32)]
        limit: u16,
        #[arg(long)]
        continuation: Option<PathBuf>,
    },
    /// Irreversibly purge domain facts/history; Git and immutable orphan bytes remain.
    #[command(
        after_help = "Example: pisct --workspace demo purge confirm P01/I02 --epoch 12 --workspace-epoch 3\nLedger: pisct --workspace demo purge confirm L01/D02 --ledger-revision 4\nUse only exact guards returned by a fresh purge preview; no implicit confirmation or owner return occurs."
    )]
    Confirm {
        target: String,
        #[arg(long)]
        epoch: Option<u64>,
        #[arg(long)]
        workspace_epoch: Option<u64>,
        #[arg(long)]
        ledger_revision: Option<u64>,
    },
}

pub(super) async fn execute(
    application: &Application,
    workspace: &WorkspaceName,
    command: &Command,
    input: &mut Inputs,
) -> Result<Response> {
    match command {
        Command::Preview { name, root, output } => {
            let mut read = application.read_workspace(workspace).await?;
            let result = read
                .query_core(Query::RepositoryPreview(RepositoryPreviewQuery::new(
                    RepositoryKey::new(workspace.clone(), name.clone()),
                    root.clone(),
                )?))
                .await
                .map_err(Failure::from);
            let cleanup = read.shutdown().await.map_err(Failure::from);
            let QueryResult::RepositoryPreview(file) = super::read::complete(result, cleanup)?
            else {
                return Err(Failure::operational(
                    "owner returned a different repository read result",
                ));
            };
            save_preview(output, &file)?;
            Ok(Response::RepositoryPreview {
                preview: file.preview().clone(),
                file: output.clone(),
            })
        }
        Command::Confirm { preview } => {
            let file: RepositoryPreviewFile = input.json(preview)?;
            if file.preview().repository().workspace() != workspace {
                return Err(Failure::input("preview belongs to another workspace"));
            }
            let result = application
                .command_core(
                    workspace,
                    HostExecutionContext::Coordinator,
                    pisct_core::Command::ConfirmRepository(ConfirmRepository::new(file)?),
                )
                .await?;
            Ok(Response::mutation(workspace, result))
        }
    }
}

fn save_preview(path: &Path, file: &RepositoryPreviewFile) -> Result<()> {
    let bytes =
        serde_json::to_vec(file).map_err(|error| Failure::operational(error.to_string()))?;
    if bytes.len() > RepositoryPreviewFile::MAX_BYTES {
        return Err(Failure::input("encoded preview exceeds the owner limit"));
    }
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            if !metadata.is_file() || metadata.len() != bytes.len() as u64 {
                return Err(Failure::input(
                    "preview output already exists with different contents; choose a new file",
                ));
            }
            if fs::read(path).map_err(|error| Failure::operational(error.to_string()))? == bytes {
                return Ok(());
            }
            return Err(Failure::input(
                "preview output already exists with different contents; choose a new file",
            ));
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(Failure::operational(error.to_string())),
    }
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut output = options
        .open(path)
        .map_err(|error| Failure::operational(format!("cannot create preview file: {error}")))?;
    output
        .write_all(&bytes)
        .and_then(|()| output.sync_all())
        .map_err(|error| {
            Failure::operational(format!(
                "preview file may be incomplete: {error}; preserve it and choose a new output file"
            ))
        })
}

fn ledger_target(workspace: &WorkspaceName, value: &str) -> Result<pisct_ledger::PurgeTarget> {
    if value.contains('/') {
        let (path, revision) = super::ledger::defect(workspace, value)?;
        if revision.is_some() {
            return Err(Failure::input("purge target must not contain a version"));
        }
        Ok(pisct_ledger::PurgeTarget::Defect(path))
    } else {
        Ok(pisct_ledger::PurgeTarget::Ledger(super::ledger::path(
            workspace, value,
        )?))
    }
}

pub(super) async fn purge(
    application: &Application,
    workspace: &WorkspaceName,
    command: &Purge,
    input: &mut Inputs,
) -> Result<Response> {
    match command {
        Purge::Preview {
            target,
            limit,
            continuation,
        } if target.starts_with('L') => {
            if continuation.is_some() {
                return Err(Failure::input(
                    "ledger purge preview is complete and has no continuation",
                ));
            }
            if !(1..=128).contains(limit) {
                return Err(Failure::input("page size must be 1..=128"));
            }
            let target = ledger_target(workspace, target)?;
            let mut read = application.read_workspace(workspace).await?;
            let result = async {
                let pisct_ledger::QueryResult::PurgePreview(preview) =
                    read.query_ledger(pisct_ledger::Query::PurgePreview(target))?
                else {
                    return Err(Failure::operational(
                        "owner returned a different purge preview",
                    ));
                };
                let QueryResult::WorkspaceQuiescence(owners) = read
                    .query_core(Query::WorkspaceQuiescence(WorkspaceQuiescenceQuery::new(
                        workspace.clone(),
                    )))
                    .await?
                else {
                    return Err(Failure::operational(
                        "owner returned different quiescence evidence",
                    ));
                };
                Ok(Response::LedgerPurgePreview { preview, owners })
            }
            .await;
            let cleanup = read.shutdown().await.map_err(Failure::from);
            super::read::complete(result, cleanup)
        }
        Purge::Preview {
            target,
            limit,
            continuation,
        } => {
            let target = PlanningPath::parse(target)?;
            let mut query = PlanningPurgeContextQuery::new(
                ProjectKey::new(workspace.clone(), target.project()),
                target,
            )?
            .with_limit(NavigationPageSize::new(*limit)?);
            if let Some(path) = continuation {
                query = query.continuing(input.json(path)?)?;
            }
            super::read::navigate(
                application,
                workspace,
                NavigationQuery::PlanningPurge(query),
            )
            .await
        }
        Purge::Confirm {
            target,
            epoch,
            workspace_epoch,
            ledger_revision,
        } if target.starts_with('L') => {
            if epoch.is_some() || workspace_epoch.is_some() {
                return Err(Failure::input("ledger purge uses --ledger-revision only"));
            }
            let revision = ledger_revision.ok_or_else(|| {
                Failure::input("ledger purge requires --ledger-revision from its preview")
            })?;
            Ok(Response::LedgerMutation(
                application
                    .command_ledger(
                        workspace,
                        pisct_ledger::Command::Purge(pisct_ledger::PurgeLedger::new(
                            pisct_ledger::WorkspaceGuard::new(
                                super::ledger::name(workspace)?,
                                pisct_ledger::WorkspaceRevision::new(revision),
                            ),
                            ledger_target(workspace, target)?,
                        )),
                    )
                    .await?,
            ))
        }
        Purge::Confirm {
            target,
            epoch,
            workspace_epoch,
            ledger_revision,
        } => {
            if ledger_revision.is_some() {
                return Err(Failure::input(
                    "planning purge uses --epoch and --workspace-epoch only",
                ));
            }
            let target = PlanningPath::parse(target)?;
            let epoch = ProjectEpoch::new(epoch.ok_or_else(|| {
                Failure::input("planning purge requires --epoch from its preview")
            })?)?;
            let workspace_epoch = WorkspaceEpoch::new(workspace_epoch.ok_or_else(|| {
                Failure::input("planning purge requires --workspace-epoch from its preview")
            })?)?;
            let request = PurgePlanningPath::new(
                ProjectKey::new(workspace.clone(), target.project()),
                target,
                PlanningPurgeGuard::new(epoch, workspace_epoch),
            )?;
            Ok(Response::mutation(
                workspace,
                application
                    .command_core(
                        workspace,
                        HostExecutionContext::Coordinator,
                        pisct_core::Command::PurgePlanningPath(request),
                    )
                    .await?,
            ))
        }
    }
}

pub(super) async fn generate(
    application: &Application,
    workspace: &WorkspaceName,
    guard: &GuardedProject,
    repository: &RepositoryName,
    attachment_revision: u64,
) -> Result<Response> {
    let request = GenerationRequest::new(
        guard.key(workspace),
        guard.epoch()?,
        repository.clone(),
        RepositoryRevision::new(attachment_revision)?,
    );
    Ok(Response::Generation(application.generate(request).await?))
}
