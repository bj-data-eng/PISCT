use std::num::NonZeroUsize;

use serde::{Deserialize, Serialize};

use crate::BuildError;

const FOUR_MEBIBYTES: usize = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(transparent)]
struct MailboxCapacity(NonZeroUsize);

impl MailboxCapacity {
    fn new(value: usize) -> std::result::Result<Self, BuildError> {
        let value = NonZeroUsize::new(value)
            .ok_or_else(|| BuildError::invalid("mailbox_capacity must be positive"))?;
        if value.get() > tokio::sync::Semaphore::MAX_PERMITS {
            return Err(BuildError::invalid(format!(
                "mailbox_capacity must not exceed {}",
                tokio::sync::Semaphore::MAX_PERMITS
            )));
        }
        Ok(Self(value))
    }

    const fn get(self) -> usize {
        self.0.get()
    }
}

/// Semantic and operational bounds persisted by one ledger family.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "LedgerLimitsWire")]
pub struct LedgerLimits {
    max_ledgers_per_workspace: usize,
    max_defects_per_ledger: usize,
    max_columns_per_ledger: usize,
    max_batch_mutations: usize,
    max_document_bytes: usize,
    max_page_size: usize,
    mailbox_capacity: MailboxCapacity,
}

impl Default for LedgerLimits {
    fn default() -> Self {
        Self::new(4_096, 1_000_000, 256, 1_024, FOUR_MEBIBYTES, 1_024, 64)
            .expect("default ledger limits satisfy the owner bounds")
    }
}

impl LedgerLimits {
    pub fn new(
        max_ledgers_per_workspace: usize,
        max_defects_per_ledger: usize,
        max_columns_per_ledger: usize,
        max_batch_mutations: usize,
        max_document_bytes: usize,
        max_page_size: usize,
        mailbox_capacity: usize,
    ) -> std::result::Result<Self, BuildError> {
        let limits = Self {
            max_ledgers_per_workspace,
            max_defects_per_ledger,
            max_columns_per_ledger,
            max_batch_mutations,
            max_document_bytes,
            max_page_size,
            mailbox_capacity: MailboxCapacity::new(mailbox_capacity)?,
        };
        limits.validate()?;
        Ok(limits)
    }

    pub(crate) fn validate(&self) -> std::result::Result<(), BuildError> {
        let fields = [
            ("max_ledgers_per_workspace", self.max_ledgers_per_workspace),
            ("max_defects_per_ledger", self.max_defects_per_ledger),
            ("max_columns_per_ledger", self.max_columns_per_ledger),
            ("max_batch_mutations", self.max_batch_mutations),
            ("max_document_bytes", self.max_document_bytes),
            ("max_page_size", self.max_page_size),
        ];
        if let Some((name, _)) = fields.into_iter().find(|(_, value)| *value == 0) {
            return Err(BuildError::invalid(format!("{name} must be positive")));
        }
        Ok(())
    }

    pub const fn max_ledgers_per_workspace(&self) -> usize {
        self.max_ledgers_per_workspace
    }
    pub const fn max_defects_per_ledger(&self) -> usize {
        self.max_defects_per_ledger
    }
    pub const fn max_columns_per_ledger(&self) -> usize {
        self.max_columns_per_ledger
    }
    pub const fn max_batch_mutations(&self) -> usize {
        self.max_batch_mutations
    }
    pub const fn max_document_bytes(&self) -> usize {
        self.max_document_bytes
    }
    pub const fn max_page_size(&self) -> usize {
        self.max_page_size
    }
    pub const fn mailbox_capacity(&self) -> usize {
        self.mailbox_capacity.get()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LedgerLimitsWire {
    max_ledgers_per_workspace: usize,
    max_defects_per_ledger: usize,
    max_columns_per_ledger: usize,
    max_batch_mutations: usize,
    max_document_bytes: usize,
    max_page_size: usize,
    mailbox_capacity: usize,
}

impl TryFrom<LedgerLimitsWire> for LedgerLimits {
    type Error = BuildError;

    fn try_from(value: LedgerLimitsWire) -> std::result::Result<Self, Self::Error> {
        Self::new(
            value.max_ledgers_per_workspace,
            value.max_defects_per_ledger,
            value.max_columns_per_ledger,
            value.max_batch_mutations,
            value.max_document_bytes,
            value.max_page_size,
            value.mailbox_capacity,
        )
    }
}

/// Immutable configuration for one ledger owner.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LedgerConfig {
    limits: LedgerLimits,
}

impl LedgerConfig {
    pub fn new(limits: LedgerLimits) -> std::result::Result<Self, BuildError> {
        limits.validate()?;
        Ok(Self { limits })
    }

    pub const fn limits(&self) -> &LedgerLimits {
        &self.limits
    }
}
