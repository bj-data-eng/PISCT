#![forbid(unsafe_code)]
#![doc = include_str!("../README.md")]

pub mod received;

mod actor;
mod config;
mod error;
mod model;
mod navigation;
mod program;
mod reader;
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
pub use navigation::{
    DefectQuery, LedgerDirectory, LedgerDirectoryCursor, LedgerDirectoryQuery, LedgerStatus,
    LedgerSummary, LedgerTable, LedgerTableCursor, LedgerTableQuery, NavigationPageSize,
    NavigationQuery, NavigationResult, WorkspaceNamesCursor, WorkspaceNamesGuard,
    WorkspaceNamesNavigationPage, WorkspaceNamesNavigationQuery,
};
pub use reader::LedgerReader;

#[cfg(test)]
mod navigation_tests;
#[cfg(test)]
mod tests;
