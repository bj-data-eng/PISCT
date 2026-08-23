use std::{
    fmt,
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::Arc,
};

use super::{
    dashboard::DashboardServer,
    mcp::{CoordinationService, CoordinationServiceConfig},
    store::{CoordinationStore, RepositoryMutationAdmissionRegistry},
    workflow::active_workflow,
};

/// Default dashboard binding used by [`CoordinationRuntimeConfig::from_environment`].
///
/// The address is loopback-only and requests an ephemeral operating-system port.
pub const DEFAULT_DASHBOARD_ADDRESS: &str = "127.0.0.1:0";
const COORDINATION_DATABASE_ENVIRONMENT: &str = "PISCT_COORDINATION_DB";
const COORDINATION_DATABASE_FILENAME: &str = "coordination.db";

#[derive(Debug, Clone)]
/// Configuration used to start the local coordination runtime.
///
/// Callers may construct this value directly. The dashboard address must be
/// loopback; runtime startup rejects non-loopback addresses.
pub struct CoordinationRuntimeConfig {
    /// Path to the local persistent coordination database.
    pub database_path: PathBuf,
    /// Loopback socket address on which the local dashboard will listen.
    ///
    /// Port zero requests an ephemeral port selected by the operating system.
    pub dashboard_address: SocketAddr,
}

impl CoordinationRuntimeConfig {
    /// Resolves local runtime configuration without opening a database or socket.
    ///
    /// The database path follows [`default_database_path`]. The dashboard address
    /// comes from `PISCT_DASHBOARD_ADDR`, or
    /// [`DEFAULT_DASHBOARD_ADDRESS`] when that variable is absent.
    ///
    /// # Errors
    ///
    /// Returns an error when the dashboard address is not a socket address or no
    /// local data directory can be resolved. A parse failure is available through
    /// [`std::error::Error::source`].
    pub fn from_environment() -> Result<Self, CoordinationRuntimeOpenError> {
        let configured_address = std::env::var("PISCT_DASHBOARD_ADDR")
            .unwrap_or_else(|_| DEFAULT_DASHBOARD_ADDRESS.into());
        let dashboard_address = configured_address.parse().map_err(|source| {
            CoordinationRuntimeOpenError::with_source(
                format!("invalid PISCT_DASHBOARD_ADDR '{configured_address}': {source}"),
                source,
            )
        })?;
        Ok(Self {
            database_path: default_database_path()?,
            dashboard_address,
        })
    }
}

#[derive(Debug)]
/// Owner of one local coordination service and its loopback dashboard.
///
/// [`Self::serve_stdio`] runs the process-level shared owner. Runtime instances
/// expose the service registry and the actual bound dashboard URL through
/// [`Self::service`] and [`Self::dashboard_url`].
pub struct CoordinationRuntime {
    service: CoordinationService,
    dashboard: DashboardServer,
}

impl CoordinationRuntime {
    async fn open_store_after_workflow_validation(
        database_path: &Path,
        repository_mutations: Arc<RepositoryMutationAdmissionRegistry>,
        workflow_validation: Result<(), CoordinationRuntimeOpenError>,
    ) -> Result<CoordinationStore, CoordinationRuntimeOpenError> {
        workflow_validation?;
        CoordinationStore::open(database_path, repository_mutations)
            .await
            .map_err(CoordinationRuntimeOpenError::from_source)
    }

    fn validate_active_workflow() -> Result<(), CoordinationRuntimeOpenError> {
        active_workflow().map(|_| ()).map_err(|source| {
            CoordinationRuntimeOpenError::with_source(
                "active workflow definition is invalid",
                source.clone(),
            )
        })
    }

    /// Serves the installed Codex plugin through one shared local runtime owner.
    ///
    /// The returned future runs the stdio MCP session and the loopback dashboard
    /// under the same local runtime ownership until the session stops or fails.
    ///
    /// # Errors
    ///
    /// Returns an error when shared-runtime coordination, database ownership,
    /// dashboard binding, service construction, or the MCP session fails. When a
    /// dependency supplies an underlying error, it is available through
    /// [`std::error::Error::source`].
    pub async fn serve_stdio(
        config: CoordinationRuntimeConfig,
    ) -> Result<(), CoordinationRuntimeOpenError> {
        Self::validate_active_workflow()?;
        super::shared_runtime::serve(config)
            .await
            .map_err(CoordinationRuntimeOpenError::from_source)
    }

    /// Open one fresh-schema coordination store, bind its loopback dashboard, and construct the
    /// exact registered coordination MCP service over the same command boundary.
    ///
    /// # Errors
    ///
    /// Returns an error when the coordination database, worktree, service, or dashboard is invalid.
    pub(super) async fn open(
        config: CoordinationRuntimeConfig,
        owner: &super::shared_runtime::RuntimeLease,
    ) -> Result<Self, CoordinationRuntimeOpenError> {
        let workflow_validation = Self::validate_active_workflow();
        let repository_mutations = Arc::new(RepositoryMutationAdmissionRegistry::new());
        let store = Self::open_store_after_workflow_validation(
            &config.database_path,
            Arc::clone(&repository_mutations),
            workflow_validation,
        )
        .await?;
        Self::validate_dashboard_address(config.dashboard_address)?;
        let dashboard = DashboardServer::bind_owned(store.clone(), config.dashboard_address, owner)
            .await
            .map_err(CoordinationRuntimeOpenError::from_source)?;
        Self::from_store_and_dashboard(store, dashboard)
    }

