//! Direct short-lived application composition. No transport or election owner.

use std::{
    env, fs,
    path::{Path, PathBuf},
};

use pisct_db::{Database, FactKey, FactTuple, InputFact, ReadDatabase, RelationName, Snapshot};
use pisct_ledger::{LedgerConfig, LedgerOwner, LedgerReader, WorkspaceName};

use crate::registry::{canonical_database, database_error, filesystem, invalid, validate_absolute};
use crate::{
    ErrorKind, HostError, Phase, ProjectName, RegisteredWorkspace, Registry, RegistryDirectory,
    RegistryRevision, Result,
};

const BINDING: &str = "pisct.workspace.v2.name";

/// Thin application entry point selecting one registration database.
#[derive(Clone, Debug)]
pub struct Application {
    registry: Registry,
}

impl Application {
    #[must_use]
    pub const fn new(registry: Registry) -> Self {
        Self { registry }
    }

    /// `--registry`, absolute `PISCT_REGISTRY`, then XDG/platform data root.
    /// Windows uses `LOCALAPPDATA` after `XDG_DATA_HOME`, without requiring HOME.
    /// This selection never creates directories or databases.
    pub fn from_environment(explicit: Option<&Path>) -> Result<Self> {
        let path = if let Some(path) = explicit {
            path.to_path_buf()
        } else if let Some(path) = env::var_os("PISCT_REGISTRY") {
            PathBuf::from(path)
        } else {
            let base = if let Some(path) = env::var_os("XDG_DATA_HOME") {
                PathBuf::from(path)
            } else {
                #[cfg(windows)]
                let base = {
                    let base = env::var_os("LOCALAPPDATA").map(PathBuf::from).ok_or_else(|| {
                        invalid("LOCALAPPDATA or XDG_DATA_HOME is required for the default registry")
                    })?;
                    if !base.is_absolute() {
                        return Err(invalid("LOCALAPPDATA must be absolute"));
                    }
                    base
                };
                #[cfg(not(windows))]
                let base = {
                    let home = env::var_os("HOME").map(PathBuf::from).ok_or_else(|| {
                        invalid("HOME or XDG_DATA_HOME is required for the default registry")
                    })?;
                    if !home.is_absolute() {
                        return Err(invalid("HOME must be absolute"));
                    }
                    #[cfg(target_os = "macos")]
                    let base = home.join("Library/Application Support");
                    #[cfg(not(target_os = "macos"))]
                    let base = home.join(".local/share");
                    base
                };
                base
            };
            if !base.is_absolute() {
                return Err(invalid("XDG_DATA_HOME must be absolute"));
            }
            base.join("pisct/ledger/registry.db")
        };
        Ok(Self::new(Registry::new(path)?))
    }

    #[must_use]
    pub const fn registry(&self) -> &Registry {
        &self.registry
    }

    pub async fn list_workspaces(&self) -> Result<RegistryDirectory> {
        self.registry.list().await
    }

    pub async fn registered_workspace(&self, name: &WorkspaceName) -> Result<RegisteredWorkspace> {
        self.registry.list().await?.workspace(name).cloned()
    }

