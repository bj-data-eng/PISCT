use super::*;

#[test]
fn default_config_uses_the_default_storage_contract() {
    let config = CoreConfig::default();
    assert_eq!(config.limits(), &CoreLimits::default());
}
