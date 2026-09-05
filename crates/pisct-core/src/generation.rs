//! Output-only accepted planning for deterministic downstream generation.

use std::{num::NonZeroUsize, path::Path};

use pisct_git::{RepoPath, RepositoryIdentity};

use crate::{
    AcceptedPlanning, CoreError, ErrorKind, GitScope, Phase, ProjectEpoch, ProjectKey,
    RepositoryBlockingOwner, RepositoryKey, RepositoryName, RepositoryRevision, Result,
    RevisionPath,
};

/// Non-persisted bound on the encoded accepted generation content.
///
/// This operational read bound does not replace document or review-package limits.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GenerationSnapshotLimit(NonZeroUsize);

impl GenerationSnapshotLimit {
    /// Constructs a positive byte bound.
    pub fn new(bytes: usize) -> Result<Self> {
        NonZeroUsize::new(bytes).map(Self).ok_or_else(|| {
            CoreError::message(
                ErrorKind::InvalidInput,
                Phase::Normalize,
                "generation snapshot byte limit must be positive",
            )
        })
    }

    /// Returns the configured number of bytes.
    #[must_use]
    pub const fn get(self) -> usize {
        self.0.get()
    }
}

impl Default for GenerationSnapshotLimit {
    fn default() -> Self {
        Self(NonZeroUsize::new(64 * 1024 * 1024).expect("default is positive"))
    }
}

/// Exact accepted project and attached destination requested by the trusted host.
///
/// No filesystem location is accepted from this query, and this in-process
/// capability deliberately has no Serde implementation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GenerationSnapshotQuery {
    project: ProjectKey,
    epoch: ProjectEpoch,
    repository: RepositoryName,
    attachment_revision: RepositoryRevision,
    limit: GenerationSnapshotLimit,
}

impl GenerationSnapshotQuery {
    /// Combines validated project and repository identities without guessing scope.
    #[must_use]
    pub const fn new(
        project: ProjectKey,
        epoch: ProjectEpoch,
        repository: RepositoryName,
        attachment_revision: RepositoryRevision,
        limit: GenerationSnapshotLimit,
    ) -> Self {
        Self {
            project,
            epoch,
            repository,
            attachment_revision,
            limit,
        }
    }
    #[must_use]
    pub const fn project(&self) -> &ProjectKey {
        &self.project
    }
    #[must_use]
    pub const fn epoch(&self) -> ProjectEpoch {
        self.epoch
    }
    #[must_use]
    pub const fn repository(&self) -> &RepositoryName {
        &self.repository
    }
    #[must_use]
    pub const fn attachment_revision(&self) -> RepositoryRevision {
        self.attachment_revision
    }
    #[must_use]
    pub const fn limit(&self) -> GenerationSnapshotLimit {
        self.limit
    }
}

/// Validated immutable accepted content, including exact referenced historical documents.
///
/// Only the core owner constructs this projection. It is not a persisted record
/// or a deserializable authority. Selected revisions, rather than every document,
/// determine the current document sequence.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GenerationPlanning {
    accepted: AcceptedPlanning,
    scopes: Box<[(RevisionPath, Box<[GitScope]>)]>,
    content_bytes: usize,
}

impl GenerationPlanning {
    pub(crate) fn new(
        accepted: AcceptedPlanning,
        scopes: Vec<(RevisionPath, Box<[GitScope]>)>,
        limit: GenerationSnapshotLimit,
    ) -> Result<Self> {
        if accepted.selection().len() != scopes.len()
            || accepted
                .selection()
                .iter()
                .zip(&scopes)
                .any(|((_, revision), (scoped, _))| revision != scoped)
        {
            return Err(CoreError::message(
                ErrorKind::CorruptState,
                Phase::Query,
                "generation scopes do not match the exact accepted selection",
            ));
        }
        for (_, scopes) in &scopes {
            let normalized = crate::repository::normalize_scopes(scopes.to_vec())?;
            if normalized.as_ref() != scopes.as_ref() {
                return Err(CoreError::message(
                    ErrorKind::CorruptState,
                    Phase::Query,
                    "generation scopes are not canonical",
                ));
            }
        }
        let mut counter = ContentCounter {
            bytes: 0,
            limit: limit.get(),
        };
        serde_json::to_writer(&mut counter, &(&accepted, &scopes)).map_err(|_| {
            CoreError::message(
                ErrorKind::ResourceLimit,
                Phase::Query,
                "generation snapshot exceeds the configured content byte limit",
            )
        })?;
        Ok(Self {
            accepted,
            scopes: scopes.into_boxed_slice(),
            content_bytes: counter.bytes,
        })
    }

