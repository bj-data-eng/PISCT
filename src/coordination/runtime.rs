use std::{fmt, net::SocketAddr, path::PathBuf};

use super::{
    dashboard::DashboardServer,
    mcp::{CoordinationService, CoordinationServiceConfig},
    store::CoordinationStore,
};

pub const DEFAULT_DASHBOARD_ADDRESS: &str = "127.0.0.1:0";
const COORDINATION_DATABASE_ENVIRONMENT: &str = "SURGEIST_COORDINATION_DB";
const COORDINATION_DATABASE_FILENAME: &str = "coordination.db";

#[derive(Debug, Clone)]
pub struct CoordinationRuntimeConfig {
    pub database_path: PathBuf,
    pub dashboard_address: SocketAddr,
}

impl CoordinationRuntimeConfig {
    /// Resolve a local runtime configuration without opening a database or socket.
    ///
    /// # Errors
    ///
    /// Returns an error when the database path or dashboard address cannot be resolved.
    pub fn from_environment() -> Result<Self, CoordinationRuntimeOpenError> {
        let configured_address = std::env::var("SURGEIST_DASHBOARD_ADDR")
            .unwrap_or_else(|_| DEFAULT_DASHBOARD_ADDRESS.into());
        let dashboard_address = configured_address.parse().map_err(|source| {
            CoordinationRuntimeOpenError::with_source(
                format!("invalid SURGEIST_DASHBOARD_ADDR '{configured_address}': {source}"),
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
pub struct CoordinationRuntime {
    service: CoordinationService,
    dashboard: DashboardServer,
}

impl CoordinationRuntime {
    /// Serve the installed Codex plugin through one shared local runtime owner.
    ///
    /// # Errors
    ///
    /// Returns an error when leader discovery, election, authentication, database
    /// ownership, dashboard binding, or the MCP session fails.
    pub async fn serve_stdio(
        config: CoordinationRuntimeConfig,
    ) -> Result<(), CoordinationRuntimeOpenError> {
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
        let store = CoordinationStore::open(&config.database_path)
            .await
            .map_err(CoordinationRuntimeOpenError::from_source)?;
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
        config.database_path = PathBuf::from(":memory:");
        let store = CoordinationStore::open_memory()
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
    pub const fn service(&self) -> &CoordinationService {
        &self.service
    }

    #[must_use]
    pub fn dashboard_url(&self) -> &str {
        self.dashboard.url()
    }
}

/// Resolve the fresh coordination database path.
///
/// `SURGEIST_COORDINATION_DB` is the database override.
///
/// # Errors
///
/// Returns an error when no local user-data directory is available.
pub fn default_database_path() -> Result<PathBuf, CoordinationRuntimeOpenError> {
    if let Some(path) = std::env::var_os(COORDINATION_DATABASE_ENVIRONMENT) {
        return Ok(PathBuf::from(path));
    }

    #[cfg(target_os = "windows")]
    if let Some(root) = std::env::var_os("LOCALAPPDATA") {
        return Ok(PathBuf::from(root)
            .join("surgeist-agent")
            .join(COORDINATION_DATABASE_FILENAME));
    }

    if let Some(root) = std::env::var_os("XDG_DATA_HOME") {
        return Ok(PathBuf::from(root)
            .join("surgeist-agent")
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
        .join("surgeist-agent")
        .join(COORDINATION_DATABASE_FILENAME));

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    return Ok(PathBuf::from(home)
        .join(".local")
        .join("share")
        .join("surgeist-agent")
        .join(COORDINATION_DATABASE_FILENAME));

    #[cfg(target_os = "windows")]
    Err(CoordinationRuntimeOpenError::new(
        "no local data directory is available for the coordination database",
    ))
}

#[derive(Debug)]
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