    #[cfg(test)]
    pub(super) async fn open_memory(
        mut config: CoordinationRuntimeConfig,
    ) -> Result<Self, CoordinationRuntimeOpenError> {
        Self::validate_active_workflow()?;
        config.database_path = PathBuf::from(":memory:");
        let repository_mutations = Arc::new(RepositoryMutationAdmissionRegistry::new());
        let store = CoordinationStore::open_memory_in_family(Arc::clone(&repository_mutations))
            .await
            .map_err(CoordinationRuntimeOpenError::from_source)?;
        Self::validate_dashboard_address(config.dashboard_address)?;
        let dashboard = DashboardServer::bind(store.clone(), config.dashboard_address)
            .await
            .map_err(CoordinationRuntimeOpenError::from_source)?;
        Self::from_store_and_dashboard(store, dashboard)
    }

    fn validate_dashboard_address(address: SocketAddr) -> Result<(), CoordinationRuntimeOpenError> {
        if !address.ip().is_loopback() {
            return Err(CoordinationRuntimeOpenError::new(format!(
                "coordination dashboard address {address} is not loopback"
            )));
        }
        Ok(())
    }

    fn from_store_and_dashboard(
        store: CoordinationStore,
        dashboard: DashboardServer,
    ) -> Result<Self, CoordinationRuntimeOpenError> {
        let service = CoordinationService::from_store(
            store,
            CoordinationServiceConfig {
                dashboard: dashboard.info(),
            },
        )
        .map_err(CoordinationRuntimeOpenError::from_source)?;
        Ok(Self { service, dashboard })
    }

    #[must_use]
    /// Returns the coordination service owned by this runtime.
    ///
    /// The returned reference shares the runtime's lifetime and does not create a
    /// second database, dashboard, or registry.
    pub const fn service(&self) -> &CoordinationService {
        &self.service
    }

    pub(super) const fn repository_mutation_registry(
        &self,
    ) -> &Arc<RepositoryMutationAdmissionRegistry> {
        self.service.repository_mutation_registry()
    }

    #[cfg(test)]
    pub(super) fn owns_exact_repository_mutation_registry(
        &self,
        registry: &Arc<RepositoryMutationAdmissionRegistry>,
    ) -> bool {
        Arc::ptr_eq(registry, self.service.repository_mutation_registry())
            && Arc::ptr_eq(registry, self.dashboard.repository_mutation_registry())
    }

    #[must_use]
    /// Returns the canonical URL of this runtime's bound loopback dashboard.
    ///
    /// When the configured port was zero, the URL contains the actual ephemeral
    /// port selected during binding.
    pub fn dashboard_url(&self) -> &str {
        self.dashboard.url()
    }
}

/// Resolves the local coordination database path.
///
/// `PISCT_COORDINATION_DB` is an exact override. Otherwise the path is placed
/// under the platform's local user-data directory and ends in
/// `pisct/coordination.db`. This function only resolves the configured
/// path; on Windows, shared-runtime startup separately requires the normalized
/// database path to be a strict descendant of canonical `LOCALAPPDATA`.
///
/// # Errors
///
/// Returns an error when no local user-data directory can be resolved. This is a
/// locally authored diagnostic and therefore has no underlying error source.
pub fn default_database_path() -> Result<PathBuf, CoordinationRuntimeOpenError> {
    if let Some(path) = std::env::var_os(COORDINATION_DATABASE_ENVIRONMENT) {
        return Ok(PathBuf::from(path));
    }

    #[cfg(target_os = "windows")]
    if let Some(root) = std::env::var_os("LOCALAPPDATA") {
        return Ok(PathBuf::from(root)
            .join("pisct")
            .join(COORDINATION_DATABASE_FILENAME));
    }

    if let Some(root) = std::env::var_os("XDG_DATA_HOME") {
        return Ok(PathBuf::from(root)
            .join("pisct")
            .join(COORDINATION_DATABASE_FILENAME));
    }

    let home = std::env::var_os("HOME").ok_or_else(|| {
        CoordinationRuntimeOpenError::new(
            "no local data directory is available for the coordination database",
        )
    })?;
    #[cfg(target_os = "macos")]
    return Ok(PathBuf::from(home)
        .join("Library")
        .join("Application Support")
        .join("pisct")
        .join(COORDINATION_DATABASE_FILENAME));

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    return Ok(PathBuf::from(home)
        .join(".local")
        .join("share")
        .join("pisct")
        .join(COORDINATION_DATABASE_FILENAME));

    #[cfg(target_os = "windows")]
    Err(CoordinationRuntimeOpenError::new(
        "no local data directory is available for the coordination database",
    ))
}

