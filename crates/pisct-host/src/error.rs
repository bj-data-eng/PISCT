use std::{error::Error, fmt};

type BoxError = Box<dyn Error + Send + Sync + 'static>;

/// Stable class of composition-host failure.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ErrorKind {
    InvalidConfiguration,
    Persistence,
    Core,
    Ledger,
    Protocol,
    Runtime,
    Shutdown,
    Internal,
}

/// Stable phase in which host composition failed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Phase {
    Construction,
    Election,
    Session,
    Tool,
    Shutdown,
}

/// Typed failure at the host composition boundary.
#[derive(Debug)]
pub struct HostError {
    kind: ErrorKind,
    phase: Phase,
    message: String,
    source: Option<BoxError>,
}

impl HostError {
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
            source: Some(Box::new(source)),
        }
    }

    pub(crate) fn configuration(source: impl Error + Send + Sync + 'static) -> Self {
        Self::with_source(
            ErrorKind::InvalidConfiguration,
            Phase::Construction,
            "invalid PISCT host configuration",
            source,
        )
    }

    pub(crate) fn aggregate(mut failures: Vec<Self>) -> Self {
        debug_assert!(!failures.is_empty());
        if failures.len() == 1 {
            return failures.pop().expect("one aggregate failure exists");
        }
        let kind = failures[0].kind;
        let primary = failures[0].to_string();
        let secondary = failures.len() - 1;
        Self {
            kind,
            phase: Phase::Shutdown,
            message: format!("{primary}; {secondary} secondary shutdown failure(s) retained"),
            source: Some(Box::new(HostFailureSet { failures })),
        }
    }

    /// Returns the stable failure class.
    #[must_use]
    pub const fn kind(&self) -> ErrorKind {
        self.kind
    }

    /// Returns the host phase in which the failure occurred.
    #[must_use]
    pub const fn phase(&self) -> Phase {
        self.phase
    }
}

#[derive(Debug)]
struct HostFailureSet {
    failures: Vec<HostError>,
}

impl fmt::Display for HostFailureSet {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, failure) in self.failures.iter().enumerate() {
            if index > 0 {
                formatter.write_str("; ")?;
            }
            write!(formatter, "{}: {failure}", index + 1)?;
        }
        Ok(())
    }
}

impl Error for HostFailureSet {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.failures.first().map(|error| error as &dyn Error)
    }
}

impl fmt::Display for HostError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl Error for HostError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.source
            .as_deref()
            .map(|source| source as &(dyn Error + 'static))
    }
}

/// Result returned by the composition host.
pub type Result<T> = std::result::Result<T, HostError>;
