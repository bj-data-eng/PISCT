use std::{
    error::Error,
    fmt, fs, io,
    num::NonZeroUsize,
    path::{Path, PathBuf},
};

use pisct_runtime::AuthorityPath;

/// Local presentation/client limits. These do not change server or domain limits.
#[derive(Clone, Debug)]
pub struct DashboardConfig {
    state: PathBuf,
    frame_bytes: NonZeroUsize,
    content_bytes: NonZeroUsize,
}

impl DashboardConfig {
    /// Selects an existing host by its absolute state path, not by its current port.
    /// A missing containing directory is retained for attach-only discovery so
    /// the dashboard can wait for a host without creating application state.
    pub fn new(state: impl AsRef<Path>) -> Result<Self, DashboardError> {
        let state = state.as_ref();
        if !state.is_absolute() {
            return Err(DashboardError::message(
                ErrorKind::Configuration,
                "dashboard state path must be absolute",
            ));
        }
        let state = if containing_directory_is_missing(state) {
            state.to_path_buf()
        } else {
            AuthorityPath::new(state)
                .map_err(|error| DashboardError::with_source(ErrorKind::Configuration, error))?
                .as_path()
                .to_path_buf()
        };
        Ok(Self {
            state,
            frame_bytes: NonZeroUsize::new(64 * 1024 * 1024).expect("positive default"),
            content_bytes: NonZeroUsize::new(64 * 1024 * 1024).expect("positive default"),
        })
    }

    /// Overrides positive encoded-frame and retained-source byte limits.
    pub fn with_limits(
        mut self,
        frame_bytes: usize,
        content_bytes: usize,
    ) -> Result<Self, DashboardError> {
        self.frame_bytes = NonZeroUsize::new(frame_bytes).ok_or_else(|| {
            DashboardError::message(
                ErrorKind::Configuration,
                "frame byte limit must be positive",
            )
        })?;
        self.content_bytes = NonZeroUsize::new(content_bytes).ok_or_else(|| {
            DashboardError::message(
                ErrorKind::Configuration,
                "content byte limit must be positive",
            )
        })?;
        Ok(self)
    }

    #[must_use]
    pub fn state_path(&self) -> &Path {
        &self.state
    }
    #[must_use]
    pub const fn frame_bytes(&self) -> usize {
        self.frame_bytes.get()
    }
    #[must_use]
    pub const fn content_bytes(&self) -> usize {
        self.content_bytes.get()
    }
    pub(crate) fn authority(&self) -> Result<AuthorityPath, DashboardError> {
        AuthorityPath::new(&self.state)
            .map_err(|error| DashboardError::with_source(ErrorKind::Configuration, error))
    }

    pub(crate) fn containing_directory_is_missing(&self) -> bool {
        containing_directory_is_missing(&self.state)
    }
}

fn containing_directory_is_missing(state: &Path) -> bool {
    state.parent().is_some_and(|parent| {
        matches!(fs::symlink_metadata(parent), Err(error) if error.kind() == io::ErrorKind::NotFound)
    })
}

/// Stable category; backend details remain in the error's source chain.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ErrorKind {
    Configuration,
    Connection,
    Protocol,
    Inspection,
    ResourceLimit,
    Rendering,
    Shutdown,
}

/// Typed application failure. No authentication generation is exposed.
#[derive(Debug)]
pub struct DashboardError {
    kind: ErrorKind,
    message: String,
    source: Option<Box<dyn Error + Send + Sync>>,
}

impl DashboardError {
    #[must_use]
    pub const fn kind(&self) -> ErrorKind {
        self.kind
    }
    pub(crate) fn message(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            source: None,
        }
    }
    pub(crate) fn with_source(kind: ErrorKind, source: impl Error + Send + Sync + 'static) -> Self {
        Self {
            kind,
            message: source.to_string(),
            source: Some(Box::new(source)),
        }
    }
}

impl fmt::Display for DashboardError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.message.fmt(f)
    }
}
impl Error for DashboardError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.source
            .as_deref()
            .map(|source| source as &(dyn Error + 'static))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn client_limits_are_positive_separate_resource_policies() {
        let directory = tempfile::tempdir().unwrap();
        let config =
            DashboardConfig::new(directory.path().canonicalize().unwrap().join("state.db"))
                .unwrap();
        assert_eq!(config.frame_bytes(), 64 * 1024 * 1024);
        assert_eq!(config.content_bytes(), 64 * 1024 * 1024);
        assert!(config.clone().with_limits(0, 1).is_err());
        assert!(config.clone().with_limits(1, 0).is_err());
        assert_eq!(config.with_limits(1, 2).unwrap().content_bytes(), 2);
        assert!(DashboardConfig::new("relative").is_err());
    }

    #[test]
    fn missing_attach_directory_is_retained_without_creation() {
        let directory = tempfile::tempdir().unwrap();
        let missing = directory.path().join("missing/pisct/state.db");
        let config = DashboardConfig::new(&missing).unwrap();
        assert_eq!(config.state_path(), missing);
        assert!(config.containing_directory_is_missing());
        assert!(!directory.path().join("missing").exists());
    }
}
