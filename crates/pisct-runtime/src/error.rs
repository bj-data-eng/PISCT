use std::{error::Error, fmt};

type BoxError = Box<dyn Error + Send + Sync + 'static>;

/// Stable category for runtime construction and serving failures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ErrorKind {
    /// A caller-supplied configuration violates a construction invariant.
    InvalidConfiguration,
    /// Local authority state is malformed, insecure, or was replaced.
    Authority,
    /// Election could not discover or acquire an owner before its deadline.
    Unavailable,
    /// A loopback connection or application byte stream failed.
    Transport,
    /// Peer authentication failed.
    Authentication,
    /// A host callback failed.
    Host,
    /// An operation was cancelled by the caller or runtime supervisor.
    Cancelled,
    /// A bounded operation exceeded its deadline.
    Timeout,
    /// Owned shutdown could not be proven complete.
    Shutdown,
    /// An owned runtime task panicked.
    Panic,
}

/// Stable lifecycle phase associated with a serving failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Phase {
    /// Reading or validating published leader discovery state.
    Discovery,
    /// Acquiring or claiming the local authority lease.
    Election,
    /// Connecting to a published leader.
    Connect,
    /// Authenticating a follower connection.
    Authentication,
    /// Lazily constructing the leader host.
    HostOpen,
    /// Serving a direct or follower session.
    Session,
    /// Closing admission and draining owned sessions.
    Shutdown,
    /// Removing owned discovery state and releasing authority.
    Cleanup,
}

/// Error returned when a runtime value cannot be constructed safely.
#[derive(Debug)]
pub struct BuildError {
    kind: ErrorKind,
    message: &'static str,
    source: Option<BoxError>,
}

impl BuildError {
    pub(crate) const fn invalid(message: &'static str) -> Self {
        Self {
            kind: ErrorKind::InvalidConfiguration,
            message,
            source: None,
        }
    }

    pub(crate) fn invalid_with_source(
        message: &'static str,
        source: impl Error + Send + Sync + 'static,
    ) -> Self {
        Self {
            kind: ErrorKind::InvalidConfiguration,
            message,
            source: Some(Box::new(source)),
        }
    }

    /// Returns the stable category of this construction failure.
    #[must_use]
    pub const fn kind(&self) -> ErrorKind {
        self.kind
    }
}

impl fmt::Display for BuildError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.message)
    }
}

impl Error for BuildError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.source
            .as_deref()
            .map(|source| source as &(dyn Error + 'static))
    }
}

/// Error returned after serving has begun.
#[derive(Debug)]
pub struct ServeError {
    kind: ErrorKind,
    phase: Phase,
    message: &'static str,
    source: Option<BoxError>,
}

impl ServeError {
    pub(crate) const fn message(kind: ErrorKind, phase: Phase, message: &'static str) -> Self {
        Self {
            kind,
            phase,
            message,
            source: None,
        }
    }

    pub(crate) fn with_source(
        kind: ErrorKind,
        phase: Phase,
        message: &'static str,
        source: impl Error + Send + Sync + 'static,
    ) -> Self {
        Self {
            kind,
            phase,
            message,
            source: Some(Box::new(source)),
        }
    }

    /// Returns the stable failure category.
    #[must_use]
    pub const fn kind(&self) -> ErrorKind {
        self.kind
    }

    /// Returns the lifecycle phase where the failure occurred.
    #[must_use]
    pub const fn phase(&self) -> Phase {
        self.phase
    }
}

impl fmt::Display for ServeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.message)
    }
}

impl Error for ServeError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.source
            .as_deref()
            .map(|source| source as &(dyn Error + 'static))
    }
}
