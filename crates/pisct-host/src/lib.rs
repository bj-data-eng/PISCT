//! Runnable composition of the standalone PISCT kernels.

#![forbid(unsafe_code)]
#![doc = include_str!("../README.md")]

mod config;
mod error;
mod generation;
mod generation_writer;
mod guidance;
mod host;
mod mutation;
mod startup;
mod supervision;
mod tools;

pub mod inspection;

pub use config::{HOST_MAX_FRAME_BYTES, HostConfig};
pub use error::{ErrorKind, HostError, Phase, Result};
pub use host::{PisctFactory, PisctHost, serve_stdio};
pub use startup::{
    ResolvedStatePath, StateResolutionContext, StateResolutionError, StateResolutionErrorKind,
    resolve_state_path,
};
