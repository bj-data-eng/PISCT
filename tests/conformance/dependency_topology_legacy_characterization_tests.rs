use std::collections::BTreeSet;

use super::{
    dependency_topology_legacy_characterization::execute_fresh_legacy_characterization,
    dependency_topology_product_catalog::C05ProductCatalog,
};

#[test]
fn fresh_legacy_product_execution_projects_28_cleanup_closed_characterizations() {
    let characterization = execute_fresh_legacy_characterization()
        .expect("retained raw legacy product execution must remain independently observable");
    let catalog = C05ProductCatalog::load().expect("typed C05 product catalog must validate");
    let expected_ids = catalog
        .legacy_characterization_view()
        .cases()
        .iter()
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
