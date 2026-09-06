use std::{fmt, num::NonZeroUsize};

const DEFAULT_MAX_FRAME_BYTES: usize = 2 * 1024 * 1024;

const DEFAULT_MAX_CONCURRENT_CALLS: usize = 32;

/// Self-reported server identity included in protocol responses.
///
/// Identity is descriptive only. Clients must not treat it as an authority or
/// security boundary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerIdentity {
    name: String,
    version: String,
}

impl ServerIdentity {
    /// Creates an identity with a non-blank name and version.
    pub fn new(name: impl Into<String>, version: impl Into<String>) -> Result<Self, BuildError> {
        let name = name.into();
        require_non_blank_identity_field("name", &name)?;

        let version = version.into();
        require_non_blank_identity_field("version", &version)?;

        Ok(Self { name, version })
    }

    /// Returns the server's programmatic name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Returns the server implementation version.
    pub fn version(&self) -> &str {
        &self.version
    }
}

/// Resource limits enforced by the server runtime.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ServerLimits {
    max_frame_bytes: NonZeroUsize,
    max_concurrent_calls: NonZeroUsize,
}

impl ServerLimits {
    /// Creates positive input-frame and tool-concurrency limits.
    pub fn new(max_frame_bytes: usize, max_concurrent_calls: usize) -> Result<Self, BuildError> {
        let max_frame_bytes = NonZeroUsize::new(max_frame_bytes).ok_or(BuildError::ZeroLimit {
            limit: "max_frame_bytes",
        })?;
        let max_concurrent_calls =
            NonZeroUsize::new(max_concurrent_calls).ok_or(BuildError::ZeroLimit {
                limit: "max_concurrent_calls",
            })?;
        if !concurrency_within_runtime_capacity(max_concurrent_calls) {
            return Err(BuildError::ConcurrencyLimitExceedsRuntimeCapacity {
                configured: max_concurrent_calls.get(),
                maximum: tokio::sync::Semaphore::MAX_PERMITS,
            });
        }

        Ok(Self {
            max_frame_bytes,
            max_concurrent_calls,
        })
    }

    /// Returns the maximum number of bytes allowed before a newline.
    pub const fn max_frame_bytes(self) -> usize {
        self.max_frame_bytes.get()
    }

    /// Returns the maximum number of concurrently running tool calls.
    pub const fn max_concurrent_calls(self) -> usize {
        self.max_concurrent_calls.get()
    }

    pub(crate) const fn frame_limit(self) -> NonZeroUsize {
        self.max_frame_bytes
    }
}

impl Default for ServerLimits {
    fn default() -> Self {
        Self {
            max_frame_bytes: NonZeroUsize::new(DEFAULT_MAX_FRAME_BYTES)
                .expect("the default frame limit is positive"),
            max_concurrent_calls: NonZeroUsize::new(DEFAULT_MAX_CONCURRENT_CALLS)
                .expect("the default concurrency limit is positive"),
        }
    }
}

/// Immutable configuration shared by a bound server and its catalog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerConfig {
    identity: ServerIdentity,
    limits: ServerLimits,
    instructions: Option<String>,
}

impl ServerConfig {
    /// Creates a configuration with the default resource limits and no
    /// natural-language instructions.
    pub fn new(identity: ServerIdentity) -> Self {
        Self {
            identity,
            limits: ServerLimits::default(),
            instructions: None,
        }
    }

    /// Replaces the resource limits.
    #[must_use]
    pub fn with_limits(mut self, limits: ServerLimits) -> Self {
        self.limits = limits;
        self
    }

    /// Adds non-blank natural-language usage instructions.
    pub fn with_instructions(
        mut self,
        instructions: impl Into<String>,
    ) -> Result<Self, BuildError> {
        let instructions = instructions.into();
        if instructions.trim().is_empty() {
            return Err(BuildError::EmptyInstructions);
        }
        self.instructions = Some(instructions);
        Ok(self)
    }

    /// Returns the descriptive server identity.
    pub const fn identity(&self) -> &ServerIdentity {
        &self.identity
    }

    /// Returns the runtime resource limits.
    pub const fn limits(&self) -> ServerLimits {
        self.limits
    }

    /// Returns optional natural-language usage instructions.
    pub fn instructions(&self) -> Option<&str> {
        self.instructions.as_deref()
    }
}

