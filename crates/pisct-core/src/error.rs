use std::{error::Error, fmt, sync::Arc};

use serde::{Deserialize, Serialize};

type BoxError = Box<dyn Error + Send + Sync + 'static>;
type SharedError = Arc<dyn Error + Send + Sync + 'static>;

/// Stable classification for failures at the coordination-domain boundary.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[non_exhaustive]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    /// A construction-time setting violates a core invariant.
    InvalidConfiguration,
    /// Caller-authored data is intrinsically invalid or noncanonical.
    InvalidInput,
    /// An exact immutable identity could not be found.
    NotFound,
    /// The requested identity already has a different meaning.
    Conflict,
    /// An expected revision or accepted basis is no longer current.
    Stale,
    /// The requested state transition is not currently permitted.
    InvalidTransition,
    /// A configured semantic or operational bound was exceeded.
    ResourceLimit,
    /// The persisted domain family or requested capability is unsupported.
    Unsupported,
    /// A required owned resource is temporarily unavailable.
    Unavailable,
    /// Persisted authoritative state is malformed or contradictory.
    CorruptState,
    /// The persistence boundary failed before a commit could succeed.
    Persistence,
    /// Persistence may have committed even though acknowledgement was lost.
    CommitOutcomeUnknown,
    /// Passive repository observation or evidence derivation failed.
    Repository,
    /// The caller stopped waiting before an operation was admitted.
    Cancelled,
    /// Admission is closed because owned shutdown has begun.
    Shutdown,
    /// An owned core task panicked.
    Panic,
}

/// Stable phase in which a core failure occurred.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[non_exhaustive]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// Validating construction-time configuration and dependencies.
    Construction,
    /// Admitting a command to the owned FIFO mailbox.
    Admission,
    /// Loading authoritative facts and immutable documents.
    Load,
    /// Decoding the versioned core persistence representation.
    Decode,
    /// Normalizing an authored command or public value.
    Normalize,
    /// Applying input deltas and deriving rules in memory.
    Derive,
    /// Checking intrinsic and contextual transition invariants.
    Validate,
    /// Committing authoritative facts, documents, and epoch guards.
    Persist,
    /// Resolving an unknown commit outcome against authoritative state.
    Reconcile,
    /// Drafting, publishing, reviewing, or confirming planning.
    Planning,
    /// Opening or submitting a read-only review.
    Review,
    /// Opening, returning, interrupting, or submitting a role attempt.
    Attempt,
    /// Checking out or submitting an external effect.
    Effect,
    /// Inspecting, attaching, or adopting passive Git evidence.
    Repository,
    /// Reading an immutable or derived projection.
    Query,
    /// Closing admission and draining owned work.
    Shutdown,
}

/// Failure to construct a valid core configuration or owned runtime.
#[derive(Debug)]
pub struct BuildError {
    kind: ErrorKind,
    phase: Phase,
    message: String,
    source: Option<BoxError>,
}

impl BuildError {
    pub(crate) fn invalid(message: impl Into<String>) -> Self {
        Self {
            kind: ErrorKind::InvalidConfiguration,
            phase: Phase::Construction,
            message: message.into(),
            source: None,
        }
    }

    /// Returns the stable failure classification.
    #[must_use]
    pub const fn kind(&self) -> ErrorKind {
        self.kind
    }

    /// Returns the stable construction phase.
    #[must_use]
    pub const fn phase(&self) -> Phase {
        self.phase
    }
}

impl fmt::Display for BuildError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl Error for BuildError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.source
            .as_deref()
            .map(|source| source as &(dyn Error + 'static))
    }
}

/// Typed failure returned by a core command or query.
#[derive(Clone, Debug)]
pub struct CoreError {
    kind: ErrorKind,
    phase: Phase,
    message: String,
    source: Option<SharedError>,
}

impl CoreError {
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
        source: impl Error + Send + Sync + 'static,
    ) -> Self {
        Self {
            kind,
            phase,
            message: message.into(),
            source: Some(Arc::new(source)),
        }
    }

    /// Returns the stable failure classification.
    #[must_use]
    pub const fn kind(&self) -> ErrorKind {
        self.kind
    }

    /// Returns the operation phase in which the failure occurred.
    #[must_use]
    pub const fn phase(&self) -> Phase {
        self.phase
    }
}

impl fmt::Display for CoreError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl Error for CoreError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.source
            .as_deref()
            .map(|source| source as &(dyn Error + 'static))
    }
}

/// Result returned by a core command or query.
pub type Result<T> = std::result::Result<T, CoreError>;

#[cfg(test)]
mod tests {
    use super::{BuildError, CoreError, ErrorKind, Phase};

    #[test]
    fn errors_retain_stable_classification_and_phase() {
        let build = BuildError::invalid("invalid limits");
        assert_eq!(build.kind(), ErrorKind::InvalidConfiguration);
        assert_eq!(build.phase(), Phase::Construction);

        let core = CoreError::message(ErrorKind::Persistence, Phase::Persist, "write failed");
        assert_eq!(core.kind(), ErrorKind::Persistence);
        assert_eq!(core.phase(), Phase::Persist);
    }

    #[test]
    fn stable_enums_use_canonical_wire_names() {
        assert_eq!(
            serde_json::to_string(&ErrorKind::CommitOutcomeUnknown).expect("serialize"),
            "\"commit_outcome_unknown\""
        );
        assert_eq!(
            serde_json::from_str::<Phase>("\"planning\"").expect("deserialize"),
            Phase::Planning
        );
    }
}
