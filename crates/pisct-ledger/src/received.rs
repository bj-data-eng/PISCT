//! Read-only received projections, never ledger-produced authority.
//!
//! ```compile_fail
//! let _: pisct_ledger::LedgerStatus = serde_json::from_str("{}").unwrap();
//! ```
//! ```compile_fail
//! fn promote(value: pisct_ledger::received::LedgerStatus) -> pisct_ledger::LedgerStatus {
//!     value
//! }
//! ```

pub(crate) struct Phase<const RECEIVED: bool>;
pub(crate) trait Receivable {}
impl Receivable for Phase<true> {}

/// Received status using the owner's field declaration and read-only getters.
pub type LedgerStatus = crate::LedgerStatus<true>;