/// A failure detected while constructing a server and its immutable catalog.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum BuildError {
    /// A required server identity field contains no non-whitespace characters.
    EmptyIdentityField {
        /// The invalid field.
        field: &'static str,
    },
    /// Natural-language server instructions contain no non-whitespace
    /// characters.
    EmptyInstructions,
    /// A resource limit was configured as zero.
    ZeroLimit {
        /// The invalid limit.
        limit: &'static str,
    },
    /// The tool-concurrency limit exceeds the server runtime's capacity.
    ConcurrencyLimitExceedsRuntimeCapacity {
        /// The rejected tool-concurrency limit.
        configured: usize,
        /// The largest tool-concurrency limit supported by the runtime.
        maximum: usize,
    },
    /// A catalog supplied an invalid tool name.
    InvalidToolName {
        /// The invalid statically declared name.
        tool: &'static str,
    },
    /// A catalog supplied the same tool name more than once.
    DuplicateToolName {
        /// The repeated statically declared name.
        tool: &'static str,
    },
    /// A catalog supplied contradictory tool policy hints.
    ContradictoryToolPolicy {
        /// The tool with contradictory hints.
        tool: &'static str,
    },
    /// A tool input schema does not have the object root required by MCP.
    InvalidInputSchema {
        /// The statically declared tool name.
        tool: &'static str,
        /// The schema validator's diagnostic.
        reason: String,
    },
}

impl fmt::Display for BuildError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyIdentityField { field } => {
                write!(
                    formatter,
                    "server identity field `{field}` must not be blank"
                )
            }
            Self::EmptyInstructions => formatter.write_str("server instructions must not be blank"),
            Self::ZeroLimit { limit } => {
                write!(
                    formatter,
                    "server limit `{limit}` must be greater than zero"
                )
            }
            Self::ConcurrencyLimitExceedsRuntimeCapacity {
                configured,
                maximum,
            } => {
                write!(
                    formatter,
                    "server limit `max_concurrent_calls` ({configured}) exceeds runtime capacity ({maximum})"
                )
            }
            Self::InvalidToolName { tool } => {
                write!(formatter, "catalog contains invalid tool name `{tool}`")
            }
            Self::DuplicateToolName { tool } => {
                write!(formatter, "catalog contains duplicate tool name `{tool}`")
            }
            Self::ContradictoryToolPolicy { tool } => {
                write!(formatter, "tool `{tool}` has contradictory policy hints")
            }
            Self::InvalidInputSchema { tool, reason } => {
                write!(
                    formatter,
                    "invalid input schema for tool `{tool}`: {reason}"
                )
            }
        }
    }
}

impl std::error::Error for BuildError {}

pub(crate) fn concurrency_within_runtime_capacity(limit: NonZeroUsize) -> bool {
    limit.get() <= tokio::sync::Semaphore::MAX_PERMITS
}

fn require_non_blank_identity_field(field: &'static str, value: &str) -> Result<(), BuildError> {
    if value.trim().is_empty() {
        Err(BuildError::EmptyIdentityField { field })
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_requires_a_name_and_version() {
        assert_eq!(
            ServerIdentity::new(" \t", "1.0.0"),
            Err(BuildError::EmptyIdentityField { field: "name" })
        );
        assert_eq!(
            ServerIdentity::new("example", "\n"),
            Err(BuildError::EmptyIdentityField { field: "version" })
        );
    }

    #[test]
    fn limits_require_positive_values() {
        assert_eq!(
            ServerLimits::new(0, 1),
            Err(BuildError::ZeroLimit {
                limit: "max_frame_bytes"
            })
        );
        assert_eq!(
            ServerLimits::new(1, 0),
            Err(BuildError::ZeroLimit {
                limit: "max_concurrent_calls"
            })
        );
    }

    #[test]
    fn concurrency_limit_rejects_values_above_the_runtime_capacity() {
        let maximum = tokio::sync::Semaphore::MAX_PERMITS;

        assert!(ServerLimits::new(1, maximum).is_ok());
        for configured in [maximum + 1, usize::MAX] {
            let expected = BuildError::ConcurrencyLimitExceedsRuntimeCapacity {
                configured,
                maximum,
            };
            let error = ServerLimits::new(1, configured).expect_err("capacity must be rejected");

            assert_eq!(error, expected);
            assert_eq!(
                error.to_string(),
                format!(
                    "server limit `max_concurrent_calls` ({configured}) exceeds runtime capacity ({maximum})"
                )
            );
        }
    }

    #[test]
    fn config_preserves_owned_values() {
        let identity = ServerIdentity::new("example", "1.2.3").expect("valid identity");
        let limits = ServerLimits::new(4096, 3).expect("valid limits");
        let config = ServerConfig::new(identity)
            .with_limits(limits)
            .with_instructions("Call the lookup tool first.")
            .expect("valid instructions");

        assert_eq!(config.identity().name(), "example");
        assert_eq!(config.identity().version(), "1.2.3");
        assert_eq!(config.limits().max_frame_bytes(), 4096);
        assert_eq!(config.limits().max_concurrent_calls(), 3);
        assert_eq!(config.instructions(), Some("Call the lookup tool first."));
    }

    #[test]
    fn config_rejects_blank_instructions() {
        let identity = ServerIdentity::new("example", "1.2.3").expect("valid identity");
        assert_eq!(
            ServerConfig::new(identity).with_instructions("  \n"),
            Err(BuildError::EmptyInstructions)
        );
    }
}
