use super::{
    input::{Inputs, choice},
    output::{Failure, Response, Result},
};
use clap::{Args, Subcommand};
use pisct_core::*;
use pisct_host::Application;
use std::path::PathBuf;

#[derive(Debug, Args)]
#[command(
    after_help = "Example: pisct --workspace demo status P01 --collection children\nOmit PATH for the workspace project directory. --continuation is the exact returned cursor JSON file; do not edit it or reuse across a changed snapshot."
)]
pub(super) struct Status {
    path: Option<PlanningPath>,
    #[arg(long, default_value = "actions", value_parser = ["actions", "children", "live_owners", "relationships"])]
    collection: String,
    #[arg(long, default_value = "current", value_parser = ["current", "accepted", "draft"])]
    source: String,
    #[arg(long)]
    candidate: Option<u32>,
    #[arg(long)]
    epoch: Option<u64>,
    #[arg(long, default_value_t = 32)]
    limit: u16,
    #[arg(long)]
    continuation: Option<PathBuf>,
}

#[derive(Debug, Subcommand)]
pub(super) enum Command {
    /// Read accepted PATH, exact PATH/Vnn, or PATH/Vnn@clause. Draft is explicit.
    #[command(
        after_help = "Example: pisct --workspace demo read document P01/I01/V01@1.2\nUnversioned paths mean accepted planning; --draft never substitutes silently. Exact reads are complete and outside navigation page bounds."
    )]
    Document {
        address: String,
        #[arg(long)]
        draft: bool,
        #[arg(long)]
        clause: Option<ClauseNumber>,
        #[arg(long)]
        epoch: Option<u64>,
    },
    /// Retrieve one complete frozen current candidate package, not the accepted project.
    #[command(
        after_help = "Example: pisct --workspace demo read candidate P01 --candidate 2\nUse status P01 for the current candidate. Historical frozen packages are available through their exact planning-review role, not a guessed current-candidate selector."
    )]
    Candidate {
        project: ProjectPath,
        #[arg(long)]
        candidate: Option<u32>,
        #[arg(long)]
        epoch: Option<u64>,
    },
    /// Retrieve current disposition, exact frozen assignment, and submission guards.
    #[command(
        after_help = "Example: pisct --workspace demo read role P01/I01/S01/C01/T01/V01/W02\nOnly workspace and exact W/R address are needed. Inspect disposition before work; follow exact frozen document/originating-attempt references. Related: action submit, action return, read role-evidence."
    )]
    Role { attempt: RoleAttemptPath },
    /// Retrieve complete original committed evidence rather than today's repository.
    #[command(
        after_help = "Example: pisct --workspace demo read role-evidence P01/I01/S01/C01/T01/V01/W01\nThis exact read includes full original submitted Git spans, if present. Routine read role remains compact. It does not observe today's source as substitute evidence."
    )]
    RoleEvidence { attempt: RoleAttemptPath },
    /// Read a provider-neutral execution and optional completion at its opening epoch.
    #[command(
        after_help = "Example: pisct --workspace demo read execution P01 --opened-at 12\nUse the exact opening epoch from a live-owner, assignment or activity read, not today's project epoch. This joins completion and role/attestation details when present."
    )]
    Execution {
        project: ProjectPath,
        #[arg(long)]
        opened_at: u64,
    },
    /// Read the current named repository attachment and its revision.
    #[command(
        after_help = "Example: pisct --workspace demo read repository source\nThe name is logical within the explicit workspace, not an OS path. Use its current_revision for generation and file/blob reads; repository preview/confirm is separate."
    )]
    Repository { name: RepositoryName },
    /// Validate a live filesystem reference with an explicit symlink policy.
    #[command(
        after_help = "Example: pisct --workspace demo read file source src/lib.rs --revision 1 --symlinks reject\nObtain revision from read repository source. Paths are repository-relative. allow_internal permits only safely resolved regular files inside that worktree. This is live inspection; read blob is committed evidence."
    )]
    File {
        repository: RepositoryName,
        path: String,
        #[arg(long)]
        revision: u64,
        #[arg(long, default_value = "reject", value_parser = ["reject", "allow_internal"])]
        symlinks: String,
    },
    /// Read a committed blob at the exact accepted repository basis, not a live file.
    #[command(
        after_help = "Example: pisct --workspace demo read blob source src/lib.rs --revision 1 --requirement regular\nObtain revision from read repository source. This explicit potentially large read uses the accepted commit, never the current worktree file. Related: read file."
    )]
    Blob {
        repository: RepositoryName,
        path: String,
        #[arg(long)]
        revision: u64,
        #[arg(long, default_value = "regular", value_parser = ["any", "regular", "executable", "symlink"])]
        requirement: String,
    },
    /// Read an exact/current ledger definition, such as L01 or L01/V02.
    #[command(
        after_help = "Example: pisct --workspace demo read ledger L01/V02\nOmit /Vnn for the current definition. Ledger status lists names and progress; read table supplies exact schema alongside rows."
    )]
    Ledger { address: String },
    /// Read one exact/current defect row, such as L01/D02/V03.
    #[command(
        after_help = "Example: pisct --workspace demo read row L01/D02/V03\nOmit /Vnn for the current row. This complete exact read is outside navigation page bounds. Related: read table, ledger apply-batch."
    )]
    Row { address: String },
    /// Read a guarded table page with its exact schema and row values.
    #[command(
        after_help = "Example: pisct --workspace demo read table L01 --limit 32\nSave returned next as a focused JSON file and use --continuation cursor.json. Keep the same workspace/ledger; stale guards fail instead of mixing row/schema revisions. Limit is 1..=128."
    )]
    Table {
        ledger: String,
        #[arg(long, default_value_t = 32)]
        limit: u16,
        #[arg(long)]
        continuation: Option<PathBuf>,
    },
}

