use std::{fmt, path::PathBuf};

/// Stable classification for a Git operation failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ErrorKind {
    InvalidInput,
    Unsupported,
    NotFound,
    IdentityChanged,
    Unstable,
    ResourceLimit,
    Backend,
    Cancelled,
    Shutdown,
}

/// The operation phase in which a failure occurred.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Phase {
    Admission,
    Open,
    Configuration,
    Identity,
    Status,
    Object,
    FileReference,
    Basis,
    Span,
    Shutdown,
}

/// A runtime-construction error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildError {
    message: String,
}

impl BuildError {
    pub(crate) fn invalid(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for BuildError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for BuildError {}

/// A typed passive-Git operation failure.
#[derive(Debug)]
pub struct GitError {
    kind: ErrorKind,
    phase: Phase,
    message: String,
    path: Option<PathBuf>,
}

impl GitError {
    pub(crate) fn new(kind: ErrorKind, phase: Phase, message: impl Into<String>) -> Self {
        Self {
            kind,
            phase,
            message: message.into(),
            path: None,
        }
    }

    pub(crate) fn at_path(
        kind: ErrorKind,
        phase: Phase,
        path: impl Into<PathBuf>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            kind,
            phase,
            message: message.into(),
            path: Some(path.into()),
        }
    }

    /// Return the stable failure classification.
    pub const fn kind(&self) -> ErrorKind {
        self.kind
    }

    /// Return the operation phase in which the failure occurred.
    pub const fn phase(&self) -> Phase {
        self.phase
    }

    /// Return the relevant filesystem path, when one is safe and useful.
    pub fn path(&self) -> Option<&std::path::Path> {
        self.path.as_deref()
    }
}

impl fmt::Display for GitError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(path) = &self.path {
            write!(formatter, "{} ('{}')", self.message, path.display())
        } else {
            formatter.write_str(&self.message)
        }
    }
}

impl std::error::Error for GitError {}
