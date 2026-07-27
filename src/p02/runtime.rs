use std::{fmt, net::SocketAddr, path::PathBuf};

use super::{
    dashboard::{P02DashboardServer, P02DashboardServerError},
    mcp::{P02Service, P02ServiceConfig},
    store::P02Store,
};

pub const DEFAULT_P02_DASHBOARD_ADDRESS: &str = "127.0.0.1:0";
const P02_DATABASE_ENVIRONMENT: &str = "SURGEIST_P02_DB";
const P02_DATABASE_FILENAME: &str = "coordination-p02.db";

#[derive(Debug, Clone)]
pub struct P02RuntimeConfig {
    pub database_path: PathBuf,
    pub workspace_key: String,
    pub worktree_root: PathBuf,
    pub dashboard_address: SocketAddr,
}

impl P02RuntimeConfig {
    /// Resolve a local runtime configuration without opening a database or socket.
    ///
    /// # Errors
    ///
    /// Returns an error when the current worktree, workspace key, database path, or
    /// dashboard address cannot be resolved.
    pub fn from_environment() -> Result<Self, P02RuntimeOpenError> {
        let worktree_root = std::env::current_dir().map_err(|error| {
            P02RuntimeOpenError::new(format!("cannot resolve the P02 launch worktree: {error}"))
        })?;
        let workspace_key = std::env::var("SURGEIST_WORKSPACE").unwrap_or_else(|_| {
            worktree_root
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("surgeist-workspace")
                .to_owned()
        });
        let configured_address = std::env::var("SURGEIST_DASHBOARD_ADDR")
            .unwrap_or_else(|_| DEFAULT_P02_DASHBOARD_ADDRESS.into());
        let dashboard_address = configured_address.parse().map_err(|source| {
            P02RuntimeOpenError::new(format!(
                "invalid SURGEIST_DASHBOARD_ADDR '{configured_address}': {source}"
            ))
        })?;
        Ok(Self {
            database_path: default_p02_database_path()?,
            workspace_key,
            worktree_root,
            dashboard_address,
        })
    }
}

#[derive(Debug)]
pub struct P02Runtime {
    service: P02Service,
    dashboard: P02DashboardServer,
}

impl P02Runtime {
    /// Open one fresh-schema P02 store, bind its loopback dashboard, and construct the
    /// exact twenty-tool P02 MCP service over the same command boundary.
    ///
    /// # Errors
    ///
    /// Returns an error when the P02 database, worktree, service, or dashboard is invalid.
    pub async fn open(config: P02RuntimeConfig) -> Result<Self, P02RuntimeOpenError> {
        let store = P02Store::open(&config.database_path)
            .await
            .map_err(|error| P02RuntimeOpenError::new(error.to_string()))?;
        Self::from_store(store, config).await
    }

    #[cfg(test)]
    pub(super) async fn open_memory(
        mut config: P02RuntimeConfig,
    ) -> Result<Self, P02RuntimeOpenError> {
        config.database_path = PathBuf::from(":memory:");
        let store = P02Store::open_memory()
            .await
            .map_err(|error| P02RuntimeOpenError::new(error.to_string()))?;
        Self::from_store(store, config).await
    }

    async fn from_store(
        store: P02Store,
        config: P02RuntimeConfig,
    ) -> Result<Self, P02RuntimeOpenError> {
        if !config.dashboard_address.ip().is_loopback() {
            return Err(P02RuntimeOpenError::new(
                P02DashboardServerError::NonLoopback(config.dashboard_address).to_string(),
            ));
        }
        let dashboard = P02DashboardServer::bind(store.clone(), config.dashboard_address)
            .await
            .map_err(|error| P02RuntimeOpenError::new(error.to_string()))?;
        let service = P02Service::from_store(
            store,
            P02ServiceConfig {
                workspace_key: config.workspace_key,
                worktree_root: config.worktree_root,
                dashboard: dashboard.info(),
            },
        )
        .await
        .map_err(|error| P02RuntimeOpenError::new(error.to_string()))?;
        Ok(Self { service, dashboard })
    }

    #[must_use]
    pub const fn service(&self) -> &P02Service {
        &self.service
    }

    #[must_use]
    pub fn dashboard_url(&self) -> &str {
        self.dashboard.url()
    }
}

/// Resolve the fresh P02 database path without opening or inspecting any P01 file.
///
/// `SURGEIST_P02_DB` is the only database override. The legacy
/// `SURGEIST_TELEMETRY_DB` variable is intentionally not consulted.
///
/// # Errors
///
/// Returns an error when no local user-data directory is available.
pub fn default_p02_database_path() -> Result<PathBuf, P02RuntimeOpenError> {
    if let Some(path) = std::env::var_os(P02_DATABASE_ENVIRONMENT) {
        return Ok(PathBuf::from(path));
    }

    #[cfg(target_os = "windows")]
    if let Some(root) = std::env::var_os("LOCALAPPDATA") {
        return Ok(PathBuf::from(root)
            .join("surgeist-agent")
            .join(P02_DATABASE_FILENAME));
    }

    if let Some(root) = std::env::var_os("XDG_DATA_HOME") {
        return Ok(PathBuf::from(root)
            .join("surgeist-agent")
            .join(P02_DATABASE_FILENAME));
    }

    let home = std::env::var_os("HOME").ok_or_else(|| {
        P02RuntimeOpenError::new("no local data directory is available for the P02 database")
    })?;
    #[cfg(target_os = "macos")]
    return Ok(PathBuf::from(home)
        .join("Library")
        .join("Application Support")
        .join("surgeist-agent")
        .join(P02_DATABASE_FILENAME));

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    return Ok(PathBuf::from(home)
        .join(".local")
        .join("share")
        .join("surgeist-agent")
        .join(P02_DATABASE_FILENAME));

    #[cfg(target_os = "windows")]
    Err(P02RuntimeOpenError::new(
        "no local data directory is available for the P02 database",
    ))
}

#[derive(Debug)]
pub struct P02RuntimeOpenError {
    message: String,
}

impl P02RuntimeOpenError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for P02RuntimeOpenError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for P02RuntimeOpenError {}

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr};

    use super::*;
    use crate::p02::mcp::P02_TOOL_NAMES;

    #[tokio::test]
    async fn runtime_exposes_exact_production_inventory_and_one_dashboard_url() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let runtime = P02Runtime::open_memory(P02RuntimeConfig {
            database_path: PathBuf::new(),
            workspace_key: "runtime-test".into(),
            worktree_root: root,
            dashboard_address: SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
        })
        .await
        .expect("P02 runtime");
        let mut expected = P02_TOOL_NAMES.map(str::to_owned).to_vec();
        expected.sort();
        assert_eq!(runtime.service().routed_tool_names(), expected);
        assert_eq!(runtime.service().routed_tool_names().len(), 20);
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
        let error = P02Runtime::open_memory(P02RuntimeConfig {
            database_path: PathBuf::new(),
            workspace_key: "runtime-test".into(),
            worktree_root: PathBuf::from(env!("CARGO_MANIFEST_DIR")),
            dashboard_address: SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0),
        })
        .await
        .expect_err("non-loopback runtime");
        assert!(error.to_string().contains("is not loopback"));
    }
}
