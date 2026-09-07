//! Direct application composition for CLI commands and query-only dashboards.

#![forbid(unsafe_code)]
#![doc = include_str!("../README.md")]

mod application;
pub mod dashboard_launch;
mod error;
mod generation;
mod generation_writer;
mod guidance;
mod invocation;
mod registry;
pub use application::{Application, WorkspaceRead};
pub use error::{ErrorKind, HostError, Phase, Result};
pub use generation::{GenerationRequest, GenerationResult};
pub use guidance::skill_name;
pub use registry::{RegisteredWorkspace, Registry, RegistryDirectory, RegistryRevision};
