use std::{
    collections::BTreeMap,
    fmt,
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard},
};

use tokio::sync::Notify;

use crate::coordination::{
    domain::{ContentDigest, GitObjectId, GitOperationId},
    git_operation::GeneratedMutationCleanupDisposition,
    git_publication::PublicationMutationCleanupDisposition,
};

const MAX_RETAINED_REASON_BYTES: usize = 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::coordination) enum RetainedRepositoryMutationDiagnostic {
    GeneratedCommit {
        cleanup_disposition: GeneratedMutationCleanupDisposition,
        expected_parent: GitObjectId,
        observed_head: Option<GitObjectId>,
        candidate_path: PathBuf,
        backup_path: PathBuf,
        reason: String,
    },
    Publication {
        cleanup_disposition: PublicationMutationCleanupDisposition,
        operation_id: GitOperationId,
        prepared_operation_digest: ContentDigest,
        attestation_digest: ContentDigest,
        expected_object: GitObjectId,
        reason: String,
    },
    #[cfg(test)]
    Synthetic {
        operation: &'static str,
        evidence: &'static str,
    },
}

impl RetainedRepositoryMutationDiagnostic {
    pub(in crate::coordination) fn generated_commit(
        cleanup_disposition: GeneratedMutationCleanupDisposition,
        expected_parent: GitObjectId,
        observed_head: Option<GitObjectId>,
        candidate_path: PathBuf,
        backup_path: PathBuf,
        reason: String,
    ) -> Self {
        Self::GeneratedCommit {
            cleanup_disposition,
            expected_parent,
            observed_head,
            candidate_path,
            backup_path,
            reason: bounded_reason(reason),
        }
    }

    pub(in crate::coordination) fn publication(
        cleanup_disposition: PublicationMutationCleanupDisposition,
        operation_id: GitOperationId,
        prepared_operation_digest: ContentDigest,
        attestation_digest: ContentDigest,
        expected_object: GitObjectId,
        reason: String,
    ) -> Self {
        Self::Publication {
            cleanup_disposition,
            operation_id,
            prepared_operation_digest,
            attestation_digest,
            expected_object,
            reason: bounded_reason(reason),
        }
    }
}

impl fmt::Display for RetainedRepositoryMutationDiagnostic {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::GeneratedCommit {
                cleanup_disposition,
                expected_parent,
                observed_head,
                candidate_path,
                backup_path,
                reason,
            } => write!(
                formatter,
                "generated Git commit has {} after expected parent '{}' (observed HEAD '{}'); candidate '{}' and backup '{}' remain retained: {reason}",
                cleanup_disposition.as_str(),
                expected_parent.as_str(),
                observed_head
                    .as_ref()
                    .map_or("unavailable", GitObjectId::as_str),
                candidate_path.display(),
                backup_path.display(),
            ),
            Self::Publication {
                cleanup_disposition,
                operation_id,
                prepared_operation_digest,
                attestation_digest,
                expected_object,
                reason,
            } => write!(
                formatter,
                "Git publication has {} for operation '{}' (prepared digest '{}', attestation '{}', expected object '{}'): {reason}",
                cleanup_disposition.as_str(),
                operation_id.as_str(),
                prepared_operation_digest.as_str(),
                attestation_digest.as_str(),
                expected_object.as_str(),
            ),
            #[cfg(test)]
            Self::Synthetic {
                operation,
                evidence,
            } => write!(
                formatter,
                "repository mutation admission is fail-closed for {operation}: {evidence}"
            ),
        }
    }
}

fn bounded_reason(mut reason: String) -> String {
    if reason.len() <= MAX_RETAINED_REASON_BYTES {
        return reason;
    }
    const SUFFIX: &str = " [truncated]";
    let mut boundary = MAX_RETAINED_REASON_BYTES - SUFFIX.len();
    while !reason.is_char_boundary(boundary) {
        boundary -= 1;
    }
    reason.truncate(boundary);
    reason.push_str(SUFFIX);
    reason
}

#[derive(Debug, Default)]
pub(in crate::coordination) struct RepositoryMutationAdmissionRegistry {
    slots: Mutex<BTreeMap<String, Arc<RepositoryMutationAdmissionSlot>>>,
}

impl RepositoryMutationAdmissionRegistry {
    pub(in crate::coordination) fn new() -> Self {
        Self::default()
    }

    pub(in crate::coordination) async fn acquire(
        self: &Arc<Self>,
        repository_directory: &str,
    ) -> Result<RepositoryMutationGuard, RetainedRepositoryMutationDiagnostic> {
        let slot = {
            let mut slots = lock(&self.slots);
            Arc::clone(
                slots
                    .entry(repository_directory.to_owned())
                    .or_insert_with(|| Arc::new(RepositoryMutationAdmissionSlot::new())),
            )
        };
        loop {
            let notified = slot.changed.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            {
                let mut state = lock(&slot.state);
                match &*state {
                    RepositoryMutationAdmissionState::Available => {
                        *state = RepositoryMutationAdmissionState::Active;
                        return Ok(RepositoryMutationGuard {
                            registry: Some(Arc::clone(self)),
                            slot: Arc::clone(&slot),
                        });
                    }
                    RepositoryMutationAdmissionState::Active => {}
                    RepositoryMutationAdmissionState::FailClosed(owner) => {
                        return Err(owner.diagnostic.clone());
                    }
                }
            }
            notified.await;
        }
    }

