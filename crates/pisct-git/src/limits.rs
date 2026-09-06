use crate::BuildError;
use std::num::NonZeroUsize;

const ABSOLUTE_PATH_LIMIT: usize = u16::MAX as usize;
pub(crate) const OBJECT_ALLOCATION_LIMIT: usize = 64 * 1024 * 1024;

/// An admission capacity that Tokio can accept without panicking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct OperationCapacity(NonZeroUsize);

impl OperationCapacity {
    fn new(value: usize) -> Result<Self, BuildError> {
        let value = NonZeroUsize::new(value)
            .filter(|value| value.get() <= tokio::sync::Semaphore::MAX_PERMITS)
            .ok_or_else(|| {
                BuildError::invalid(format!(
                    "max_concurrent_operations must be in 1..={}",
                    tokio::sync::Semaphore::MAX_PERMITS
                ))
            })?;
        Ok(Self(value))
    }
}

/// Bounded resources used by passive Git operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitLimits {
    max_concurrent_operations: OperationCapacity,
    max_status_entries: usize,
    max_status_file_bytes: u64,
    max_total_status_bytes: u64,
    max_blob_bytes: usize,
    max_span_commits: usize,
    max_parents_per_commit: usize,
    max_changes_per_parent: usize,
    max_total_span_changes: usize,
    max_path_bytes: usize,
    max_commit_subject_bytes: usize,
}

impl Default for GitLimits {
    fn default() -> Self {
        Self {
            max_concurrent_operations: OperationCapacity(NonZeroUsize::new(4).expect("nonzero")),
            max_status_entries: 16_384,
            max_status_file_bytes: 64 * 1024 * 1024,
            max_total_status_bytes: 256 * 1024 * 1024,
            max_blob_bytes: 16 * 1024 * 1024,
            max_span_commits: 1_024,
            max_parents_per_commit: 64,
            max_changes_per_parent: 8_192,
            max_total_span_changes: 65_536,
            max_path_bytes: 4 * 1024,
            max_commit_subject_bytes: 16 * 1024,
        }
    }
}

impl GitLimits {
    /// Construct limits. Admission must fit Tokio's semaphore capacity; every
    /// resource must be positive and path/object sizes must fit the model.
    #[expect(
        clippy::too_many_arguments,
        reason = "each independent resource limit is explicit"
    )]
    pub fn new(
        max_concurrent_operations: usize,
        max_status_entries: usize,
        max_status_file_bytes: u64,
        max_total_status_bytes: u64,
        max_blob_bytes: usize,
        max_span_commits: usize,
        max_parents_per_commit: usize,
        max_changes_per_parent: usize,
        max_total_span_changes: usize,
        max_path_bytes: usize,
        max_commit_subject_bytes: usize,
    ) -> Result<Self, BuildError> {
        let limits = Self {
            max_concurrent_operations: OperationCapacity::new(max_concurrent_operations)?,
            max_status_entries,
            max_status_file_bytes,
            max_total_status_bytes,
            max_blob_bytes,
            max_span_commits,
            max_parents_per_commit,
            max_changes_per_parent,
            max_total_span_changes,
            max_path_bytes,
            max_commit_subject_bytes,
        };
        limits.validate()?;
        Ok(limits)
    }

    pub(crate) fn validate(&self) -> Result<(), BuildError> {
        let values = [
            ("max_status_entries", self.max_status_entries),
            ("max_blob_bytes", self.max_blob_bytes),
            ("max_span_commits", self.max_span_commits),
            ("max_parents_per_commit", self.max_parents_per_commit),
            ("max_changes_per_parent", self.max_changes_per_parent),
            ("max_total_span_changes", self.max_total_span_changes),
            ("max_path_bytes", self.max_path_bytes),
            ("max_commit_subject_bytes", self.max_commit_subject_bytes),
        ];
        if let Some((name, _)) = values.into_iter().find(|(_, value)| *value == 0) {
            return Err(BuildError::invalid(format!("{name} must be positive")));
        }
        if self.max_status_file_bytes == 0 || self.max_total_status_bytes == 0 {
            return Err(BuildError::invalid("status byte limits must be positive"));
        }
        if self.max_status_file_bytes > self.max_total_status_bytes {
            return Err(BuildError::invalid(
                "max_status_file_bytes cannot exceed max_total_status_bytes",
            ));
        }
        if self.max_path_bytes > ABSOLUTE_PATH_LIMIT {
            return Err(BuildError::invalid(format!(
                "max_path_bytes cannot exceed {ABSOLUTE_PATH_LIMIT}"
            )));
        }
        if self.max_blob_bytes > OBJECT_ALLOCATION_LIMIT
            || self.max_commit_subject_bytes > OBJECT_ALLOCATION_LIMIT
        {
            return Err(BuildError::invalid(format!(
                "blob and commit-subject limits cannot exceed the Git object allocation ceiling of {OBJECT_ALLOCATION_LIMIT} bytes"
            )));
        }
        Ok(())
    }

    pub const fn max_concurrent_operations(&self) -> usize {
        self.max_concurrent_operations.0.get()
    }
    pub const fn max_status_entries(&self) -> usize {
        self.max_status_entries
    }
    pub const fn max_status_file_bytes(&self) -> u64 {
        self.max_status_file_bytes
    }
    pub const fn max_total_status_bytes(&self) -> u64 {
        self.max_total_status_bytes
    }
    pub const fn max_blob_bytes(&self) -> usize {
        self.max_blob_bytes
    }
    pub const fn max_span_commits(&self) -> usize {
        self.max_span_commits
    }
    pub const fn max_parents_per_commit(&self) -> usize {
        self.max_parents_per_commit
    }
    pub const fn max_changes_per_parent(&self) -> usize {
        self.max_changes_per_parent
    }
    pub const fn max_total_span_changes(&self) -> usize {
        self.max_total_span_changes
    }
    pub const fn max_path_bytes(&self) -> usize {
        self.max_path_bytes
    }
    pub const fn max_commit_subject_bytes(&self) -> usize {
        self.max_commit_subject_bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid() {
        GitLimits::default().validate().expect("valid defaults");
    }

    #[test]
    fn zero_and_inverted_limits_are_rejected() {
        assert!(GitLimits::new(0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1).is_err());
        assert!(GitLimits::new(1, 1, 2, 1, 1, 1, 1, 1, 1, 1, 1).is_err());
    }

    #[test]
    fn public_object_limits_cannot_exceed_the_backend_ceiling() {
        assert!(
            GitLimits::new(1, 1, 1, 1, OBJECT_ALLOCATION_LIMIT + 1, 1, 1, 1, 1, 1, 1,).is_err()
        );
        assert!(
            GitLimits::new(1, 1, 1, 1, 1, 1, 1, 1, 1, 1, OBJECT_ALLOCATION_LIMIT + 1,).is_err()
        );
    }
}
