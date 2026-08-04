use std::collections::BTreeSet;

use super::{
    dependency_replanning_matrix::{CaseFamily, DependencyReplanningMatrix},
    dependency_topology_legacy_characterization::execute_fresh_legacy_characterization,
};

const MATRIX: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/plans/cycles/p04-server-owned-hierarchy-c05-topology-replanning-matrix.tsv"
));

#[test]
fn fresh_legacy_product_execution_projects_28_cleanup_closed_characterizations() {
    let characterization = execute_fresh_legacy_characterization()
        .expect("retained raw legacy product execution must remain independently observable");
    let matrix = DependencyReplanningMatrix::parse(MATRIX)
        .expect("the immutable historical C05 artifact must parse");
    let expected_ids = matrix
        .cases()
        .iter()
        .filter(|row| row.family() != CaseFamily::Coverage)
        .map(|row| row.id().as_str())
        .collect::<Vec<_>>();
    let observed_ids = characterization
        .iter()
        .map(|observation| observation.case_id.clone())
        .collect::<Vec<_>>();

    assert_eq!(observed_ids, expected_ids);
    assert_eq!(observed_ids.iter().collect::<BTreeSet<_>>().len(), 28,);
    for observation in characterization {
        assert!(
            observation.cleanup_closed,
            "{} leaked residue",
            observation.case_id
        );
        assert!(!observation.public_request.is_empty());
        assert_eq!(
            observation.raw_result["operations"],
            serde_json::json!(observation.public_request),
        );
        assert!(observation.raw_result["class"]["kind"].is_string());
        assert!(observation.pre_readback.is_object());
        assert!(observation.post_readback.is_object());
        assert!(!observation.required_readback.is_empty());
    }
}