    /// Initializes the requested fresh workspace before registering it. A
    /// matching partially initialized, unregistered workspace can be retried.
    pub async fn create_workspace(
        &self,
        name: WorkspaceName,
        database: Option<PathBuf>,
        expected: Option<RegistryRevision>,
    ) -> Result<RegistryDirectory> {
        let path = database.unwrap_or_else(|| self.registry.default_workspace_path(&name));
        validate_absolute(&path)?;
        let directory = self.registry.list().await?;
        if directory.revision() != expected {
            return Err(stale_registry());
        }
        if let Ok(existing) = directory.workspace(&name) {
            if canonical_database(&path)? != existing.database() {
                return Err(invalid("workspace is registered at another database"));
            }
            self.validate_workspace(existing).await?;
            return Ok(directory);
        }
        if path.try_exists().map_err(filesystem)? {
            let existing = ReadDatabase::open(&path).await.map_err(database_error)?;
            let snapshot = existing.snapshot().await.map_err(database_error)?;
            if snapshot.input_facts().is_empty() && snapshot.revision().get() == 0 {
                return Err(HostError::message(
                    ErrorKind::Contention,
                    Phase::Registry,
                    "workspace initialization has not committed its binding; retry the original request unchanged after the creator completes",
                ));
            }
            validate_binding(&snapshot, &name)?;
            // A same-format partial initialization may be retried, but old data is never opened writable.
            if snapshot
                .input_facts()
                .iter()
                .any(|fact| fact.key().relation().as_str().starts_with("pisct.ledger."))
            {
                let ledger = LedgerReader::from_snapshot(&snapshot, LedgerConfig::default())
                    .map_err(ledger_error)?;
                validate_namespaces(&name, &ledger)?;
            }
        }
        fs::create_dir_all(path.parent().expect("validated path")).map_err(filesystem)?;
        let database = Database::open(&path).await.map_err(database_error)?;
        let preparation = database.prepare().await.map_err(database_error)?;
        match binding(preparation.snapshot())? {
            Some(observed) if observed == name => {}
            Some(_) => return Err(invalid("database is bound to another workspace")),
            None if preparation.snapshot().input_facts().is_empty()
                && preparation.snapshot().revision().get() == 0 =>
            {
                let mut batch = preparation.write_batch();
                batch
                    .assert_fact(InputFact::new(
                        FactKey::new(
                            RelationName::new(BINDING).expect("constant relation"),
                            FactTuple::new(name.as_str().as_bytes()),
                        ),
                        None,
                    ))
                    .map_err(|error| {
                        HostError::with_source(
                            ErrorKind::Internal,
                            Phase::Registry,
                            "invalid workspace binding",
                            error,
                        )
                    })?;
                database.apply(&batch).await.map_err(database_error)?;
            }
            None => {
                return Err(invalid(
                    "existing unbound database is not a fresh workspace; no migration or repair is performed",
                ));
            }
        }
        let ledger = LedgerOwner::open(database.clone(), LedgerConfig::default())
            .await
            .map_err(ledger_error)?;
        drop(ledger);
        let path = canonical_database(&path)?;
        self.validate_path(&name, &path).await?;
        self.registry.register_validated(name, path, expected).await
    }

    /// Registers only an existing initialized workspace. It never initializes it.
    pub async fn register_workspace(
        &self,
        name: WorkspaceName,
        path: PathBuf,
        expected: Option<RegistryRevision>,
    ) -> Result<RegistryDirectory> {
        let path = canonical_database(&path)?;
        self.validate_path(&name, &path).await?;
        self.registry.register_validated(name, path, expected).await
    }

    pub async fn relocate_workspace(
        &self,
        name: WorkspaceName,
        path: PathBuf,
        expected: RegistryRevision,
    ) -> Result<RegistryDirectory> {
        let path = canonical_database(&path)?;
        self.validate_path(&name, &path).await?;
        self.registry
            .relocate_validated(&name, path, expected)
            .await
    }

    /// Assigns or clears a display group using only the guarded registry.
    pub async fn set_workspace_project(
        &self,
        name: &WorkspaceName,
        project: Option<ProjectName>,
        expected: RegistryRevision,
    ) -> Result<RegistryDirectory> {
        self.registry.set_project(name, project, expected).await
    }

    pub async fn unregister_workspace(
        &self,
        name: &WorkspaceName,
        expected: RegistryRevision,
    ) -> Result<RegistryDirectory> {
        self.registry.unregister(name, expected).await
    }

    async fn validate_path(&self, name: &WorkspaceName, path: &Path) -> Result<()> {
        let database = ReadDatabase::open(path).await.map_err(database_error)?;
        let snapshot = database.snapshot().await.map_err(database_error)?;
        let read = WorkspaceRead::from_snapshot(name.clone(), snapshot)?;
        read.shutdown().await
    }

    async fn validate_workspace(&self, workspace: &RegisteredWorkspace) -> Result<()> {
        self.validate_path(workspace.name(), workspace.database())
            .await
    }

    /// Resolves registration once, captures one coherent DB snapshot, and
    /// releases the read transaction before domain reconstruction or rendering.
    pub async fn read_workspace(&self, name: &WorkspaceName) -> Result<WorkspaceRead> {
        let location = self.registered_workspace(name).await?;
        let database = ReadDatabase::open(location.database())
            .await
            .map_err(database_error)?;
        WorkspaceRead::from_snapshot(
            name.clone(),
            database.snapshot().await.map_err(database_error)?,
        )
    }
}

