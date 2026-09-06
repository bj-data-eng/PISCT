//! Local leader/follower runtime ownership without application semantics.
//!
//! The crate owns local authority election, attach-only authenticated loopback
//! connections, and fail-closed lifecycle management. It does not own persistence, MCP,
//! workflow behavior, process control, replication, or transparent failover.

#![forbid(unsafe_code)]

mod attachment;
mod authority;
mod config;
mod connection;
mod error;
mod host;
mod protocol;
mod serving;
mod session;

pub use attachment::connect_existing;
pub use config::{AuthorityPath, RuntimeConfig, RuntimeLimits};
pub use connection::FollowerConnection;
pub use error::{BuildError, ErrorKind, Phase, ServeError};
pub use host::{Host, HostFactory, LeaderContext, Role, ServeExit, ShutdownReason};
pub use serving::{Runtime, Shutdown};
pub use session::{Cancellation, Session, SessionReader, SessionWriter};
