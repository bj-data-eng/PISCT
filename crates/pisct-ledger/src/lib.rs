#![forbid(unsafe_code)]
#![doc = include_str!("../README.md")]

mod actor;
mod config;
mod error;
mod model;
mod program;
mod store;

pub use actor::{LedgerHandle, LedgerOwner, LedgerShutdown, ServeExit};
pub use config::{LedgerConfig, LedgerLimits};
pub use error::{BuildError, ErrorKind, LedgerError, Phase, Result};
pub use model::{
    ApplyLedgerBatch, Cell, CellValue, ChoiceOptions, ChoiceValue, Column, ColumnKey, ColumnLabel,
    ColumnType, Command, CommandResult, CreateLedger, DefectCode, DefectMutation, DefectPath,
    DefectRevisionPath, DefectRow, DefectView, LedgerCode, LedgerDefinition, LedgerPath,
    LedgerQuery, LedgerRevisionPath, LedgerSchema, LedgerTitle, LedgerView, LogicalRevision,
    ProgressCount, ProgressValue, PurgeLedger, PurgePreview, PurgeTarget, Query, QueryResult,
    ReferenceValue, TablePage, TablePageQuery, WorkspaceGuard, WorkspaceName, WorkspacePage,
    WorkspacePageQuery, WorkspacePageSize, WorkspaceRevision, WorkspaceView,
};

#[cfg(test)]
mod tests;
