//! Construction-time configuration for one core owner.

use std::num::NonZeroUsize;

use crate::{BuildError, CoreLimits};

/// Non-persisted operational bound on one encoded immutable storage record.
///
/// Complete drafts and other aggregate records are not logical planning
/// documents. This bound is independent of per-document and review-package
/// limits, and may change when reopening the same database.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StorageRecordLimit(NonZeroUsize);

impl StorageRecordLimit {
    /// Constructs a positive encoded-byte bound.
    pub fn new(bytes: usize) -> Result<Self, BuildError> {
        NonZeroUsize::new(bytes)
            .map(Self)
            .ok_or_else(|| BuildError::invalid("storage record byte limit must be positive"))
    }

    /// Returns the maximum encoded bytes in one record.
    #[must_use]
    pub const fn get(self) -> usize {
        self.0.get()
    }
}

impl Default for StorageRecordLimit {
    fn default() -> Self {
        Self(NonZeroUsize::new(64 * 1024 * 1024).expect("default is positive"))
    }
}

/// Persisted domain limits and non-persisted operational settings for one owner.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CoreConfig {
    limits: CoreLimits,
    storage_record_limit: StorageRecordLimit,
}

impl CoreConfig {
    /// Constructs a configuration after validating every semantic and
    /// operational bound.
    pub fn new(limits: CoreLimits) -> Result<Self, BuildError> {
        limits.validate()?;
        Ok(Self {
            limits,
            storage_record_limit: StorageRecordLimit::default(),
        })
    }

    /// Returns the exact limits persisted as the storage contract.
    #[must_use]
    pub const fn limits(&self) -> &CoreLimits {
        &self.limits
    }

    /// Sets the independent encoded-record budget, defaulting to 64 MiB.
    ///
    /// This changes neither the persisted storage contract nor logical document
    /// or review limits. Existing records above the budget fail opening with
    /// `ResourceLimit`; no state is rewritten. The bound applies after encoding
    /// on writes and after database retrieval, but before decoding, on reads.
    #[must_use]
    pub const fn with_storage_record_limit(mut self, limit: StorageRecordLimit) -> Self {
        self.storage_record_limit = limit;
        self
    }

    /// Returns the non-persisted encoded-record budget for this owner.
    #[must_use]
    pub const fn storage_record_limit(&self) -> StorageRecordLimit {
        self.storage_record_limit
    }
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
