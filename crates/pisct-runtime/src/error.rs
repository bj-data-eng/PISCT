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
    /// Election or attach-only discovery could not reach an owner before its deadline.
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
    /// Supervising the complete owned serving task when no narrower phase can
    /// be proven after an unexpected task failure.
    Supervisor,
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
    /// Publishing the elected leader's authenticated loopback endpoint.
    Publication,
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
    secondary_source: Option<BoxError>,
}

impl ServeError {
    pub(crate) const fn message(kind: ErrorKind, phase: Phase, message: &'static str) -> Self {
        Self {
            kind,
            phase,
            message,
            source: None,
            secondary_source: None,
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
            secondary_source: None,
        }
    }

    pub(crate) fn with_secondary_source(
        primary: Option<Self>,
        kind: ErrorKind,
        phase: Phase,
        message: &'static str,
        secondary: impl Error + Send + Sync + 'static,
    ) -> Self {
        match primary {
            Some(primary) => Self {
                kind,
                phase,
                message,
                source: Some(Box::new(primary)),
                secondary_source: Some(Box::new(secondary)),
            },
            None => Self::with_source(kind, phase, message, secondary),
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

    /// Returns the secondary failure retained when cleanup or shutdown failed
    /// after an earlier operation failure.
    ///
    /// [`Error::source`] remains the primary failure chain. This accessor makes
    /// the independently originating cleanup failure available for inspection
    /// and downcasting without replacing the primary evidence.
    #[must_use]
    pub fn secondary_source(&self) -> Option<&(dyn Error + 'static)> {
        self.secondary_source
            .as_deref()
            .map(|source| source as &(dyn Error + 'static))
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

#[cfg(test)]
mod tests {
    use std::{error::Error, fmt};

    use super::{ErrorKind, Phase, ServeError};

    #[derive(Debug)]
    struct Primary;

    impl fmt::Display for Primary {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("primary")
        }
    }

    impl Error for Primary {}

    #[derive(Debug)]
    struct Secondary;

    impl fmt::Display for Secondary {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("secondary")
        }
    }

    impl Error for Secondary {}

    #[test]
    fn compound_failure_exposes_primary_and_secondary_sources() {
        let primary = ServeError::with_source(
            ErrorKind::Host,
            Phase::Session,
            "primary operation failed",
            Primary,
        );
        let compound = ServeError::with_secondary_source(
            Some(primary),
            ErrorKind::Shutdown,
            Phase::Shutdown,
            "cleanup also failed",
            Secondary,
        );

        let primary = compound
            .source()
            .and_then(|source| source.downcast_ref::<ServeError>())
            .expect("primary ServeError source");
        assert_eq!(primary.phase(), Phase::Session);
        assert!(
            primary
                .source()
                .is_some_and(|source| source.is::<Primary>())
        );
        assert!(
            compound
                .secondary_source()
                .is_some_and(|source| source.is::<Secondary>())
        );
    }
}