    pub(in crate::coordination) fn has_fail_closed_admission(&self) -> bool {
        lock(&self.slots).values().any(|slot| {
            matches!(
                &*lock(&slot.state),
                RepositoryMutationAdmissionState::FailClosed(_)
            )
        })
    }

    #[cfg(test)]
    pub(in crate::coordination) fn release_fail_closed_on_drop(
        self: &Arc<Self>,
        repository_directory: impl Into<String>,
    ) -> FailClosedFixtureRelease {
        FailClosedFixtureRelease {
            registry: Arc::downgrade(self),
            repository_directory: repository_directory.into(),
        }
    }

    #[cfg(test)]
    fn release_fail_closed_fixture(&self, repository_directory: &str) {
        let mut slots = lock(&self.slots);
        let is_fail_closed = slots.get(repository_directory).is_some_and(|slot| {
            matches!(
                &*lock(&slot.state),
                RepositoryMutationAdmissionState::FailClosed(_)
            )
        });
        if is_fail_closed {
            slots.remove(repository_directory);
        }
    }
}

#[derive(Debug)]
pub(in crate::coordination) struct RepositoryMutationGuard {
    registry: Option<Arc<RepositoryMutationAdmissionRegistry>>,
    slot: Arc<RepositoryMutationAdmissionSlot>,
}

impl RepositoryMutationGuard {
    pub(in crate::coordination) fn fail_closed(
        mut self,
        diagnostic: RetainedRepositoryMutationDiagnostic,
    ) {
        let registry = self
            .registry
            .take()
            .expect("an active mutation guard retains its registry family");
        {
            let mut state = lock(&self.slot.state);
            assert!(
                matches!(&*state, RepositoryMutationAdmissionState::Active),
                "an active mutation guard owns an active repository slot"
            );
            *state = RepositoryMutationAdmissionState::FailClosed(FailClosedAdmissionOwner {
                _registry: registry,
                diagnostic,
            });
        }
        self.slot.changed.notify_waiters();
    }
}

// Keep the consuming transition in the production type contract before later Git boundaries
// supply the first retained diagnostic.
const _: fn(RepositoryMutationGuard, RetainedRepositoryMutationDiagnostic) =
    RepositoryMutationGuard::fail_closed;

impl Drop for RepositoryMutationGuard {
    fn drop(&mut self) {
        if self.registry.take().is_none() {
            return;
        }
        {
            let mut state = lock(&self.slot.state);
            assert!(
                matches!(&*state, RepositoryMutationAdmissionState::Active),
                "an active mutation guard owns an active repository slot"
            );
            *state = RepositoryMutationAdmissionState::Available;
        }
        self.slot.changed.notify_waiters();
    }
}

#[derive(Debug)]
struct RepositoryMutationAdmissionSlot {
    state: Mutex<RepositoryMutationAdmissionState>,
    changed: Notify,
}

impl RepositoryMutationAdmissionSlot {
    fn new() -> Self {
        Self {
            state: Mutex::new(RepositoryMutationAdmissionState::Available),
            changed: Notify::new(),
        }
    }
}

#[derive(Debug)]
enum RepositoryMutationAdmissionState {
    Available,
    Active,
    FailClosed(FailClosedAdmissionOwner),
}

#[derive(Debug)]
struct FailClosedAdmissionOwner {
    _registry: Arc<RepositoryMutationAdmissionRegistry>,
    diagnostic: RetainedRepositoryMutationDiagnostic,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(test)]
#[derive(Debug)]
pub(in crate::coordination) struct FailClosedFixtureRelease {
    registry: std::sync::Weak<RepositoryMutationAdmissionRegistry>,
    repository_directory: String,
}

