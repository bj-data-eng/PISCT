use std::collections::BTreeSet;

use super::{
    case_kernel::{
        CaseId as KernelCaseId, CaseKey, ExceptionalCapability, FixtureFacts,
        IndependentOracleState, KernelError, NormalizedPublicPreState, PreparationInputs,
        ScenarioId,
    },
    dependency_replanning_matrix::{CaseFamily, DependencyReplanningMatrix},
    dependency_topology_kernel::{
        DriverEvidenceAuthority, ProductDriverRegistration, RES03_EXCEPTION_JUSTIFICATION,
        SCENARIO_ID, TopologyEvidenceDivergence, TopologyKernelExecutionError,
        execute_topology_before_preparation_for_test, execute_topology_through_kernel,
        execute_topology_with_divergence_for_test, register_c05_product_cases,
    },
};

const MATRIX: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/plans/cycles/p04-server-owned-hierarchy-c05-topology-replanning-matrix.tsv"
));

fn matrix() -> DependencyReplanningMatrix {
    DependencyReplanningMatrix::parse(MATRIX).expect("reviewed C05 matrix must validate")
}

fn key(case_id: &str) -> CaseKey {
    CaseKey::new(
        ScenarioId::new(SCENARIO_ID).expect("stable scenario ID"),
        KernelCaseId::new(case_id).expect("validated matrix case ID"),
    )
}

fn preparation_inputs(case_id: &str) -> PreparationInputs {
    PreparationInputs::new(
        FixtureFacts::new(&format!("fixture:{case_id}")),
        NormalizedPublicPreState::new(&format!("pre:{case_id}")),
        IndependentOracleState::new(&format!("oracle:{case_id}")),
    )
}

#[test]
fn product_rows_register_once_while_coordination_rows_remain_inert() {
    let suite = register_c05_product_cases().expect("C05 product registry must validate");

    for row in matrix().cases() {
        let case_id = row.id().as_str();
        let admission = suite.try_admit_execution(&key(&case_id));
        if row.family() == CaseFamily::Coverage {
            assert_eq!(
                admission,
                Err(KernelError::UnknownCase(key(&case_id))),
                "historical coordination row {case_id} must remain inert"
            );
            assert!(suite.registration(&case_id).is_none());
        } else {
            assert!(
                matches!(admission, Err(KernelError::PreparationRequired(_))),
                "product row {case_id} must be registered exactly once"
            );
            let registration = suite
                .registration(&case_id)
                .expect("matrix-backed product registration");
            assert_eq!(registration.expected_result(), row.expected_result());
        }
    }
}

#[test]
fn res03_requires_private_interruption_without_driver_owned_evidence() {
    let suite = register_c05_product_cases().expect("C05 product registry must validate");
    let registration = suite
        .registration("RES-03")
        .expect("RES-03 product registration");

    assert_eq!(
        registration.driver(),
        &ProductDriverRegistration::Exceptional {
            capability: ExceptionalCapability::PrivateInterruption,
            justification: RES03_EXCEPTION_JUSTIFICATION.into(),
            evidence_authority: DriverEvidenceAuthority::ActualTransportAndReadbackOnly,
        }
    );
}

#[test]
fn matrix_program_expectation_and_driver_keys_form_one_bijection() {
    let matrix = matrix();
    let product_keys = matrix
        .cases()
        .iter()
        .filter(|row| row.family() != CaseFamily::Coverage)
        .map(|row| key(&row.id().as_str()))
        .collect::<BTreeSet<_>>();
    let mut suite = register_c05_product_cases().expect("C05 product registry must validate");
    let ordered_product_ids = matrix
        .cases()
        .iter()
        .filter(|row| row.family() != CaseFamily::Coverage)
        .map(|row| row.id().as_str())
        .collect::<Vec<_>>();
    let registered_order = suite
        .product_registrations()
        .iter()
        .map(|registration| registration.case_id().to_owned())
        .collect::<Vec<_>>();
    let registered_keys = suite
        .product_registrations()
        .iter()
        .map(|registration| key(registration.case_id()))
        .collect::<BTreeSet<_>>();
    let driver_keys = suite
        .declarative_program_keys()
        .union(suite.exceptional_driver_keys())
        .cloned()
        .collect::<BTreeSet<_>>();

    assert_eq!(registered_order, ordered_product_ids);
    assert_eq!(registered_keys, product_keys);
    assert_eq!(suite.expectation_keys(), &product_keys);
    assert_eq!(driver_keys, product_keys);
    assert!(
        suite
            .declarative_program_keys()
            .is_disjoint(suite.exceptional_driver_keys()),
        "each product key must select one driver kind"
    );
    for row in matrix
        .cases()
        .iter()
        .filter(|row| row.family() != CaseFamily::Coverage)
    {
        let case_id = row.id().as_str();
        suite
            .prepare(&key(&case_id), preparation_inputs(&case_id))
            .expect("independent expectation must prepare before transport");
    }
}

