use std::{fmt, num::NonZeroUsize};

/// Positive response-frame and concurrent-request bounds.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ClientLimits {
    pub(super) frame: NonZeroUsize,
    pub(super) calls: NonZeroUsize,
}

impl ClientLimits {
    /// Validate limits; the frame limit excludes its newline delimiter.
    pub fn new(
        max_frame_bytes: usize,
        max_in_flight_calls: usize,
    ) -> Result<Self, ClientBuildError> {
        let frame = NonZeroUsize::new(max_frame_bytes)
            .ok_or(ClientBuildError("response frame limit must be positive"))?;
        let calls = NonZeroUsize::new(max_in_flight_calls)
            .ok_or(ClientBuildError("in-flight call limit must be positive"))?;
        if !crate::config::concurrency_within_runtime_capacity(calls) {
            return Err(ClientBuildError(
                "in-flight call limit exceeds runtime capacity",
            ));
        }
        Ok(Self { frame, calls })
    }

    /// Maximum bytes in one incoming protocol frame, before its newline.
    #[must_use]
    pub fn max_frame_bytes(self) -> usize {
        self.frame.get()
    }

    /// Maximum concurrent admitted tool calls; additional calls are not queued.
    #[must_use]
    pub fn max_in_flight_calls(self) -> usize {
        self.calls.get()
    }
}

impl Default for ClientLimits {
    fn default() -> Self {
        Self {
            frame: NonZeroUsize::new(2 * 1024 * 1024).expect("positive default"),
            calls: NonZeroUsize::new(32).expect("positive default"),
        }
    }
}

/// Self-reported identity and operational limits. No capabilities are advertised.
#[derive(Clone, Debug)]
pub struct ClientConfig {
    pub(super) name: String,
    pub(super) version: String,
    pub(super) limits: ClientLimits,
}

impl ClientConfig {
    /// Construct nonblank, single-line client identity metadata.
    pub fn new(
        name: impl Into<String>,
        version: impl Into<String>,
    ) -> Result<Self, ClientBuildError> {
        let name = name.into();
        let version = version.into();
        if [&name, &version]
            .into_iter()
            .any(|value| value.trim().is_empty() || value.chars().any(char::is_control))
        {
            return Err(ClientBuildError(
                "client identity must be nonblank and contain no control characters",
            ));
        }
        Ok(Self {
            name,
            version,
            limits: ClientLimits::default(),
        })
    }

    /// Replace validated operational bounds.
    #[must_use]
    pub fn with_limits(mut self, limits: ClientLimits) -> Self {
        self.limits = limits;
        self
    }
}

/// Invalid construction of a client configuration.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClientBuildError(&'static str);

impl fmt::Display for ClientBuildError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for ClientBuildError {}