    #[must_use]
    pub const fn project(&self) -> &ProjectKey {
        self.accepted.project()
    }
    #[must_use]
    pub const fn epoch(&self) -> ProjectEpoch {
        self.accepted.epoch()
    }
    #[must_use]
    pub const fn accepted(&self) -> crate::ProjectRevision {
        self.accepted.accepted()
    }
    #[must_use]
    pub fn selection(&self) -> &[(crate::PlanningPath, RevisionPath)] {
        self.accepted.selection()
    }
    #[must_use]
    pub fn documents(&self) -> &[(RevisionPath, crate::PlanningDocument)] {
        self.accepted.documents()
    }
    #[must_use]
    pub fn dependencies(&self) -> &[crate::Dependency] {
        self.accepted.dependencies()
    }
    #[must_use]
    pub const fn references(&self) -> &crate::NamedReferenceSet {
        self.accepted.references()
    }
    #[must_use]
    pub fn lineage(&self) -> &[crate::Lineage] {
        self.accepted.lineage()
    }
    #[must_use]
    pub fn scopes(&self) -> &[(RevisionPath, Box<[GitScope]>)] {
        &self.scopes
    }
    /// Exact JSON byte size of the immutable planning-and-scope content frame.
    /// This is not the Markdown output size or the transport envelope size.
    #[must_use]
    pub const fn content_bytes(&self) -> usize {
        self.content_bytes
    }
}

struct ContentCounter {
    bytes: usize,
    limit: usize,
}

impl std::io::Write for ContentCounter {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        self.bytes = self
            .bytes
            .checked_add(buffer.len())
            .filter(|bytes| *bytes <= self.limit)
            .ok_or_else(|| std::io::Error::other("generation content limit exceeded"))?;
        Ok(buffer.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Host-local attached repository context; never serializable wire authority.
///
/// ```compile_fail
/// fn encode(context: &pisct_core::GenerationRepositoryContext) -> String {
///     serde_json::to_string(context).unwrap()
/// }
/// ```
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GenerationRepositoryContext {
    repository: RepositoryKey,
    revision: RepositoryRevision,
    identity: RepositoryIdentity,
}

impl GenerationRepositoryContext {
    pub(crate) const fn new(
        repository: RepositoryKey,
        revision: RepositoryRevision,
        identity: RepositoryIdentity,
    ) -> Self {
        Self {
            repository,
            revision,
            identity,
        }
    }
    #[must_use]
    pub const fn repository(&self) -> &RepositoryKey {
        &self.repository
    }
    #[must_use]
    pub const fn revision(&self) -> RepositoryRevision {
        self.revision
    }
    #[must_use]
    pub fn root(&self) -> &Path {
        self.identity.worktree_root()
    }
    #[must_use]
    pub const fn identity(&self) -> &RepositoryIdentity {
        &self.identity
    }
}

/// One immutable accepted generation snapshot and its destination conflicts.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GenerationSnapshot {
    planning: GenerationPlanning,
    repository: GenerationRepositoryContext,
    relative_destination: RepoPath,
    blockers: Box<[RepositoryBlockingOwner]>,
}

impl GenerationSnapshot {
    pub(crate) fn new(
        planning: GenerationPlanning,
        repository: GenerationRepositoryContext,
        relative_destination: RepoPath,
        blockers: Vec<RepositoryBlockingOwner>,
    ) -> Self {
        Self {
            planning,
            repository,
            relative_destination,
            blockers: blockers.into_boxed_slice(),
        }
    }
    #[must_use]
    pub const fn planning(&self) -> &GenerationPlanning {
        &self.planning
    }
    #[must_use]
    pub const fn repository(&self) -> &GenerationRepositoryContext {
        &self.repository
    }
    #[must_use]
    pub const fn relative_destination(&self) -> &RepoPath {
        &self.relative_destination
    }
    #[must_use]
    pub fn blockers(&self) -> &[RepositoryBlockingOwner] {
        &self.blockers
    }
}

#[cfg(test)]
#[path = "generation_tests.rs"]
mod tests;