#[test]
fn ten_topology_cases_close_through_kernel_with_zero_residue() {
    let run = execute_topology_through_kernel()
        .expect("the ten valid topology programs must close through the case kernel");
    let expected_ids = [
        "TOP-01", "TOP-02", "TOP-03", "TOP-04", "TOP-05", "TOP-06", "TOP-07", "TOP-08", "TOP-09",
        "TOP-10",
    ];
    let actual_ids = run
        .receipts()
        .iter()
        .map(|receipt| receipt.view().key().case_id().as_str())
        .collect::<Vec<_>>();

    assert_eq!(actual_ids, expected_ids);
    assert_eq!(
        actual_ids.iter().copied().collect::<BTreeSet<_>>().len(),
        10
    );
    for receipt in run.receipts() {
        let evidence = receipt.view();
        let raw: serde_json::Value = serde_json::from_str(evidence.raw_result().as_str())
            .expect("raw topology driver evidence must be compact JSON");
        let operations = raw["operations"]
            .as_array()
            .expect("actual public operation trace");
        let target = raw["target"].as_str().expect("actual public target");
        let expected_raw = format!(
            "{{\"operations\":{},\"target\":{},\"class\":{{\"kind\":\"success\"}}}}",
            serde_json::to_string(operations).expect("operation trace JSON"),
            serde_json::to_string(target).expect("target JSON"),
        );

        assert_eq!(evidence.raw_result().as_str(), expected_raw);
        assert_eq!(target, "P01");
        assert_eq!(raw["class"]["kind"], "success");
        assert_eq!(
            evidence
                .operation_trace()
                .operations()
                .iter()
                .map(|operation| operation.as_ref())
                .collect::<Vec<_>>(),
            operations
                .iter()
                .map(|operation| operation.as_str().expect("public tool name"))
                .collect::<Vec<_>>()
        );
        let pre: serde_json::Value = serde_json::from_str(evidence.public_pre_state().as_str())
            .expect("normalized public topology pre-readback");
        let post: serde_json::Value =
            serde_json::from_str(evidence.public_readback().normalized().as_str())
                .expect("normalized public topology post-readback");
        assert_eq!(pre["target"], "P01");
        assert_eq!(post["target"], "P01");
        assert!(pre["dependencies"].is_array());
        assert!(post["dependencies"].is_array());
        assert!(pre["eligible"].is_array());
        assert!(post["eligible"].is_array());
        assert!(pre["task_lifecycle"].is_array());
        assert!(post["task_lifecycle"].is_array());
        assert_eq!(
            evidence.public_readback().request(),
            evidence.driver_readback_request()
        );
        assert_eq!(
            evidence.cleanup().closed_resources(),
            evidence.registered_resources()
        );
        assert!(evidence.cleanup().residual_resources().is_empty());
        assert!(!evidence.cleanup().retained_diagnostic_fixture());
    }
}

#[test]
fn topology_transport_before_preparation_produces_no_receipt() {
    let evidence = execute_topology_before_preparation_for_test()
        .expect("the unprepared real topology boundary must fail closed");

    assert_eq!(
        evidence.failure,
        TopologyKernelExecutionError::PreparationRequired
    );
    assert!(!evidence.transport_entered);
    assert!(evidence.public_operations.is_empty());
}

#[test]
fn topology_result_or_readback_divergence_blocks_kernel_credit() {
    assert_eq!(
        execute_topology_with_divergence_for_test(TopologyEvidenceDivergence::RawResult),
        Err(TopologyKernelExecutionError::RawResultDivergence)
    );
    assert_eq!(
        execute_topology_with_divergence_for_test(TopologyEvidenceDivergence::PublicReadback),
        Err(TopologyKernelExecutionError::PublicReadbackDivergence)
    );
    for divergence in [
        TopologyEvidenceDivergence::MissingOperation,
        TopologyEvidenceDivergence::ExtraOperation,
        TopologyEvidenceDivergence::ReorderedOperations,
    ] {
        assert_eq!(
            execute_topology_with_divergence_for_test(divergence),
            Err(TopologyKernelExecutionError::OperationTraceDivergence)
        );
    }
}
