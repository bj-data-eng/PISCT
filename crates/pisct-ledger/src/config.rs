use serde::{Deserialize, Serialize};

use crate::BuildError;

const FOUR_MEBIBYTES: usize = 4 * 1024 * 1024;

/// Semantic and operational bounds persisted by one ledger family.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LedgerLimits {
    max_ledgers_per_workspace: usize,
    max_defects_per_ledger: usize,
    max_columns_per_ledger: usize,
    max_batch_mutations: usize,
    max_document_bytes: usize,
    max_page_size: usize,
    mailbox_capacity: usize,
}

impl Default for LedgerLimits {
    fn default() -> Self {
        Self {
            max_ledgers_per_workspace: 4_096,
            max_defects_per_ledger: 1_000_000,
            max_columns_per_ledger: 256,
            max_batch_mutations: 1_024,
            max_document_bytes: FOUR_MEBIBYTES,
            max_page_size: 1_024,
            mailbox_capacity: 64,
        }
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
            mailbox_capacity,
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
            ("mailbox_capacity", self.mailbox_capacity),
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
        self.mailbox_capacity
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
