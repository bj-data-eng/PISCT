use std::path::{Path, PathBuf};

use pisct_core::CoreConfig;
use pisct_git::GitLimits;
use pisct_ledger::LedgerConfig;
use pisct_mcp::{ServerConfig, ServerIdentity, ServerLimits};
use pisct_runtime::{AuthorityPath, RuntimeConfig};

use crate::{HostError, Result};

/// Maximum encoded MCP input frame accepted by the first host integration.
///
/// This deliberately exceeds a large 388-row parity batch while remaining a
/// bounded transport contract. Larger standalone-ledger-valid batches must be
/// split by their caller.
pub const HOST_MAX_FRAME_BYTES: usize = 16 * 1024 * 1024;
const HOST_MAX_CONCURRENT_CALLS: usize = 32;

/// Immutable construction inputs for one elected PISCT host.
#[derive(Clone, Debug)]
pub struct HostConfig {
    state: PathBuf,
    runtime: RuntimeConfig,
    server: ServerConfig,
    core: CoreConfig,
    ledger: LedgerConfig,
    git: GitLimits,
    generation_snapshot: pisct_core::GenerationSnapshotLimit,
    generation_output: pisct_generation::GenerationLimits,
}

impl HostConfig {
    /// Validates an absolute state path and constructs default kernel settings.
    ///
    /// The containing directory must already exist and satisfy the authority
    /// requirements enforced by `pisct-runtime`.
    pub fn new(state: impl AsRef<Path>) -> Result<Self> {
        let authority = AuthorityPath::new(state.as_ref()).map_err(HostError::configuration)?;
        let state = authority.as_path().to_path_buf();
        let identity = ServerIdentity::new("pisct-host", env!("CARGO_PKG_VERSION"))
            .map_err(HostError::configuration)?;
        let server_limits = ServerLimits::new(HOST_MAX_FRAME_BYTES, HOST_MAX_CONCURRENT_CALLS)
            .map_err(HostError::configuration)?;
        Ok(Self {
            state,
            runtime: RuntimeConfig::new(authority),
            server: ServerConfig::new(identity).with_limits(server_limits),
            core: CoreConfig::default(),
            ledger: LedgerConfig::default(),
            git: GitLimits::default(),
            generation_snapshot: pisct_core::GenerationSnapshotLimit::default(),
            generation_output: pisct_generation::GenerationLimits::default(),
        })
    }

    /// Returns the normalized database and authority-base path.
    #[must_use]
    pub fn state(&self) -> &Path {
        &self.state
    }

    /// Sets positive operational export bounds without changing persisted core
    /// limits or reviewer-package policy. Defaults are 64 MiB for each bound.
    #[must_use]
    pub fn with_generation_limits(
        mut self,
        snapshot: pisct_core::GenerationSnapshotLimit,
        output: pisct_generation::GenerationLimits,
    ) -> Self {
        self.generation_snapshot = snapshot;
        self.generation_output = output;
        self
    }

    pub(crate) const fn generation_snapshot(&self) -> pisct_core::GenerationSnapshotLimit {
        self.generation_snapshot
    }

    pub(crate) const fn generation_output(&self) -> pisct_generation::GenerationLimits {
        self.generation_output
    }

    pub(crate) const fn runtime(&self) -> &RuntimeConfig {
        &self.runtime
    }

    pub(crate) const fn server(&self) -> &ServerConfig {
        &self.server
    }

    pub(crate) const fn core(&self) -> &CoreConfig {
        &self.core
    }

    pub(crate) const fn ledger(&self) -> &LedgerConfig {
        &self.ledger
    }

    pub(crate) const fn git(&self) -> &GitLimits {
        &self.git
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_uses_the_documented_frame_limit() {
        let directory = tempfile::tempdir().expect("private temporary directory");
        let config = HostConfig::new(directory.path().join("state.db")).expect("host config");

        assert_eq!(
            config.server().limits().max_frame_bytes(),
            HOST_MAX_FRAME_BYTES
        );
    }
}
