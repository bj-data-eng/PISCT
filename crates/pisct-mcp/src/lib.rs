#![forbid(unsafe_code)]
#![doc = include_str!("../README.md")]

mod catalog;
#[cfg(feature = "client")]
mod client;
mod config;
mod model;
mod server;
mod shutdown;
mod tool;
mod transport;

pub use catalog::Catalog;
#[cfg(feature = "client")]
pub use client::{
    Client, ClientBuildError, ClientConfig, ClientError, ClientErrorKind, ClientLimits,
    ClientPhase, ClientResult,
};
pub use config::{BuildError, ServerConfig, ServerIdentity, ServerLimits};
pub use model::{ClientIdentity, RequestId, ToolContext};
pub use server::{ServeError, Server};
pub use shutdown::{ServeExit, Shutdown};
pub use tool::{Empty, Never, Tool, ToolPolicy};

#[doc(hidden)]
pub mod __macro_support {
    pub use crate::catalog::{Catalog, CatalogEntry};
    pub use crate::server::Server;
    pub use crate::tool::{Tool, validate_catalog};
}