/// Restricted projections at one workspace snapshot. There is no writable DB,
/// command sender, storage initialization, or actor hidden in this value.
pub struct WorkspaceRead {
    workspace: WorkspaceName,
    ledger: LedgerReader,
}

impl WorkspaceRead {
    fn from_snapshot(workspace: WorkspaceName, snapshot: Snapshot) -> Result<Self> {
        validate_binding(&snapshot, &workspace)?;
        let ledger = LedgerReader::from_snapshot(&snapshot, LedgerConfig::default())
            .map_err(ledger_error)?;
        validate_namespaces(&workspace, &ledger)?;
        Ok(Self { workspace, ledger })
    }

    #[must_use]
    pub const fn workspace(&self) -> &WorkspaceName {
        &self.workspace
    }

    pub fn navigate_ledger(
        &self,
        query: pisct_ledger::NavigationQuery,
    ) -> Result<pisct_ledger::NavigationResult> {
        self.ledger.navigate(query).map_err(ledger_error)
    }

    pub fn query_ledger(&self, query: pisct_ledger::Query) -> Result<pisct_ledger::QueryResult> {
        self.ledger.query(query).map_err(ledger_error)
    }

    pub async fn shutdown(self) -> Result<()> {
        Ok(())
    }
}

pub(crate) fn validate_namespaces(workspace: &WorkspaceName, ledger: &LedgerReader) -> Result<()> {
    let pisct_ledger::NavigationResult::Workspaces(names) = ledger
        .navigate(pisct_ledger::NavigationQuery::Workspaces(
            pisct_ledger::WorkspaceNamesNavigationQuery::new(),
        ))
        .map_err(ledger_error)?
    else {
        unreachable!("owner returns exact navigation variant")
    };
    if names
        .guard()
        .workspaces()
        .iter()
        .any(|name| name.as_str() != workspace.as_str())
    {
        return Err(invalid(
            "workspace database contains additional ledger workspace namespaces",
        ));
    }
    Ok(())
}

pub(crate) fn validate_binding(snapshot: &Snapshot, workspace: &WorkspaceName) -> Result<()> {
    if binding(snapshot)?.as_ref() != Some(workspace) {
        return Err(invalid(
            "database workspace binding is missing or mismatched; ordinary access never initializes it",
        ));
    }
    Ok(())
}

fn binding(snapshot: &Snapshot) -> Result<Option<WorkspaceName>> {
    let mut found = None;
    for fact in snapshot.input_facts().iter().filter(|fact| {
        fact.key()
            .relation()
            .as_str()
            .starts_with("pisct.workspace.")
    }) {
        if found.is_some()
            || fact.key().relation().as_str() != BINDING
            || fact.provenance().is_some()
        {
            return Err(invalid(
                "unsupported workspace storage contract; use fresh ledger storage and retain old plane databases as archives",
            ));
        }
        let text = std::str::from_utf8(fact.key().tuple().as_bytes())
            .map_err(|_| invalid("workspace binding is not UTF-8"))?;
        found = Some(WorkspaceName::new(text).map_err(ledger_error)?);
    }
    Ok(found)
}

fn stale_registry() -> HostError {
    HostError::message(
        ErrorKind::Stale,
        Phase::Registry,
        "registration revision changed; reread 'pisct workspace list'",
    )
}
pub(crate) fn ledger_error(error: pisct_ledger::LedgerError) -> HostError {
    let kind = match error.kind() {
        pisct_ledger::ErrorKind::InvalidInput | pisct_ledger::ErrorKind::InvalidConfiguration => {
            ErrorKind::InvalidInput
        }
        pisct_ledger::ErrorKind::Stale => ErrorKind::Stale,
        pisct_ledger::ErrorKind::Contention => ErrorKind::Contention,
        pisct_ledger::ErrorKind::CommitOutcomeUnknown => ErrorKind::OutcomeUnknown,
        _ => ErrorKind::Ledger,
    };
    HostError::with_source(kind, Phase::Invocation, error.to_string(), error)
}
