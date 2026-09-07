use std::{error::Error as StdError, fmt, path::PathBuf};

use crate::{DatabaseRevision, DocumentId, EntityAddress, EntityId, FactKey, Revision};

/// The crate-owned result type.
pub type Result<T> = std::result::Result<T, Error>;

/// Stable classification for failures at the persistence boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ErrorKind {
    /// The supplied database file path is unusable.
    InvalidPath,
    /// Local filesystem setup failed.
    Filesystem,
    /// The file is marked for another application.
    ForeignDatabase,
    /// The file uses a schema version this crate will not migrate.
    UnsupportedVersion,
    /// Required schema structure or stored invariants are corrupt.
    InvalidSchema,
    /// A required stored object does not exist.
    NotFound,
    /// A compare-and-swap precondition is stale.
    Stale,
    /// Existing state conflicts with the requested meaning.
    Conflict,
    /// A positive integer identity or revision range is exhausted.
    Exhausted,
    /// Turso rejected or could not complete an operation.
    Backend,
    /// Opening admission or native write contention; no successful commit is reported.
    Contention,
    /// Both an operation and its explicit rollback failed.
    Cleanup,
    /// A write commit returned without a knowable outcome.
    CommitOutcomeUnknown,
}

/// A backend failure whose concrete backend type stays private.
#[derive(Debug)]
pub struct BackendError {
    operation: &'static str,
    source: Box<dyn StdError + Send + Sync>,
}

impl BackendError {
    /// Returns the stable operation that reached the backend failure.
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
    OpenFile {
        path: PathBuf,
        source: std::io::Error,
    },
    ForeignPreparation,
    StaleSnapshot {
        expected: DatabaseRevision,
        actual: DatabaseRevision,
    },
    CommitRevisionExhausted,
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
    DocumentNotFound {
        document_id: DocumentId,
    },
    StaleDocumentRevision {
        document_id: DocumentId,
        expected: Revision,
        actual: Revision,
    },
    StoredFactProvenanceConflict {
        key: FactKey,
    },
    DocumentIdentityExists {
        document_id: DocumentId,
    },
    EntityAddressExists {
        address: EntityAddress,
        entity_id: EntityId,
    },
    DocumentIdentityExhausted,
    RevisionExhausted {
        document_id: DocumentId,
    },
    Backend(BackendError),
    Contention(BackendError),
    Cleanup {
        operation: Box<Error>,
        rollback: BackendError,
    },
    CommitOutcomeUnknown(BackendError),
}

impl Error {
    /// Returns a stable class without exposing the backend implementation.
    pub const fn kind(&self) -> ErrorKind {
        match self {
            Self::InvalidPath(_) => ErrorKind::InvalidPath,
            Self::CreateDirectory { .. } | Self::OpenFile { .. } => ErrorKind::Filesystem,
            Self::ForeignDatabase { .. } => ErrorKind::ForeignDatabase,
            Self::UnsupportedVersion { .. } => ErrorKind::UnsupportedVersion,
            Self::InvalidSchema { .. } => ErrorKind::InvalidSchema,
            Self::DocumentNotFound { .. } => ErrorKind::NotFound,
            Self::StaleDocumentRevision { .. } | Self::StaleSnapshot { .. } => ErrorKind::Stale,
            Self::StoredFactProvenanceConflict { .. }
            | Self::DocumentIdentityExists { .. }
            | Self::EntityAddressExists { .. }
            | Self::ForeignPreparation => ErrorKind::Conflict,
            Self::DocumentIdentityExhausted
            | Self::RevisionExhausted { .. }
            | Self::CommitRevisionExhausted => ErrorKind::Exhausted,
            Self::Backend(_) => ErrorKind::Backend,
            Self::Contention(_) => ErrorKind::Contention,
            Self::Cleanup { .. } => ErrorKind::Cleanup,
            Self::CommitOutcomeUnknown(_) => ErrorKind::CommitOutcomeUnknown,
        }
    }

    pub(crate) fn backend(operation: &'static str, source: turso::Error) -> Self {
        if matches!(
            source,
            turso::Error::Busy(_) | turso::Error::BusySnapshot(_)
        ) {
            Self::Contention(BackendError::new(operation, source))
        } else {
            Self::Backend(BackendError::new(operation, source))
        }
    }

