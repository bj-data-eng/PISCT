use std::fmt;

/// Stable classification of a generation failure.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum GenerationErrorKind {
    /// An output limit was zero.
    InvalidLimit,
    /// Complete rendering would exceed the configured encoded-output limit.
    OutputLimit,
    /// The allocator could not grow the bounded output buffer.
    AllocationFailed,
    /// A core-produced snapshot omitted an exact document or referenced clause.
    SnapshotInconsistent,
}

/// Typed rendering error. Failures never contain partial generated output.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GenerationError {
    kind: GenerationErrorKind,
    limit: Option<usize>,
}

impl GenerationError {
    #[must_use]
    pub const fn kind(&self) -> GenerationErrorKind {
        self.kind
    }

    /// Returns the rejected limit for an invalid-limit or output-limit failure.
    #[must_use]
    pub const fn limit(&self) -> Option<usize> {
        self.limit
    }

    pub(crate) const fn invalid_limit() -> Self {
        Self {
            kind: GenerationErrorKind::InvalidLimit,
            limit: Some(0),
        }
    }

    pub(crate) const fn output_limit(limit: usize) -> Self {
        Self {
            kind: GenerationErrorKind::OutputLimit,
            limit: Some(limit),
        }
    }

    pub(crate) const fn allocation_failed() -> Self {
        Self {
            kind: GenerationErrorKind::AllocationFailed,
            limit: None,
        }
    }

    pub(crate) const fn snapshot_inconsistent() -> Self {
        Self {
            kind: GenerationErrorKind::SnapshotInconsistent,
            limit: None,
        }
    }
}

impl fmt::Display for GenerationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.kind {
            GenerationErrorKind::InvalidLimit => {
                formatter.write_str("generation output limit must be positive")
            }
            GenerationErrorKind::OutputLimit => write!(
                formatter,
                "generated Markdown exceeds the {}-byte output limit",
                self.limit.unwrap_or(0)
            ),
            GenerationErrorKind::AllocationFailed => {
                formatter.write_str("cannot allocate the generated Markdown buffer")
            }
            GenerationErrorKind::SnapshotInconsistent => formatter.write_str(
                "accepted generation snapshot omits a required immutable document or clause",
            ),
        }
    }
}

impl std::error::Error for GenerationError {}
