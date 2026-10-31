//! Small workspace-location directory. No planning or lifecycle data lives here.

use std::{
    collections::BTreeSet,
    fs,
    num::NonZeroU64,
    path::{Path, PathBuf},
};

use pisct_db::{Database, FactKey, FactTuple, InputFact, ReadDatabase, RelationName, Snapshot};
use pisct_ledger::WorkspaceName;
use serde::{Deserialize, Serialize};

use crate::{ErrorKind, HostError, Phase, Result};

const RELATION: &str = "pisct.registry.v2.directory";
const MAX_ENTRIES: usize = 4096;
const MAX_DIRECTORY_BYTES: usize = 4 * 1024 * 1024;

/// Optional registry grouping identity with the workspace-name syntax.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ProjectName(WorkspaceName);

impl ProjectName {
    pub fn new(value: impl Into<String>) -> Result<Self> {
        WorkspaceName::new(value)
            .map(Self)
            .map_err(|error| invalid(format!("invalid project name: {error}")))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

impl std::fmt::Display for ProjectName {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// Exact guarded registration revision, independent of domain and DB revisions.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RegistryRevision(NonZeroU64);

impl RegistryRevision {
    pub fn new(value: u64) -> Result<Self> {
        NonZeroU64::new(value)
            .map(Self)
            .ok_or_else(|| invalid("registry revision must be positive"))
    }

    #[must_use]
    pub const fn get(self) -> u64 {
        self.0.get()
    }
}

/// An explicitly registered workspace location, not an open database handle.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RegisteredWorkspace {
    name: WorkspaceName,
    database: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    project: Option<ProjectName>,
}

impl RegisteredWorkspace {
    #[must_use]
    pub const fn project(&self) -> Option<&ProjectName> {
        self.project.as_ref()
    }

    #[must_use]
    pub const fn name(&self) -> &WorkspaceName {
        &self.name
    }
    #[must_use]
    pub fn database(&self) -> &Path {
        &self.database
    }
}

/// One consistent directory read. An absent registry has no revision or entries.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
pub struct RegistryDirectory {
    revision: Option<RegistryRevision>,
    workspaces: Vec<RegisteredWorkspace>,
}

impl RegistryDirectory {
    #[must_use]
    pub const fn revision(&self) -> Option<RegistryRevision> {
        self.revision
    }
    #[must_use]
    pub fn workspaces(&self) -> &[RegisteredWorkspace] {
        &self.workspaces
    }
    pub fn workspace(&self, name: &WorkspaceName) -> Result<&RegisteredWorkspace> {
        self.workspaces
            .iter()
            .find(|entry| entry.name() == name)
            .ok_or_else(|| {
                HostError::message(
                    ErrorKind::Unavailable,
                    Phase::Registry,
                    format!("workspace {name} is not registered; use 'pisct workspace list'"),
                )
            })
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct DirectoryRecord {
    revision: RegistryRevision,
    workspaces: Vec<RegisteredWorkspaceWire>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RegisteredWorkspaceWire {
    name: WorkspaceName,
    database: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    project: Option<ProjectName>,
}

/// Explicit application registry selection. Construction and reads never create it.
#[derive(Clone, Debug)]
pub struct Registry {
    path: PathBuf,
}

impl Registry {
    pub fn new(path: impl Into<PathBuf>) -> Result<Self> {
        let path = path.into();
        validate_absolute(&path)?;
        Ok(Self { path })
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn default_workspace_path(&self, name: &WorkspaceName) -> PathBuf {
        self.path
            .parent()
            .expect("validated file path")
            .join("workspaces")
            .join(name.as_str())
            .join("state.db")
    }

    /// Reads one snapshot, including while another process writes. An absent
    /// registry is an empty directory and is never initialized by this method.
    pub async fn list(&self) -> Result<RegistryDirectory> {
        match fs::symlink_metadata(&self.path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(RegistryDirectory::default());
            }
            Err(error) => return Err(filesystem(error)),
            Ok(metadata) if !metadata.is_file() => {
                return Err(invalid("registry must be a regular file"));
            }
            Ok(_) => {}
        }
        let database = ReadDatabase::open(&self.path)
            .await
            .map_err(database_error)?;
        decode(&database.snapshot().await.map_err(database_error)?)
    }

    /// Registers an already initialized, independently validated workspace DB.
    /// The caller supplies the exact directory guard; no guard is fetched anew.
    pub(crate) async fn register_validated(
        &self,
        name: WorkspaceName,
        path: PathBuf,
        expected: Option<RegistryRevision>,
    ) -> Result<RegistryDirectory> {
        let path = canonical_database(&path)?;
        let (database, preparation, current) = self.prepare(expected).await?;
        if let Some(entry) = current.workspaces.iter().find(|entry| entry.name == name) {
            if entry.database == path {
                return Ok(current);
            }
            return Err(conflict(
                "workspace name is already registered at another location",
            ));
        }
        if current.workspaces.len() >= MAX_ENTRIES {
            return Err(invalid(
                "registry exceeds its 4096-workspace directory bound",
            ));
        }
        check_unique_database(&current, &path, None)?;
        let mut next = current.clone();
        next.workspaces.push(RegisteredWorkspace {
            name,
            database: path,
            project: None,
        });
        next.workspaces
            .sort_by(|left, right| left.name.cmp(&right.name));
        commit(database, preparation, current, next).await
    }

    /// Changes a registered pointer; does not move files. The replacement was
    /// validated by the application against the same bound workspace name.
    pub(crate) async fn relocate_validated(
        &self,
        name: &WorkspaceName,
        path: PathBuf,
        expected: RegistryRevision,
    ) -> Result<RegistryDirectory> {
        let path = canonical_database(&path)?;
        let (database, preparation, current) = self.prepare(Some(expected)).await?;
        let original = current.workspace(name)?;
        if original.database == path {
            return Ok(current);
        }
        check_unique_database(&current, &path, Some(name))?;
        let mut next = current.clone();
        next.workspaces
            .iter_mut()
            .find(|entry| &entry.name == name)
            .expect("checked registration")
            .database = path;
        commit(database, preparation, current, next).await
    }

    /// Changes grouping only, without inspecting any registered workspace file.
    /// Even an unchanged membership must present the current registry guard.
    pub async fn set_project(
        &self,
        name: &WorkspaceName,
        project: Option<ProjectName>,
        expected: RegistryRevision,
    ) -> Result<RegistryDirectory> {
        let (database, preparation, current) = self.prepare(Some(expected)).await?;
        if current.workspace(name)?.project == project {
            return Ok(current);
        }
        let mut next = current.clone();
        next.workspaces
            .iter_mut()
            .find(|entry| &entry.name == name)
            .expect("checked registration")
            .project = project;
        commit(database, preparation, current, next).await
    }

    /// Removes only the guarded directory entry. Database bytes are untouched.
    pub async fn unregister(
        &self,
        name: &WorkspaceName,
        expected: RegistryRevision,
    ) -> Result<RegistryDirectory> {
        let (database, preparation, current) = self.prepare(Some(expected)).await?;
        current.workspace(name)?;
        let mut next = current.clone();
        next.workspaces.retain(|entry| &entry.name != name);
        commit(database, preparation, current, next).await
    }

    async fn prepare(
        &self,
        expected: Option<RegistryRevision>,
    ) -> Result<(Database, pisct_db::Preparation, RegistryDirectory)> {
        match fs::symlink_metadata(&self.path) {
            Ok(metadata) if !metadata.is_file() => {
                return Err(invalid("registry must be a regular file"));
            }
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                return Err(filesystem(error));
            }
            _ => {}
        }
        if self.path.try_exists().map_err(filesystem)? {
            self.list().await?;
        }
        // Only an explicit mutation may create the registry and its directory.
        if expected.is_none() && !self.path.try_exists().map_err(filesystem)? {
            fs::create_dir_all(self.path.parent().expect("validated parent"))
                .map_err(filesystem)?;
        }
        let database = if expected.is_none() {
            Database::open(&self.path).await
        } else {
            Database::open_existing(&self.path).await
        }
        .map_err(database_error)?;
        let preparation = database.prepare().await.map_err(database_error)?;
        let current = decode(preparation.snapshot())?;
        if current.revision != expected {
            return Err(HostError::message(
                ErrorKind::Stale,
                Phase::Registry,
                "registration revision changed; reread 'pisct workspace list' before choosing a new request",
            ));
        }
        Ok((database, preparation, current))
    }
}

fn decode(snapshot: &Snapshot) -> Result<RegistryDirectory> {
    let mut records = snapshot.input_facts().iter();
    let Some(fact) = records.next() else {
        return Ok(RegistryDirectory::default());
    };
    if records.next().is_some()
        || fact.key().relation().as_str() != RELATION
        || fact.provenance().is_some()
    {
        return Err(invalid(
            "unsupported registry storage contract; use fresh ledger storage and retain old plane databases as archives",
        ));
    }
    let bytes = fact.key().tuple().as_bytes();
    if bytes.len() > MAX_DIRECTORY_BYTES {
        return Err(invalid("registry directory exceeds its encoded size bound"));
    }
    let record: DirectoryRecord = serde_json::from_slice(bytes).map_err(|error| {
        HostError::with_source(
            ErrorKind::InvalidInput,
            Phase::Registry,
            "malformed registry directory",
            error,
        )
    })?;
    if record.workspaces.len() > MAX_ENTRIES
        || record
            .workspaces
            .windows(2)
            .any(|pair| pair[0].name >= pair[1].name)
    {
        return Err(invalid(
            "registry names must be sorted, unique, and within the directory bound",
        ));
    }
    let mut paths = BTreeSet::new();
    for entry in &record.workspaces {
        validate_absolute(&entry.database)?;
        if !paths.insert(&entry.database) {
            return Err(invalid("database is registered more than once"));
        }
    }
    Ok(RegistryDirectory {
        revision: Some(record.revision),
        workspaces: record
            .workspaces
            .into_iter()
            .map(|entry| RegisteredWorkspace {
                name: entry.name,
                database: entry.database,
                project: entry.project,
            })
            .collect(),
    })
}

async fn commit(
    database: Database,
    preparation: pisct_db::Preparation,
    current: RegistryDirectory,
    mut next: RegistryDirectory,
) -> Result<RegistryDirectory> {
    let revision = RegistryRevision::new(
        current
            .revision
            .map_or(Some(1), |revision| revision.get().checked_add(1))
            .ok_or_else(|| invalid("registry revisions exhausted"))?,
    )?;
    next.revision = Some(revision);
    let bytes = serde_json::to_vec(&DirectoryRecord {
        revision,
        workspaces: next
            .workspaces
            .iter()
            .map(|entry| RegisteredWorkspaceWire {
                name: entry.name.clone(),
                database: entry.database.clone(),
                project: entry.project.clone(),
            })
            .collect(),
    })
    .map_err(|error| {
        HostError::with_source(
            ErrorKind::Internal,
            Phase::Registry,
            "cannot encode registry directory",
            error,
        )
    })?;
    if bytes.len() > MAX_DIRECTORY_BYTES {
        return Err(invalid("registry directory exceeds its encoded size bound"));
    }
    let mut batch = preparation.write_batch();
    for fact in preparation.snapshot().input_facts() {
        batch
            .retract_fact(fact.key().clone())
            .map_err(batch_error)?;
    }
    batch
        .assert_fact(InputFact::new(
            FactKey::new(
                RelationName::new(RELATION).expect("constant relation"),
                FactTuple::new(bytes),
            ),
            None,
        ))
        .map_err(batch_error)?;
    database.apply(&batch).await.map_err(database_error)?;
    Ok(next)
}

fn check_unique_database(
    directory: &RegistryDirectory,
    path: &Path,
    except: Option<&WorkspaceName>,
) -> Result<()> {
    for entry in &directory.workspaces {
        if except == Some(&entry.name) {
            continue;
        }
        if entry.database == path || same_file(&entry.database, path)? {
            return Err(conflict(
                "the database is already registered to another workspace",
            ));
        }
    }
    Ok(())
}

fn same_file(left: &Path, right: &Path) -> Result<bool> {
    let left = match fs::metadata(left) {
        Ok(value) => value,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(filesystem(error)),
    };
    let right = fs::metadata(right).map_err(filesystem)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok(left.dev() == right.dev() && left.ino() == right.ino())
    }
    #[cfg(not(unix))]
    {
        let _ = (left, right);
        Ok(false)
    }
}

pub(crate) fn canonical_database(path: &Path) -> Result<PathBuf> {
    validate_absolute(path)?;
    if !fs::symlink_metadata(path).map_err(filesystem)?.is_file() {
        return Err(invalid("database must be an existing regular file"));
    }
    fs::canonicalize(path).map_err(filesystem)
}

pub(crate) fn validate_absolute(path: &Path) -> Result<()> {
    use std::path::Component;
    #[cfg(windows)]
    if path.components().any(|part| matches!(part, Component::Prefix(prefix)
        if !matches!(prefix.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)))) {
        return Err(invalid("database path must name a local disk file, not a network or device namespace"));
    }
    if !path.is_absolute()
        || path.file_name().is_none()
        || path
            .components()
            .any(|value| matches!(value, Component::ParentDir | Component::CurDir))
        || path.as_os_str().len() > 4096
    {
        return Err(invalid(
            "database path must be an absolute bounded file path without dot components",
        ));
    }
    Ok(())
}

pub(crate) fn invalid(message: impl Into<String>) -> HostError {
    HostError::message(ErrorKind::InvalidInput, Phase::Registry, message)
}
fn conflict(message: &str) -> HostError {
    HostError::message(ErrorKind::Conflict, Phase::Registry, message)
}
pub(crate) fn filesystem(error: std::io::Error) -> HostError {
    HostError::with_source(
        ErrorKind::Unavailable,
        Phase::Registry,
        error.to_string(),
        error,
    )
}
pub(crate) fn database_error(error: pisct_db::Error) -> HostError {
    let kind = match error.kind() {
        pisct_db::ErrorKind::Contention | pisct_db::ErrorKind::Stale => ErrorKind::Contention,
        pisct_db::ErrorKind::CommitOutcomeUnknown => ErrorKind::OutcomeUnknown,
        pisct_db::ErrorKind::Conflict => ErrorKind::Conflict,
        _ => ErrorKind::Persistence,
    };
    HostError::with_source(kind, Phase::Registry, error.to_string(), error)
}
fn batch_error(error: pisct_db::BatchError) -> HostError {
    HostError::with_source(
        ErrorKind::Internal,
        Phase::Registry,
        "invalid registry transaction",
        error,
    )
}
