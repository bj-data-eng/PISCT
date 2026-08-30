use std::{error::Error as StdError, fmt, path::PathBuf};

pub type Result<T> = std::result::Result<T, Error>;

/// Stable classification for failures at the persistence boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ErrorKind {
    InvalidPath,
    Filesystem,
    ForeignDatabase,
    UnsupportedVersion,
    InvalidSchema,
    Backend,
    Cleanup,
    CommitOutcomeUnknown,
}

/// A backend failure whose concrete backend type stays private.
#[derive(Debug)]
pub struct BackendError {
    operation: &'static str,
    source: Box<dyn StdError + Send + Sync>,
}

impl BackendError {
    pub fn operation(&self) -> &'static str {
        self.operation
    }

    pub(crate) fn new(
        operation: &'static str,
        source: impl StdError + Send + Sync + 'static,
    ) -> Self {
        Self {
            operation,
            source: Box::new(source),
        }
    }
}

impl fmt::Display for BackendError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} failed: {}", self.operation, self.source)
    }
}

impl StdError for BackendError {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        Some(self.source.as_ref())
    }
}

/// A failure owned and classified by `pisct-db`.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    InvalidPath(PathBuf),
    CreateDirectory {
        path: PathBuf,
        source: std::io::Error,
    },
    ForeignDatabase {
        found_application_id: i64,
    },
    UnsupportedVersion {
        found: i64,
        supported: u32,
    },
    InvalidSchema {
        object: String,
        reason: String,
    },
    Backend(BackendError),
    Cleanup {
        operation: Box<Error>,
        rollback: BackendError,
    },
    CommitOutcomeUnknown(BackendError),
}

impl Error {
    pub const fn kind(&self) -> ErrorKind {
        match self {
            Self::InvalidPath(_) => ErrorKind::InvalidPath,
            Self::CreateDirectory { .. } => ErrorKind::Filesystem,
            Self::ForeignDatabase { .. } => ErrorKind::ForeignDatabase,
            Self::UnsupportedVersion { .. } => ErrorKind::UnsupportedVersion,
            Self::InvalidSchema { .. } => ErrorKind::InvalidSchema,
            Self::Backend(_) => ErrorKind::Backend,
            Self::Cleanup { .. } => ErrorKind::Cleanup,
            Self::CommitOutcomeUnknown(_) => ErrorKind::CommitOutcomeUnknown,
        }
    }

    pub(crate) fn backend(operation: &'static str, source: turso::Error) -> Self {
        Self::Backend(BackendError::new(operation, source))
    }

    pub(crate) fn invalid_schema(object: impl Into<String>, reason: impl Into<String>) -> Self {
        Self::InvalidSchema {
            object: object.into(),
            reason: reason.into(),
        }
    }

    pub(crate) fn cleanup(operation: Self, rollback: turso::Error) -> Self {
        Self::Cleanup {
            operation: Box::new(operation),
            rollback: BackendError::new("roll back transaction", rollback),
        }
    }

    pub(crate) fn commit_unknown(source: turso::Error) -> Self {
        Self::CommitOutcomeUnknown(BackendError::new("commit write transaction", source))
    }
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPath(path) => write!(
                formatter,
                "database path must be a nonempty UTF-8 file path: {}",
                path.display()
            ),
            Self::CreateDirectory { path, source } => {
                write!(formatter, "cannot create {}: {source}", path.display())
            }
            Self::ForeignDatabase {
                found_application_id,
            } => write!(
                formatter,
                "database belongs to another application (application_id {found_application_id})"
            ),
            Self::UnsupportedVersion { found, supported } => write!(
                formatter,
                "database schema version {found} is unsupported; this binary supports {supported}"
            ),
            Self::InvalidSchema { object, reason } => {
                write!(
                    formatter,
                    "database schema object '{object}' is invalid: {reason}"
                )
            }
            Self::Backend(error) => error.fmt(formatter),
            Self::Cleanup {
                operation,
                rollback,
            } => write!(
                formatter,
                "{operation}; transaction cleanup also failed: {rollback}"
            ),
            Self::CommitOutcomeUnknown(error) => {
                write!(formatter, "write outcome is unknown because {error}")
            }
        }
    }
}

impl StdError for Error {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match self {
            Self::Backend(error) | Self::CommitOutcomeUnknown(error) => Some(error),
            Self::Cleanup { operation, .. } => Some(operation.as_ref()),
            Self::CreateDirectory { source, .. } => Some(source),
            Self::InvalidPath(_)
            | Self::ForeignDatabase { .. }
            | Self::UnsupportedVersion { .. }
            | Self::InvalidSchema { .. } => None,
        }
    }
}
