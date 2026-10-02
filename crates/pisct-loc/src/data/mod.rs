//! Data collection: parse files and collect statistics.
//!
//! This module handles the second stage of the pipeline - routing source files
//! through language backends and collecting LOC statistics. It provides:
//!
//! - **Parsing**: language backends that categorize lines
//! - **Statistics**: Core data structures (`Locs`, `FileStats`, etc.)
//! - **Counting**: High-level API (`count_workspace`, `count_file`)
//! - **Diffing**: Git diff analysis (`diff_revspec`, `diff_workdir`,
//!   `diff_by_commit`)
//!
//! ## Example
//!
//! ```rust,ignore
//! use pisct_loc::data::{count_workspace, CountOptions};
//!
//! let result = count_workspace(".", CountOptions::new())?;
//! println!("Total code lines: {}", result.total.code);
//! ```

pub mod backend;
pub mod counter;
pub mod diff;
mod python;
mod rust;
pub mod stats;
mod typescript;
pub mod visitor;

pub use backend::{
    BackendRegistry, FileAnalysis, GenericBackend, LanguageBackend, LanguageId, LanguageName,
    LanguageSelection, LineClass, LogicContext, RustBackend, available_languages,
    default_languages,
};
pub use counter::{
    CountOptions, CountResult, compute_module_name, count_directory, count_directory_with_options,
    count_file, count_file_with_filter, count_workspace,
};
pub use diff::{
    CommitDiffStats, CrateDiffStats, DiffOptions, DiffResult, FileChangeType, FileDiffStats,
    LocsDiff, WorkdirDiffMode, diff_by_commit, diff_commit, diff_revspec, diff_workdir,
    sat_sub_u64,
};
pub use stats::{CrateStats, FileStats, Locs, ModuleStats};
pub use visitor::{VisitorContext, gather_stats, gather_stats_for_path};
