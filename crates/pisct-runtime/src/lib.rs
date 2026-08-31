//! Local leader/follower runtime ownership without application semantics.
//!
//! The crate owns local authority election, authenticated loopback transport,
//! and fail-closed lifecycle management. It does not own persistence, MCP,
//! workflow behavior, process control, replication, or transparent failover.

#![forbid(unsafe_code)]

mod authority;
mod config;
mod error;
mod host;
mod protocol;
mod serving;
mod session;

pub use config::{AuthorityPath, RuntimeConfig, RuntimeLimits};
pub use error::{BuildError, ErrorKind, Phase, ServeError};
pub use host::{Host, HostFactory, LeaderContext, Role, ServeExit, ShutdownReason};
pub use serving::{Runtime, Shutdown};
pub use session::{Cancellation, Session, SessionReader, SessionWriter};
