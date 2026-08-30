#![forbid(unsafe_code)]

//! Local Turso persistence for PISCT stores.
//!
//! [`Database`] is the only backend handle exposed by this crate. Turso,
//! SQL, schema installation, and transaction capabilities remain private.

mod database;
mod error;
mod schema;
mod transaction;

pub use database::Database;
pub use error::{BackendError, Error, ErrorKind, Result};
