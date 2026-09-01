//! Construction-time configuration for one core owner.

use crate::{BuildError, CoreLimits};

/// Immutable configuration shared by one core database family.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CoreConfig {
    limits: CoreLimits,
}

impl CoreConfig {
    /// Constructs a configuration after validating every semantic and
    /// operational bound.
    pub fn new(limits: CoreLimits) -> Result<Self, BuildError> {
        limits.validate()?;
        Ok(Self { limits })
    }

    /// Returns the exact limits persisted as the storage contract.
    #[must_use]
    pub const fn limits(&self) -> &CoreLimits {
        &self.limits
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_uses_the_default_storage_contract() {
        let config = CoreConfig::default();
        assert_eq!(config.limits(), &CoreLimits::default());
    }
}
