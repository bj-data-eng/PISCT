//! Portable repository identity, authored Git scopes, and source evidence.
//!
//! Logical authority is expressed through the crate repository key and monotonic
//! repository revisions. Physical checkout identities are retained solely in
//! operational span evidence and never become portable coordination identity.

mod content;
mod history;
mod portable;
mod scope;
mod span;

pub use content::{RepositoryBlobEvidence, RepositoryFileReference};
pub use history::{RepositoryAttachment, RepositoryChangeKind};
pub use portable::RepositoryHeadIdentity;
pub use scope::{
    GitScope, GitSelector, RepositoryImpact, RepositoryPaths, RepositoryRevision, SourceBasis,
    SourceRevision, WorkspaceEpoch,
};

pub(crate) use history::{
    RepositoryBasis, RepositoryBasisParts, RepositoryChangeProvenance, RepositoryLedger,
};
#[cfg(test)]
pub(crate) use portable::WorktreePlatform;
pub(crate) use portable::{PortableRepositorySnapshot, WorktreeLocation};
pub(crate) use scope::{change_scope, normalize_scopes};
pub(crate) use span::{RepositorySpanBasis, RepositorySpanEvidence, span_impact};

use portable::{MAX_WORKTREE_LOCATION_BYTES, PortableSpanBasis, PortableSpanEvidence};
use scope::validate_operational_scopes;
use span::{advance_source_basis_for_impact, portable_span_impact};

#[cfg(test)]
use crate::{CoreError, ErrorKind, Phase, RepositoryKey, RepositoryName, Result};
#[cfg(test)]
use pisct_git::RepoPath;
#[cfg(test)]
use std::path::Path;

#[cfg(test)]
fn invalid(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::InvalidInput, Phase::Repository, message)
}

#[cfg(test)]
#[path = "repository_tests.rs"]
mod tests;