pub(super) async fn navigate(
    application: &Application,
    workspace: &WorkspaceName,
    query: NavigationQuery,
) -> Result<Response> {
    let read = application.read_workspace(workspace).await?;
    let result = read
        .navigate_core(query)
        .map(Response::navigation)
        .map_err(Failure::from);
    let cleanup = read.shutdown().await.map_err(Failure::from);
    complete(result, cleanup)
}

pub(super) async fn query(
    application: &Application,
    workspace: &WorkspaceName,
    query: Query,
) -> Result<Response> {
    let mut read = application.read_workspace(workspace).await?;
    let result = read
        .query_core(query)
        .await
        .map(Response::CoreRead)
        .map_err(Failure::from);
    let cleanup = read.shutdown().await.map_err(Failure::from);
    complete(result, cleanup)
}

pub(super) fn complete<T>(result: Result<T>, cleanup: Result<()>) -> Result<T> {
    match (result, cleanup) {
        (Ok(value), Ok(())) => Ok(value),
        (Err(error), Ok(())) | (Ok(_), Err(error)) => Err(error),
        (Err(mut error), Err(cleanup)) => {
            error
                .message
                .push_str(&format!("; cleanup also failed: {}", cleanup.message));
            Err(error)
        }
    }
}

pub(super) async fn status(
    application: &Application,
    workspace: &WorkspaceName,
    command: &Status,
    input: &mut Inputs,
) -> Result<Response> {
    let limit = NavigationPageSize::new(command.limit)?;
    let query = if let Some(path) = command.path {
        let project = ProjectKey::new(workspace.clone(), path.project());
        let source = if let Some(version) = command.candidate {
            PlanningSource::Candidate(CandidateReference::new(
                path.project(),
                ProjectRevision::new(version)?,
            ))
        } else if command.source == "draft" {
            PlanningSource::Draft
        } else if command.source == "accepted" {
            PlanningSource::Accepted
        } else {
            PlanningSource::Current
        };
        let mut query = StatusQuery::new(project, Some(path))?
            .with_source(source)?
            .with_collection(choice(&command.collection)?)?
            .with_limit(limit);
        if let Some(epoch) = command.epoch {
            query = query.with_epoch(ProjectEpoch::new(epoch)?)?;
        }
        if let Some(path) = &command.continuation {
            query = query.continuing(input.json(path)?)?;
        }
        NavigationQuery::Status(query)
    } else {
        if command.epoch.is_some()
            || command.candidate.is_some()
            || command.source != "current"
            || command.collection != "actions"
        {
            return Err(Failure::input(
                "project source/epoch/collection requires a planning PATH",
            ));
        }
        let mut query = WorkspaceDirectoryQuery::new(workspace.clone()).with_limit(limit);
        if let Some(path) = &command.continuation {
            query = query.continuing(input.json(path)?)?;
        }
        NavigationQuery::Directory(query)
    };
    navigate(application, workspace, query).await
}

