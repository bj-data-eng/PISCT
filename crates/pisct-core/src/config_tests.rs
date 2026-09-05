use super::*;

#[test]
fn default_config_uses_the_default_storage_contract() {
    let config = CoreConfig::default();
    assert_eq!(config.limits(), &CoreLimits::default());
    assert_eq!(config.storage_record_limit().get(), 64 * 1024 * 1024);
}

#[test]
fn storage_record_budget_is_positive_and_independent_of_persisted_limits() {
    let error = StorageRecordLimit::new(0).unwrap_err();
    assert_eq!(error.kind(), crate::ErrorKind::InvalidConfiguration);
    assert_eq!(error.phase(), crate::Phase::Construction);
    let limit = StorageRecordLimit::new(1).unwrap();
    assert_eq!(limit.get(), 1);

    let config = CoreConfig::new(CoreLimits::default())
        .unwrap()
        .with_storage_record_limit(limit);
    assert_eq!(config.storage_record_limit(), limit);
    assert_eq!(config.limits(), &CoreLimits::default());
    assert_eq!(config.limits().max_document_bytes(), 1024 * 1024);
    assert_eq!(config.limits().max_review_package_bytes(), 1024 * 1024);
}
