use pisct_git::{GitLimits, GitRuntime};

fn limits(capacity: usize) -> Result<GitLimits, pisct_git::BuildError> {
    GitLimits::new(capacity, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1)
}

#[test]
fn zero_admission_capacity_is_rejected() {
    assert!(limits(0).is_err());
}

#[test]
fn capacity_above_tokio_maximum_is_rejected_before_runtime_construction() {
    assert!(limits(tokio::sync::Semaphore::MAX_PERMITS + 1).is_err());
}

#[test]
fn usize_maximum_admission_capacity_is_rejected() {
    assert!(limits(usize::MAX).is_err());
}

#[tokio::test]
async fn maximum_admission_capacity_opens_and_drains_without_panicking() {
    let maximum = tokio::sync::Semaphore::MAX_PERMITS;
    let limits = limits(maximum).expect("Tokio maximum is valid");
    assert_eq!(limits.max_concurrent_operations(), maximum);
    let runtime = GitRuntime::new(limits).expect("maximum runtime opens");
    tokio::time::timeout(std::time::Duration::from_secs(5), runtime.shutdown())
        .await
        .expect("bounded empty drain")
        .expect("shutdown");
}

#[test]
fn admission_bound_does_not_limit_independent_semantic_resources() {
    let limits = GitLimits::new(
        1,
        usize::MAX,
        u64::MAX,
        u64::MAX,
        1,
        usize::MAX,
        usize::MAX,
        usize::MAX,
        usize::MAX,
        1,
        1,
    )
    .expect("independent resource ranges unchanged");
    assert_eq!(limits.max_status_entries(), usize::MAX);
    assert_eq!(limits.max_total_status_bytes(), u64::MAX);
}