    pub(crate) fn invalid_schema(object: impl Into<String>, reason: impl Into<String>) -> Self {
        Self::InvalidSchema {
            object: object.into(),
            reason: reason.into(),
        }
    }

    pub(crate) fn invalid_stored_identity(object: &'static str, value: i64) -> Self {
        Self::invalid_schema(object, format!("stored identity {value} is not positive"))
    }

    pub(crate) const fn document_not_found(document_id: DocumentId) -> Self {
        Self::DocumentNotFound { document_id }
    }

    pub(crate) const fn stale_document_revision(
        document_id: DocumentId,
        expected: Revision,
        actual: Revision,
    ) -> Self {
        Self::StaleDocumentRevision {
            document_id,
            expected,
            actual,
        }
    }

    pub(crate) const fn stored_fact_provenance_conflict(key: FactKey) -> Self {
        Self::StoredFactProvenanceConflict { key }
    }

    pub(crate) const fn document_identity_exists(document_id: DocumentId) -> Self {
        Self::DocumentIdentityExists { document_id }
    }

    pub(crate) const fn entity_address_exists(address: EntityAddress, entity_id: EntityId) -> Self {
        Self::EntityAddressExists { address, entity_id }
    }

    pub(crate) const fn revision_exhausted(document_id: DocumentId) -> Self {
        Self::RevisionExhausted { document_id }
    }

    pub(crate) const fn document_identity_exhausted() -> Self {
        Self::DocumentIdentityExhausted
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
            Self::OpenFile { path, source } => write!(
                formatter,
                "cannot open existing database {}: {source}",
                path.display()
            ),
            Self::ForeignPreparation => {
                formatter.write_str("write preparation belongs to another database owner")
            }
            Self::StaleSnapshot { expected, actual } => write!(
                formatter,
                "database commit revision is {}, not captured {}",
                actual.get(),
                expected.get()
            ),
            Self::CommitRevisionExhausted => {
                formatter.write_str("database exhausted its commit revision range")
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
            Self::DocumentNotFound { document_id } => {
                write!(formatter, "document {document_id} does not exist")
            }
            Self::StaleDocumentRevision {
                document_id,
                expected,
                actual,
            } => write!(
                formatter,
                "document {document_id} is at revision {actual}, not expected revision {expected}"
            ),
            Self::StoredFactProvenanceConflict { key } => write!(
                formatter,
                "fact in relation `{}` with a {}-byte tuple already has different provenance",
                key.relation(),
                key.tuple().as_bytes().len()
            ),
            Self::DocumentIdentityExists { document_id } => write!(
                formatter,
                "document {document_id} already has a different initial body"
            ),
            Self::EntityAddressExists { address, entity_id } => write!(
                formatter,
                "a {}-byte entity address already belongs to entity {entity_id}",
                address.as_bytes().len()
            ),
            Self::RevisionExhausted { document_id } => {
                write!(
                    formatter,
                    "document {document_id} exhausted its revision range"
                )
            }
            Self::DocumentIdentityExhausted => {
                formatter.write_str("database exhausted its document identity range")
            }
            Self::Backend(error) => error.fmt(formatter),
            Self::Contention(error) => write!(formatter, "database contention: {error}"),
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
            Self::Backend(error) | Self::Contention(error) | Self::CommitOutcomeUnknown(error) => {
                Some(error)
            }
            Self::Cleanup { operation, .. } => Some(operation.as_ref()),
            Self::CreateDirectory { source, .. } | Self::OpenFile { source, .. } => Some(source),
            Self::InvalidPath(_)
            | Self::ForeignDatabase { .. }
            | Self::UnsupportedVersion { .. }
            | Self::InvalidSchema { .. }
            | Self::DocumentNotFound { .. }
            | Self::StaleDocumentRevision { .. }
            | Self::StoredFactProvenanceConflict { .. }
            | Self::DocumentIdentityExists { .. }
            | Self::EntityAddressExists { .. }
            | Self::DocumentIdentityExhausted
            | Self::RevisionExhausted { .. }
            | Self::ForeignPreparation
            | Self::StaleSnapshot { .. }
            | Self::CommitRevisionExhausted => None,
        }
    }
}
