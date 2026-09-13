use super::{
    output::{Response, Result},
    required_workspace,
};
use clap::Subcommand;
use pisct_host::{Application, ProjectName, RegistryRevision};
use pisct_ledger::WorkspaceName;
use std::path::PathBuf;

#[derive(Debug, Subcommand)]
pub(super) enum Command {
    /// List workspace names, optional projects, database locations, and the registry guard.
    #[command(
        after_help = "Example: pisct workspace list\nGrouped workspaces include a project annotation; JSON includes project only when assigned. An absent registry is an empty directory and creates no files. Use the returned registry guard for workspace mutations. Related: workspace show --workspace NAME; workspace create --help; workspace set-project --help."
    )]
    List,
    /// Inspect a workspace registration and optional project without opening its ledger DB.
    #[command(
        after_help = "Example: pisct --workspace demo workspace show\nThis reads only registration, including optional project membership, even when the registered database is unavailable. Use ledger status --workspace demo to inspect ledgers. To assign or clear membership, see workspace set-project --help; obtain its registry guard from workspace list."
    )]
    Show,
    /// Initialize one workspace, then register it. Omit revision only for an absent registry.
    #[command(
        after_help = "Example: pisct --workspace demo workspace create --revision 1\nRead 'pisct workspace list' first. --database defaults to workspaces/<name>/state.db beside the registry. New workspaces are ungrouped. To assign an optional project afterward, read the new registry guard and use workspace set-project --help."
    )]
    Create {
        #[arg(long)]
        database: Option<PathBuf>,
        #[arg(long)]
        revision: Option<u64>,
    },
    /// Register an already-initialized database; never initialize or migrate it.
    #[command(
        after_help = "Example: pisct --workspace demo workspace register --database /absolute/state.db --revision 1\nRead workspace list for the registry guard. Omit --revision only when the registry is absent. Name binding and duplicate physical database registrations are validated."
    )]
    Register {
        #[arg(long)]
        database: PathBuf,
        #[arg(long)]
        revision: Option<u64>,
    },
    /// Replace a registered location. Does not move or delete files.
    #[command(
        after_help = "Example: pisct --workspace demo workspace relocate --database /absolute/moved/state.db --revision 2\nRead workspace list first. Moving/copying files is separate authorized work; relocation only changes future invocation routing."
    )]
    Relocate {
        #[arg(long)]
        database: PathBuf,
        #[arg(long)]
        revision: u64,
    },
    /// Assign or clear a project group without opening the workspace database.
    #[command(
        after_help = "Example: pisct --workspace demo workspace set-project --project tools --revision 2\nUse --clear to remove membership. Choose exactly one of --project or --clear and select --workspace NAME. Read workspace list for the exact registry guard, including for unchanged assignments. Projects are derived from membership; assigning a new name creates its group, and removing its last member removes the group. Workspace names, ledger addresses, and database locations remain unchanged. Inspect membership with workspace list or workspace show; the dashboard groups workspaces by project."
    )]
    SetProject {
        /// Group name: 1-64 ASCII lowercase letters, digits, hyphens, or underscores; start/end alphanumeric.
        #[arg(long, required_unless_present = "clear", conflicts_with = "clear")]
        project: Option<String>,
        /// Remove project membership; keep the workspace registered and ungrouped.
        #[arg(long)]
        clear: bool,
        /// Exact registry guard from workspace list, not a workspace ledger guard.
        #[arg(long)]
        revision: u64,
    },
    /// Remove only the registration; preserve the workspace database.
    #[command(
        after_help = "Example: pisct --workspace demo workspace unregister --revision 3\nRead workspace list for the exact guard. Database files and ledger history are not deleted; future registration may restore navigation."
    )]
    Unregister {
        #[arg(long)]
        revision: u64,
    },
}

pub(super) async fn execute(
    application: &Application,
    command: &Command,
    workspace: Option<&WorkspaceName>,
) -> Result<Response> {
    if matches!(command, Command::List) {
        return Ok(Response::Registry(application.list_workspaces().await?));
    }
    let workspace = required_workspace(workspace)?;
    Ok(match command {
        Command::List => unreachable!(),
        Command::Show => Response::Workspace(application.registered_workspace(workspace).await?),
        Command::Create { database, revision } => Response::Registry(
            application
                .create_workspace(
                    workspace.clone(),
                    database.clone(),
                    revision.map(RegistryRevision::new).transpose()?,
                )
                .await?,
        ),
        Command::Register { database, revision } => Response::Registry(
            application
                .register_workspace(
                    workspace.clone(),
                    database.clone(),
                    revision.map(RegistryRevision::new).transpose()?,
                )
                .await?,
        ),
        Command::Relocate { database, revision } => Response::Registry(
            application
                .relocate_workspace(
                    workspace.clone(),
                    database.clone(),
                    RegistryRevision::new(*revision)?,
                )
                .await?,
        ),
        Command::SetProject {
            project, revision, ..
        } => Response::Registry(
            application
                .set_workspace_project(
                    workspace,
                    project.clone().map(ProjectName::new).transpose()?,
                    RegistryRevision::new(*revision)?,
                )
                .await?,
        ),
        Command::Unregister { revision } => Response::Registry(
            application
                .unregister_workspace(workspace, RegistryRevision::new(*revision)?)
                .await?,
        ),
    })
}
