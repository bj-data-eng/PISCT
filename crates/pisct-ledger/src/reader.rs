use pisct_db::Snapshot;

use crate::{
    LedgerConfig, LedgerLimits, NavigationQuery, NavigationResult, Query, QueryResult, Result,
    store::Authority,
};

/// Read-only ledger projections reconstructed from one immutable database
/// snapshot. No database, initialization, or mutation capability is retained.
///
/// ```compile_fail
/// fn cannot_mutate(reader: &pisct_ledger::LedgerReader, command: pisct_ledger::Command) {
///     reader.command(command);
/// }
/// ```
pub struct LedgerReader {
    authority: Authority,
    limits: LedgerLimits,
}

impl LedgerReader {
    /// Decodes the existing ledger storage contract and exact referenced
    /// documents from the same captured state. Missing storage is an error.
    pub fn from_snapshot(snapshot: &Snapshot, config: LedgerConfig) -> Result<Self> {
        let limits = config.limits().clone();
        let authority = Authority::from_snapshot(snapshot, &limits)?;
        Ok(Self { authority, limits })
    }

    /// Reads a current or exact value at the captured snapshot.
    pub fn query(&self, query: Query) -> Result<QueryResult> {
        self.authority.query(query, &self.limits)
    }

    /// Reads bounded navigation without mixing newer database state into the
    /// captured authority. A fresh reader is required to observe later writes.
    pub fn navigate(&self, query: NavigationQuery) -> Result<NavigationResult> {
        self.authority.navigate(query, &self.limits)
    }
}