#[derive(Debug)]
/// Opaque failure returned while configuring or running a coordination runtime.
///
/// [`std::fmt::Display`] renders the concise diagnostic intended for an agent or
/// CLI boundary. [`std::error::Error::source`] returns the originating parser,
/// storage, dashboard, service, or shared-runtime error when one exists; locally
/// detected validation failures have no source.
pub struct CoordinationRuntimeOpenError {
    message: String,
    source: Option<Box<dyn std::error::Error + Send + Sync + 'static>>,
}

impl CoordinationRuntimeOpenError {
    pub(super) fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            source: None,
        }
    }

    fn from_source(source: impl std::error::Error + Send + Sync + 'static) -> Self {
        Self {
            message: source.to_string(),
            source: Some(Box::new(source)),
        }
    }

    fn with_source(
        message: impl Into<String>,
        source: impl std::error::Error + Send + Sync + 'static,
    ) -> Self {
        Self {
            message: message.into(),
            source: Some(Box::new(source)),
        }
    }
}

impl fmt::Display for CoordinationRuntimeOpenError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for CoordinationRuntimeOpenError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.source
            .as_deref()
            .map(|source| source as &(dyn std::error::Error + 'static))
    }
}

#[cfg(test)]
mod tests {
    use std::{
        error::Error as _,
        net::{IpAddr, Ipv4Addr},
    };

    use super::*;
    use crate::coordination::tool_registry::ToolName;

    #[tokio::test]
    async fn runtime_exposes_exact_production_inventory_and_one_dashboard_url() {
        let runtime = CoordinationRuntime::open_memory(CoordinationRuntimeConfig {
            database_path: PathBuf::new(),
            dashboard_address: SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
        })
        .await
        .expect("coordination runtime");
        let mut expected = ToolName::ALL
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>();
        expected.sort();
        assert_eq!(runtime.service().routed_tool_names(), expected);
        assert_eq!(
            runtime.service().routed_tool_names().len(),
            ToolName::ALL.len()
        );
        assert!(
            !runtime
                .service()
                .routed_tool_names()
                .iter()
                .any(|name| name.contains("telemetry") || name == "launch_dashboard")
        );
        assert!(runtime.dashboard_url().starts_with("http://127.0.0.1:"));
        assert!(Arc::ptr_eq(
            runtime.service.repository_mutation_registry(),
            runtime.dashboard.repository_mutation_registry()
        ));
    }

    #[tokio::test]
    async fn invalid_active_workflow_rejects_before_database_mutation() {
        let root =
            std::env::temp_dir().join(format!("pisct-invalid-workflow-{}", uuid::Uuid::now_v7()));
        let database_path = root.join("coordination.db");
        assert!(!root.exists(), "fixture root must begin absent");

        let result = CoordinationRuntime::open_store_after_workflow_validation(
            &database_path,
            Arc::new(RepositoryMutationAdmissionRegistry::new()),
            Err(CoordinationRuntimeOpenError::new(
                "active workflow definition is invalid: fixture failure",
            )),
        )
        .await;
        let error = result.err().map(|value| value.to_string());
        let mutated = root.exists() || database_path.exists();
        if root.exists() {
            std::fs::remove_dir_all(&root).expect("remove invalid-workflow fixture root");
        }

        assert_eq!(
            error.as_deref(),
            Some("active workflow definition is invalid: fixture failure")
        );
        assert!(
            !mutated,
            "workflow rejection must not create database bytes"
        );
    }

    #[tokio::test]
    async fn runtime_rejects_non_loopback_before_binding() {
        let error = CoordinationRuntime::open_memory(CoordinationRuntimeConfig {
            database_path: PathBuf::new(),
            dashboard_address: SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0),
        })
        .await
        .expect_err("non-loopback runtime");
        assert!(error.to_string().contains("is not loopback"));
    }

    #[tokio::test]
    async fn runtime_dependency_failures_preserve_sources_and_readable_display() {
        let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .expect("reserved dashboard address");
        let address = listener.local_addr().expect("reserved local address");
        let error = CoordinationRuntime::open_memory(CoordinationRuntimeConfig {
            database_path: PathBuf::new(),
            dashboard_address: address,
        })
        .await
        .expect_err("dashboard address is already bound");

        assert!(error.to_string().starts_with(&format!(
            "failed to bind coordination dashboard at {address}:"
        )));
        let source = error.source().expect("dashboard server source");
        assert!(
            source
                .downcast_ref::<crate::coordination::dashboard::DashboardServerError>()
                .is_some()
        );
        assert_eq!(source.to_string(), error.to_string());
    }

    #[test]
    fn local_runtime_validation_error_has_no_source_and_readable_display() {
        let address = SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0);
        let error = CoordinationRuntime::validate_dashboard_address(address)
            .expect_err("non-loopback dashboard address");

        assert_eq!(
            error.to_string(),
            format!("coordination dashboard address {address} is not loopback")
        );
        assert!(error.source().is_none());
    }
}