#[cfg(test)]
impl Drop for FailClosedFixtureRelease {
    fn drop(&mut self) {
        if let Some(registry) = self.registry.upgrade() {
            registry.release_fail_closed_fixture(&self.repository_directory);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        panic::{AssertUnwindSafe, catch_unwind},
        sync::{Arc, Weak},
        time::{Duration, Instant},
    };

    use tokio::{sync::oneshot, time::timeout};

    use super::*;

    const DEADLINE: Duration = Duration::from_secs(2);
    const REPOSITORY: &str = "/canonical/repository/.git";

    fn diagnostic(evidence: &'static str) -> RetainedRepositoryMutationDiagnostic {
        RetainedRepositoryMutationDiagnostic::Synthetic {
            operation: "generated_commit",
            evidence,
        }
    }

    async fn assert_family_released(weak: &Weak<RepositoryMutationAdmissionRegistry>) {
        let deadline = Instant::now() + DEADLINE;
        loop {
            let strong_count = weak.strong_count();
            if strong_count == 0 {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "registry family remained retained with {strong_count} strong owners"
            );
            tokio::task::yield_now().await;
        }
    }

    #[tokio::test]
    async fn registry_transitions_and_retains_fail_closed_evidence() {
        let registry = Arc::new(RepositoryMutationAdmissionRegistry::new());
        let first = registry.acquire(REPOSITORY).await.expect("first admission");
        let waiter_registry = Arc::clone(&registry);
        let (attempting_tx, attempting_rx) = oneshot::channel();
        let waiter = tokio::spawn(async move {
            attempting_tx.send(()).expect("waiter start receiver");
            waiter_registry.acquire(REPOSITORY).await
        });
        attempting_rx.await.expect("waiter started");

        drop(first);
        let active = timeout(DEADLINE, waiter)
            .await
            .expect("ordinary guard drop did not wake waiter")
            .expect("waiter task")
            .expect("admission after ordinary drop");

        let release = registry.release_fail_closed_on_drop(REPOSITORY);
        let retained = diagnostic("candidate and backup retained");
        active.fail_closed(retained.clone());

        {
            let returned = timeout(DEADLINE, registry.acquire(REPOSITORY))
                .await
                .expect("fail-closed acquisition waited instead of rejecting")
                .expect_err("fail-closed admission must reject");
            assert_eq!(returned, retained);
        }

        let weak = Arc::downgrade(&registry);
        drop(registry);
        assert!(
            weak.upgrade().is_some(),
            "fail-closed owner must retain its explicit registry family"
        );
        drop(release);
        assert_family_released(&weak).await;

        let unwind_registry = Arc::new(RepositoryMutationAdmissionRegistry::new());
        let unwind_guard = unwind_registry
            .acquire(REPOSITORY)
            .await
            .expect("unwind admission");
        let unwind_weak = Arc::downgrade(&unwind_registry);
        let result = catch_unwind(AssertUnwindSafe(|| {
            let _release = unwind_registry.release_fail_closed_on_drop(REPOSITORY);
            unwind_guard.fail_closed(diagnostic("unwind retention"));
            panic!("exercise fail-closed fixture unwind");
        }));
        assert!(result.is_err());
        drop(unwind_registry);
        assert_family_released(&unwind_weak).await;
    }

    #[tokio::test]
    async fn explicit_registry_families_are_independent() {
        let first_family = Arc::new(RepositoryMutationAdmissionRegistry::new());
        let second_family = Arc::new(RepositoryMutationAdmissionRegistry::new());
        let first_weak = Arc::downgrade(&first_family);
        let second_weak = Arc::downgrade(&second_family);

        let active = first_family
            .acquire(REPOSITORY)
            .await
            .expect("first family admission");
        let release = first_family.release_fail_closed_on_drop(REPOSITORY);
        let retained = diagnostic("first family only");
        active.fail_closed(retained.clone());

        let independent = timeout(DEADLINE, second_family.acquire(REPOSITORY))
            .await
            .expect("independent family acquisition deadline")
            .expect("independent family must remain available");
        {
            let returned = timeout(DEADLINE, first_family.acquire(REPOSITORY))
                .await
                .expect("first family fail-closed deadline")
                .expect_err("first family must remain fail-closed");
            assert_eq!(returned, retained);
        }

        drop(independent);
        drop(first_family);
        drop(second_family);
        drop(release);
        assert_family_released(&first_weak).await;
        assert_family_released(&second_weak).await;
    }

    #[tokio::test]
    async fn aggregate_fail_closed_state_reports_any_retained_slot_without_moving_evidence() {
        const AVAILABLE: &str = "/canonical/available/.git";
        const ACTIVE: &str = "/canonical/active/.git";
        const FAIL_CLOSED: &str = "/canonical/fail-closed/.git";

        let registry = Arc::new(RepositoryMutationAdmissionRegistry::new());
        let available = registry.acquire(AVAILABLE).await.expect("available slot");
        drop(available);
        let active = registry.acquire(ACTIVE).await.expect("active slot");
        assert!(!registry.has_fail_closed_admission());

        let release = registry.release_fail_closed_on_drop(FAIL_CLOSED);
        let retained = diagnostic("aggregate predicate retained evidence");
        registry
            .acquire(FAIL_CLOSED)
            .await
            .expect("fail-closed slot")
            .fail_closed(retained.clone());
        let strong_count = Arc::strong_count(&registry);

        assert!(registry.has_fail_closed_admission());
        assert_eq!(Arc::strong_count(&registry), strong_count);
        assert_eq!(
            registry
                .acquire(FAIL_CLOSED)
                .await
                .expect_err("retained aggregate diagnostic"),
            retained
        );
        assert!(registry.has_fail_closed_admission());

        drop(active);
        drop(release);
    }
}
