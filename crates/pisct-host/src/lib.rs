//! Direct application composition for CLI commands and query-only dashboards.

#![forbid(unsafe_code)]
#![doc = include_str!("../README.md")]

mod application;
mod error;
mod invocation;
mod registry;
pub use application::{Application, WorkspaceRead};
pub use error::{ErrorKind, HostError, Phase, Result};
pub use registry::{
    ProjectName, RegisteredWorkspace, Registry, RegistryDirectory, RegistryRevision,
};
