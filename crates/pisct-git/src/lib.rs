//! Passive, bounded Git repository observation for PISCT.
//!
//! The crate deliberately exposes no Git mutation or command-execution API.

#![forbid(unsafe_code)]

mod backend;
mod error;
mod file_reference;
mod limits;
mod model;
mod object;
mod runtime;
mod span;
mod status;

pub use error::{BuildError, ErrorKind, GitError, Phase};
pub use limits::GitLimits;
pub use model::{
    BlobEvidence, BlobMode, BlobRequirement, EvidenceDigest, FileReferenceObservation,
    GitlinkObservation, HeadObservation, ObjectFormat, ObjectId, ReferenceName, RepoPath,
    RepositoryIdentity, RepositoryObservation, StatusEntry, StatusSnapshot, StatusState,
    SubmoduleWorktrees, SymlinkPolicy,
};
pub use runtime::GitRuntime;
pub use span::{
    ChangeScope, CommitEvidence, ParentDiff, PathChange, PathChangeKind, PathSelector,
    PathSelectorKind, SpanBasis, SpanEvidence, TreeEntryMode, TreeEntryState,
};
