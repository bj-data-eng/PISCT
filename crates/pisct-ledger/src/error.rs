use std::{error::Error as StdError, fmt};

/// Crate-owned result type.
pub type Result<T> = std::result::Result<T, LedgerError>;

/// Stable failure classification.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ErrorKind {
    InvalidConfiguration,
    InvalidInput,
    NotFound,
    Stale,
    Conflict,
    ResourceLimit,
    InvalidTransition,
    CorruptState,
    Persistence,
    Contention,
    CommitOutcomeUnknown,
    Shutdown,
    Panic,
}

impl ErrorKind {
    /// Returns the stable snake-case identifier suitable for host DTOs.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InvalidConfiguration => "invalid_configuration",
            Self::InvalidInput => "invalid_input",
            Self::NotFound => "not_found",
            Self::Stale => "stale",
            Self::Conflict => "conflict",
            Self::ResourceLimit => "resource_limit",
            Self::InvalidTransition => "invalid_transition",
            Self::CorruptState => "corrupt_state",
            Self::Persistence => "persistence",
            Self::Contention => "contention",
            Self::CommitOutcomeUnknown => "commit_outcome_unknown",
            Self::Shutdown => "shutdown",
            Self::Panic => "panic",
        }
    }
}

impl fmt::Display for ErrorKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.as_str().fmt(formatter)
    }
}

/// Stable operation phase.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Phase {
    Construction,
    Admission,
    Normalize,
    Validate,
    Load,
    Persist,
    Query,
    Shutdown,
}

impl Phase {
    /// Returns the stable snake-case identifier suitable for host DTOs.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Construction => "construction",
            Self::Admission => "admission",
            Self::Normalize => "normalize",
            Self::Validate => "validate",
            Self::Load => "load",
            Self::Persist => "persist",
            Self::Query => "query",
            Self::Shutdown => "shutdown",
        }
    }
}

impl fmt::Display for Phase {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.as_str().fmt(formatter)
    }
}

/// Invalid owner configuration.
#[derive(Clone, Debug, Eq, PartialEq)]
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
        self.message.fmt(formatter)
    }
}

impl StdError for BuildError {}

/// Typed ledger failure with a stable kind and phase.
#[derive(Debug)]
pub struct LedgerError {
    kind: ErrorKind,
    phase: Phase,
    message: String,
    source: Option<Box<dyn StdError + Send + Sync>>,
}

impl LedgerError {
    pub(crate) fn message(kind: ErrorKind, phase: Phase, message: impl Into<String>) -> Self {
        Self {
            kind,
            phase,
            message: message.into(),
            source: None,
        }
    }

    pub(crate) fn with_source(
        kind: ErrorKind,
        phase: Phase,
        message: impl Into<String>,
        source: impl StdError + Send + Sync + 'static,
    ) -> Self {
        Self {
            kind,
            phase,
            message: message.into(),
            source: Some(Box::new(source)),
        }
    }

    #[must_use]
    pub const fn kind(&self) -> ErrorKind {
        self.kind
    }

    #[must_use]
    pub const fn phase(&self) -> Phase {
        self.phase
    }
}

impl fmt::Display for LedgerError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.message.fmt(formatter)
    }
}

impl StdError for LedgerError {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        self.source
            .as_deref()
            .map(|source| source as &(dyn StdError + 'static))
    }
}
