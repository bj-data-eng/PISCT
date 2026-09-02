use super::CoreLimits;

#[test]
fn defaults_match_the_storage_contract_and_validate() {
    let limits = CoreLimits::default();
    limits.validate().expect("defaults validate");
    assert_eq!(limits.max_selected_entities_per_project(), 4_096);
    assert_eq!(limits.max_mutations_per_transition(), 128);
    assert_eq!(limits.max_sections_per_document(), 512);
    assert_eq!(limits.max_document_depth(), 8);
    assert_eq!(limits.max_document_bytes(), 1024 * 1024);
    assert_eq!(limits.max_review_package_bytes(), 1024 * 1024);
    assert_eq!(limits.max_dependencies_per_entity(), 128);
    assert_eq!(limits.max_sequence_edges(), 1_024);
    assert_eq!(limits.max_findings_per_review(), 64);
    assert_eq!(limits.max_remediation_targets(), 64);
    assert_eq!(limits.mailbox_capacity(), 64);
}

#[test]
fn zero_and_contradictory_limits_are_rejected() {
    assert!(CoreLimits::new(0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1).is_err());
    assert!(CoreLimits::new(1, 1, 1, 1, 1, 1, 2, 1, 1, 1, 1).is_err());
    assert!(CoreLimits::new(1, 1, 1, 9, 1, 1, 1, 1, 1, 1, 1).is_err());
}

#[test]
fn wire_form_rejects_unknown_fields_and_zero_values() {
    let mut value = serde_json::to_value(CoreLimits::default()).expect("serialize");
    value["unexpected"] = serde_json::json!(1);
    assert!(serde_json::from_value::<CoreLimits>(value).is_err());

    let mut value = serde_json::to_value(CoreLimits::default()).expect("serialize");
    value["mailbox_capacity"] = serde_json::json!(0);
    assert!(serde_json::from_value::<CoreLimits>(value).is_err());
}
