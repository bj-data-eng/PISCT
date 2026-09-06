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

#[test]
fn capacity_above_tokio_maximum_is_rejected_at_construction() {
    assert!(
        CoreLimits::new(
            1,
            1,
            1,
            1,
            1,
            1,
            1,
            1,
            1,
            1,
            tokio::sync::Semaphore::MAX_PERMITS + 1
        )
        .is_err()
    );
}

#[test]
fn capacity_usize_maximum_is_rejected_at_construction() {
    assert!(CoreLimits::new(1, 1, 1, 1, 1, 1, 1, 1, 1, 1, usize::MAX).is_err());
}

#[test]
fn capacity_zero_is_rejected_at_construction() {
    assert!(CoreLimits::new(1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0).is_err());
}

#[test]
fn capacity_wire_rejects_zero_and_values_above_tokio_maximum() {
    for capacity in [0, tokio::sync::Semaphore::MAX_PERMITS + 1, usize::MAX] {
        let mut value = serde_json::to_value(CoreLimits::default()).expect("valid limits");
        value["mailbox_capacity"] = serde_json::json!(capacity);
        assert!(
            serde_json::from_value::<CoreLimits>(value).is_err(),
            "deserialization accepted mailbox capacity {capacity}"
        );
    }
}

#[test]
fn capacity_intrinsic_decoding_keeps_operational_admission_valid() {
    let limits = CoreLimits::intrinsic_decode();
    assert!((1..=tokio::sync::Semaphore::MAX_PERMITS).contains(&limits.mailbox_capacity()));
    limits
        .validate()
        .expect("intrinsic limits obey the owner invariant");
    assert_eq!(limits.max_document_bytes(), usize::MAX);
    assert_eq!(limits.max_sections_per_document(), usize::MAX);
    assert_eq!(limits.max_document_depth(), crate::path::MAX_CLAUSE_DEPTH);
}

#[test]
fn capacity_limit_does_not_narrow_semantic_bounds() {
    let limits = CoreLimits::new(
        usize::MAX,
        usize::MAX,
        usize::MAX,
        crate::path::MAX_CLAUSE_DEPTH,
        usize::MAX,
        usize::MAX,
        usize::MAX,
        usize::MAX,
        usize::MAX,
        usize::MAX,
        1,
    )
    .expect("existing semantic ranges");
    let encoded = serde_json::to_vec(&limits).expect("serialized limits");
    assert_eq!(
        serde_json::from_slice::<CoreLimits>(&encoded).expect("decoded limits"),
        limits
    );
}

#[test]
fn capacity_wire_rejects_missing_duplicate_and_unknown_fields() {
    let mut missing = serde_json::to_value(CoreLimits::default()).expect("valid limits");
    missing
        .as_object_mut()
        .expect("limits object")
        .remove("mailbox_capacity");
    assert!(serde_json::from_value::<CoreLimits>(missing).is_err());
    let json = serde_json::to_string(&CoreLimits::default()).expect("valid limits");
    for extra in ["\"mailbox_capacity\":64", "\"unknown_limit\":1"] {
        let invalid = format!("{},{extra}}}", &json[..json.len() - 1]);
        assert!(serde_json::from_str::<CoreLimits>(&invalid).is_err());
    }
}
