use pisct_host::Application;
use std::{error::Error, fmt, num::NonZeroUsize, path::Path};

/// Registry selection and retained-source bounds, independent of domain limits.
#[derive(Clone, Debug)]
pub struct DashboardConfig {
    application: Application,
    content_bytes: NonZeroUsize,
}
impl DashboardConfig {
    pub fn from_environment(explicit: Option<&Path>) -> Result<Self, DashboardError> {
        let application = Application::from_environment(explicit)
            .map_err(|error| DashboardError::with_source(ErrorKind::Configuration, error))?;
        Ok(Self {
            application,
            content_bytes: NonZeroUsize::new(64 * 1024 * 1024).expect("positive default"),
        })
    }
    pub fn new(registry: impl AsRef<Path>) -> Result<Self, DashboardError> {
        Self::from_environment(Some(registry.as_ref()))
    }
    pub fn with_content_limit(mut self, bytes: usize) -> Result<Self, DashboardError> {
        self.content_bytes = NonZeroUsize::new(bytes).ok_or_else(|| {
            DashboardError::message(
                ErrorKind::Configuration,
                "content byte limit must be positive",
            )
        })?;
        Ok(self)
    }
    pub fn registry_path(&self) -> &Path {
        self.application.registry().path()
    }
    pub const fn content_bytes(&self) -> usize {
        self.content_bytes.get()
    }
    pub(crate) const fn application(&self) -> &Application {
        &self.application
    }
}
/// Stable category; backend details remain in the error's source chain.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ErrorKind {
    Configuration,
    Read,
    Inspection,
    ResourceLimit,
    Rendering,
    Shutdown,
}

/// Typed dashboard failure, with the original owner error retained as its source.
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
    fn registry_configuration_is_read_only_and_content_limit_is_positive() {
        let directory = tempfile::tempdir().unwrap();
        let registry = directory.path().join("missing/registry.db");
        let config = DashboardConfig::new(&registry).unwrap();
        assert_eq!(config.registry_path(), registry);
        assert!(!registry.parent().unwrap().exists());
        assert!(config.clone().with_content_limit(0).is_err());
        assert_eq!(config.with_content_limit(12).unwrap().content_bytes(), 12);
        assert!(DashboardConfig::new("relative").is_err());
    }
}
