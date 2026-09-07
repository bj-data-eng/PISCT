#![forbid(unsafe_code)]
#![doc = include_str!("../README.md")]

mod change;
mod database;
mod document;
mod entity;
mod error;
mod fact;
mod model;
mod opening;
mod schema;
mod snapshot;
mod transaction;

#[cfg(test)]
mod store_tests;

pub use change::{
    BatchError, DocumentCreate, DocumentRevision, EntityCreate, WriteBatch, WriteResult,
};
pub use database::{Database, ReadDatabase};
pub use error::{BackendError, Error, ErrorKind, Result};
pub use model::{
    DocumentBody, DocumentId, DocumentRecord, EmptyRelationName, EntityAddress, EntityId,
    EntityRecord, FactKey, FactProvenance, FactTuple, InputFact, RelationName, Revision,
};
pub use snapshot::{DatabaseRevision, Preparation, Snapshot};
