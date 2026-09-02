use super::{BuildError, CoreError, ErrorKind, Phase};

#[test]
fn errors_retain_stable_classification_and_phase() {
    let build = BuildError::invalid("invalid limits");
    assert_eq!(build.kind(), ErrorKind::InvalidConfiguration);
    assert_eq!(build.phase(), Phase::Construction);

    let core = CoreError::message(ErrorKind::Persistence, Phase::Persist, "write failed");
    assert_eq!(core.kind(), ErrorKind::Persistence);
    assert_eq!(core.phase(), Phase::Persist);
}

#[test]
fn stable_enums_use_canonical_wire_names() {
    assert_eq!(
        serde_json::to_string(&ErrorKind::CommitOutcomeUnknown).expect("serialize"),
        "\"commit_outcome_unknown\""
    );
    assert_eq!(
        serde_json::from_str::<Phase>("\"planning\"").expect("deserialize"),
        Phase::Planning
    );
}