pub(super) async fn execute(
    application: &Application,
    workspace: &WorkspaceName,
    command: &Command,
    input: &mut Inputs,
) -> Result<Response> {
    let query = match command {
        Command::Document {
            address,
            draft,
            clause,
            epoch,
        } => {
            let (selection, addressed_clause) = if address.contains('@') {
                if *draft || clause.is_some() {
                    return Err(Failure::input(
                        "an immutable clause address conflicts with --draft/--clause",
                    ));
                }
                let locator = RevisionLocator::parse(address)?;
                (
                    DocumentSelection::Published(locator.revision()),
                    Some(locator.clause().clone()),
                )
            } else if address.contains("/V") {
                if *draft {
                    return Err(Failure::input(
                        "an immutable revision cannot select a draft",
                    ));
                }
                (
                    DocumentSelection::Published(RevisionPath::parse(address)?),
                    clause.clone(),
                )
            } else {
                let path = PlanningPath::parse(address)?;
                (
                    if *draft {
                        DocumentSelection::Draft(path)
                    } else {
                        DocumentSelection::Accepted(path)
                    },
                    clause.clone(),
                )
            };
            let mut query = DocumentReadQuery::new(
                ProjectKey::new(workspace.clone(), selection.path().project()),
                selection,
                addressed_clause,
            )?;
            if let Some(epoch) = epoch {
                query = query.with_epoch(ProjectEpoch::new(*epoch)?);
            }
            NavigationQuery::Document(query)
        }
        Command::Candidate {
            project,
            candidate,
            epoch,
        } => {
            let mut query =
                CandidatePackageQuery::new(ProjectKey::new(workspace.clone(), *project));
            if let Some(candidate) = candidate {
                query = query.with_candidate(CandidateReference::new(
                    *project,
                    ProjectRevision::new(*candidate)?,
                ))?;
            }
            if let Some(epoch) = epoch {
                query = query.with_epoch(ProjectEpoch::new(*epoch)?);
            }
            NavigationQuery::Candidate(query)
        }
        Command::Role { attempt } => {
            NavigationQuery::Role(RoleContextQuery::new(workspace.clone(), *attempt))
        }
        Command::RoleEvidence { attempt } => {
            NavigationQuery::RoleEvidence(RoleContextQuery::new(workspace.clone(), *attempt))
        }
        Command::Execution { project, opened_at } => {
            NavigationQuery::Execution(ExecutionContextQuery::new(ExecutionReference::new(
                ProjectKey::new(workspace.clone(), *project),
                ProjectEpoch::new(*opened_at)?,
            )))
        }
        Command::Repository { name } => {
            return query(
                application,
                workspace,
                Query::Repository(RepositoryQuery::new(RepositoryKey::new(
                    workspace.clone(),
                    name.clone(),
                ))),
            )
            .await;
        }
        Command::File {
            repository,
            path,
            revision,
            symlinks,
        } => {
            return query(
                application,
                workspace,
                Query::RepositoryFileReference(RepositoryFileReferenceQuery::new(
                    RepositoryKey::new(workspace.clone(), repository.clone()),
                    RepositoryRevision::new(*revision)?,
                    pisct_git::RepoPath::parse(path)
                        .map_err(|error| Failure::input(error.to_string()))?,
                    choice(symlinks)?,
                )),
            )
            .await;
        }
        Command::Blob {
            repository,
            path,
            revision,
            requirement,
        } => {
            return query(
                application,
                workspace,
                Query::RepositoryBlob(RepositoryBlobQuery::new(
                    RepositoryKey::new(workspace.clone(), repository.clone()),
                    RepositoryRevision::new(*revision)?,
                    pisct_git::RepoPath::parse(path)
                        .map_err(|error| Failure::input(error.to_string()))?,
                    choice(requirement)?,
                )),
            )
            .await;
        }
        Command::Ledger { address } => {
            return super::ledger::definition(application, workspace, address).await;
        }
        Command::Row { address } => {
            return super::ledger::row(application, workspace, address).await;
        }
        Command::Table {
            ledger,
            limit,
            continuation,
        } => {
            return super::ledger::table(
                application,
                workspace,
                ledger,
                *limit,
                continuation.as_deref(),
                input,
            )
            .await;
        }
    };
    navigate(application, workspace, query).await
}
