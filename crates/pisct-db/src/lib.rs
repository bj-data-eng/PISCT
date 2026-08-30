#![forbid(unsafe_code)]

//! Local Turso persistence for PISCT stores.
//!
//! [`Database`] is the only backend handle exposed by this crate. Turso,
//! SQL, schema installation, and transaction capabilities remain private.

mod change;
mod database;
mod document;
mod entity;
mod error;
mod fact;
mod model;
mod schema;
mod transaction;

#[cfg(test)]
mod store_tests;

pub use change::{
    BatchError, DocumentCreate, DocumentRevision, EntityCreate, WriteBatch, WriteResult,
};
pub use database::Database;
pub use error::{BackendError, Error, ErrorKind, Result};
pub use model::{
    DocumentBody, DocumentId, DocumentRecord, EmptyRelationName, EntityAddress, EntityId,
    EntityRecord, FactKey, FactProvenance, FactTuple, InputFact, RelationName, Revision,
};
