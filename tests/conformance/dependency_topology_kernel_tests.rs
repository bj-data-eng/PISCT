use std::{
    collections::BTreeSet,
    io::Write,
    process::{Command, Stdio},
};

use serde::{Deserialize, Serialize};

use super::{
    case_kernel::{
        CaseId as KernelCaseId, CaseKey, CoverageRejectionKind, DriverBindingEvidence,
        ExceptionalCapability, KernelError, RegistryError, ScenarioId,
    },
    dependency_topology_kernel::{
        C05KernelReportMutationOutcome, InvalidTopologyEvidenceDivergence,
        P04_C07_C05_KERNEL_REPORT_SHA256, PartialBatchMutationBoundary, PartialBatchMutationHalf,
        ProductRegistrationError, ReplanningReadbackDivergence, Res03ReadbackDivergence,
        SCENARIO_ID, TopologyEvidenceDivergence, TopologyKernelExecutionError,
        execute_invalid_topology_through_kernel, execute_invalid_topology_with_divergence_for_test,
        execute_partial_batch_evidence_mutation_for_test,
        execute_partial_batch_half_evidence_mutation_for_test, execute_replanning_through_kernel,
        execute_replanning_with_actual_readback_divergence_for_test, execute_res03_through_kernel,
        execute_res03_with_actual_readback_divergence_for_test,
        execute_res03_without_prepared_intent_for_test,
        execute_topology_before_preparation_for_test, execute_topology_through_kernel,
        execute_topology_with_divergence_for_test,
        probe_divergent_program_after_expectation_selection_for_test,
        probe_duplicate_and_missing_product_bindings_before_transport,
        probe_fresh_legacy_claim_boundary, probe_mutated_actual_evidence_for_kernel_report,
        probe_post_receipt_interruption_report_authority, prove_fresh_legacy_kernel_equivalence,
        register_c05_product_cases, render_equal_c05_kernel_reports,
    },
    dependency_topology_model::{CaseFamily, ExpectedResult},
    dependency_topology_product_catalog::C05ProductCatalog,
};

fn product_catalog() -> C05ProductCatalog {
    C05ProductCatalog::load().expect("typed C05 product catalog must validate")
}

#[test]
fn kernel_receipts_match_fresh_legacy_characterization_for_28_product_cases() {
    let equivalence = prove_fresh_legacy_kernel_equivalence()
        .expect("fresh legacy and independent kernel evidence must compare field-for-field");

    assert_eq!(equivalence.compared_cases(), 28);
    assert_eq!(equivalence.characterization_cases(), 28);
    assert_eq!(equivalence.admitted_kernel_receipts(), 28);
}

#[test]
fn ordinary_driver_divergence_cannot_change_prepared_product_expectation() {
    let probe = probe_divergent_program_after_expectation_selection_for_test()
        .expect("the typed divergent program must reach execution after expectation selection");

    assert_eq!(
        probe.selected_raw_result(),
        probe.reselected_raw_result(),
        "the expected raw result changed when only the executable program changed"
    );
    assert_eq!(
        probe.selected_public_readback(),
        probe.reselected_public_readback(),
        "the expected public readback changed when only the executable program changed"
    );
    assert_eq!(
        probe.failure(),
        Some(&TopologyKernelExecutionError::OperationTraceDivergence),
        "the real divergent transport must be rejected from its actual operation trace"
    );
    assert!(!probe.receipt_minted());
    assert_eq!(
        probe.coverage_admission_rejection(),
        Some(&CoverageRejectionKind::NonAuthoritativeClaim)
    );
}

#[test]
fn equal_kernel_receipts_render_byte_identical_28_case_report() {
    let catalog = product_catalog();
    let matrix = catalog.kernel_view();
    let topology = execute_topology_through_kernel()
        .expect("topology receipts must close through the authoritative registry");
    let invalid = execute_invalid_topology_through_kernel()
        .expect("invalid-topology receipts must close through the authoritative registry");
    let replanning = execute_replanning_through_kernel()
        .expect("replanning receipts must close through the authoritative registry");
    let resumption = execute_res03_through_kernel()
        .expect("RES-03 must close through the authoritative registry");
    let authoritative_receipts = topology
        .receipts()
        .iter()
        .chain(invalid.receipts())
        .chain(replanning.receipts())
        .chain(resumption.receipts())
        .collect::<Vec<_>>();
    let product_rows = matrix.cases().iter().collect::<Vec<_>>();
    assert_eq!(product_rows.len(), authoritative_receipts.len());

    let reports = render_equal_c05_kernel_reports()
        .expect("admitted cleanup-closed receipts must render the successor report");

    let canonical = reports.canonical();
    assert_eq!(canonical, reports.reordered());
    assert!(canonical.starts_with(b"c05_kernel_report=v1\n"));
    assert!(canonical.ends_with(b"\n"));
    assert!(!canonical.contains(&b'\r'));
    assert_eq!(canonical.iter().filter(|byte| **byte == b'\n').count(), 29);
    let text = std::str::from_utf8(canonical).expect("the report contract is UTF-8");
    let lines = text.lines().collect::<Vec<_>>();
    assert_eq!(lines[0], "c05_kernel_report=v1");
    assert_eq!(lines.len(), 29);

    let mut observed_keys = BTreeSet::new();
    for ((line, matrix_row), receipt) in lines[1..]
        .iter()
        .zip(product_rows)
        .zip(authoritative_receipts)
    {
        let row: ParsedKernelReportRow =
            serde_json::from_str(line).expect("each successor row is one compact JSON object");
        assert_eq!(
            serde_json::to_string(&row).expect("canonical row serialization"),
            *line,
            "row key order and compact escaping are exact"
        );
        let evidence = receipt.view();
        let expected_id = matrix_row.id().as_str();
        assert_eq!(evidence.key().case_id().as_str(), expected_id);
        assert_eq!(
            row.case_key,
            format!(
                "{}/{}",
                evidence.key().scenario_id().as_str(),
                evidence.key().case_id().as_str()
            )
        );
        assert!(observed_keys.insert(row.case_key.clone()));
        let family = match matrix_row.family() {
            CaseFamily::Topology => "topology",
            CaseFamily::InvalidTopology => "invalid-topology",
            CaseFamily::Replanning => "replanning",
            CaseFamily::Resumption => "resumption",
        };
        assert_eq!(row.family, family);
        assert_eq!(row.family, evidence.family().as_str());
        let expected_result_class = match matrix_row.expected_result() {
            ExpectedResult::Success => "success",
            ExpectedResult::CoordinationRejected => "coordination_rejected",
            ExpectedResult::StaleGeneration => "stale_generation",
            ExpectedResult::RetryableBackendFailure => "retryable_backend_failure",
            ExpectedResult::AuthorizationDenied => {
                panic!("authorization denial is outside the C05 product report")
            }
        };
        assert_eq!(row.result_class, expected_result_class);
        let actual_raw: serde_json::Value = serde_json::from_str(evidence.raw_result().as_str())
            .expect("receipt raw result is JSON");
        assert_eq!(row.result_class, actual_raw["class"]["kind"]);
        assert_eq!(
            row.operations,
            evidence
                .operation_trace()
                .operations()
                .iter()
                .map(|operation| operation.as_ref().to_owned())
                .collect::<Vec<_>>()
        );
        assert_eq!(row.pre_readback, evidence.public_pre_state().as_str());
        assert_eq!(
            row.post_readback,
            evidence.public_readback().normalized().as_str()
        );
        assert_eq!(row.required_readback, matrix_row.required_readback());
        assert_eq!(row.required_readback, evidence.required_readback().as_str());
        let (binding, interruption) = match evidence.binding() {
            DriverBindingEvidence::Declarative => ("declarative", None),
            DriverBindingEvidence::Exceptional(ExceptionalCapability::PrivateInterruption) => (
                "private-interruption",
                evidence
                    .interruption()
                    .map(|interruption| ParsedKernelReportInterruption {
                        classification: interruption.classification().to_owned(),
                        point: interruption.point().to_owned(),
                    }),
            ),
            DriverBindingEvidence::Exceptional(capability) => {
                panic!("unsupported C05 report capability: {capability:?}")
            }
        };
        assert_eq!(row.binding, binding);
        assert_eq!(row.interruption, interruption);
        assert_eq!(
            row.cleanup.closed_resources,
            evidence
                .cleanup()
                .closed_resources()
                .iter()
                .map(|resource| resource.as_str().to_owned())
                .collect::<Vec<_>>()
        );
        assert!(
            row.cleanup
                .closed_resources
                .windows(2)
                .all(|pair| pair[0] < pair[1]),
            "closed resources are lexically sorted and unique"
        );
        assert_eq!(
            row.cleanup.residual_resources,
            evidence
                .cleanup()
                .residual_resources()
                .iter()
                .map(|resource| resource.as_str().to_owned())
                .collect::<Vec<_>>()
        );
        assert_eq!(
            row.cleanup.retained_diagnostic_fixture,
            evidence.cleanup().retained_diagnostic_fixture()
        );
        assert_eq!(
            evidence.cleanup().closed_resources(),
            evidence.registered_resources()
        );
        assert!(evidence.cleanup().residual_resources().is_empty());
        assert!(!evidence.cleanup().retained_diagnostic_fixture());
    }
    assert_eq!(observed_keys.len(), 28);
    assert_eq!(canonical.len(), 61_931);
    assert_eq!(
        super::test_digest::digest_hex(canonical),
        P04_C07_C05_KERNEL_REPORT_SHA256,
        "the independent SHA-256 utility freezes only the semantically validated report bytes"
    );
    if let Some(system_digest) = system_sha256(canonical) {
        assert_eq!(
            system_digest, P04_C07_C05_KERNEL_REPORT_SHA256,
            "the installed system SHA-256 utility independently hashes the complete report bytes"
        );
    }
}

fn system_sha256(bytes: &[u8]) -> Option<String> {
    for (program, arguments) in [("shasum", &["-a", "256"][..]), ("sha256sum", &[][..])] {
        let mut child = match Command::new(program)
            .args(arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
        {
            Ok(child) => child,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => panic!("failed to start installed {program}: {error}"),
        };
        child
            .stdin
            .take()
            .expect("piped SHA-256 stdin")
            .write_all(bytes)
            .expect("write complete report to SHA-256 utility");
        let output = child
            .wait_with_output()
            .expect("wait for installed SHA-256 utility");
        assert!(output.status.success(), "{program} must hash report bytes");
        let digest = std::str::from_utf8(&output.stdout)
            .expect("SHA-256 utility output is UTF-8")
            .split_whitespace()
            .next()
            .expect("SHA-256 utility emits a digest");
        return Some(format!("sha256:{digest}"));
    }
    None
}

#[test]
fn mutated_actual_evidence_changes_or_rejects_kernel_report() {
    let outcome = probe_mutated_actual_evidence_for_kernel_report()
        .expect("the actual receipt-evidence mutation must reach the report boundary");

    assert!(matches!(outcome, C05KernelReportMutationOutcome::Rejected));
}

#[test]
fn post_receipt_interruption_values_cannot_determine_or_change_report() {
    let reports = probe_post_receipt_interruption_report_authority()
        .expect("the same admitted receipts must render without post-receipt authority");

    assert_eq!(
        reports.captured(),
        reports.varied(),
        "varying post-receipt interruption evidence changed the receipt-derived report"
    );
    assert_eq!(
        reports.captured(),
        reports.omitted(),
        "omitting post-receipt interruption evidence changed the receipt-derived report"
    );
    assert_eq!(
        reports.res03_classification(),
        "lifecycle.planning_snapshot_proposed"
    );
    assert_eq!(reports.res03_point(), "before_commit");
    assert_eq!(
        reports.ordinary_interruption_count(),
        0,
        "ordinary minted receipts must carry no interruption evidence"
    );
    let res03_row: ParsedKernelReportRow = std::str::from_utf8(reports.captured())
        .expect("receipt-derived report is UTF-8")
        .lines()
        .last()
        .and_then(|line| serde_json::from_str(line).ok())
        .expect("the final receipt-derived report row is RES-03 JSON");
    assert_eq!(
        res03_row.interruption,
        Some(ParsedKernelReportInterruption {
            classification: reports.res03_classification().to_owned(),
            point: reports.res03_point().to_owned(),
        })
    );
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ParsedKernelReportRow {
    case_key: String,
    family: String,
    result_class: String,
    operations: Vec<String>,
    pre_readback: String,
    post_readback: String,
    required_readback: String,
    interruption: Option<ParsedKernelReportInterruption>,
    binding: String,
    cleanup: ParsedKernelReportCleanup,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ParsedKernelReportInterruption {
    classification: String,
    point: String,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ParsedKernelReportCleanup {
    closed_resources: Vec<String>,
    residual_resources: Vec<String>,
    retained_diagnostic_fixture: bool,
}

fn key(case_id: &str) -> CaseKey {
    CaseKey::new(
        ScenarioId::new(SCENARIO_ID).expect("stable scenario ID"),
        KernelCaseId::new(case_id).expect("validated matrix case ID"),
    )
}

#[test]
fn coordination_rows_cannot_register_mint_report_or_earn_credit() {
    let suite = register_c05_product_cases().expect("C05 product registry must validate");
    let report = render_equal_c05_kernel_reports()
        .expect("kernel receipts must independently render the successor report");

    let coordination_key = key("COV-01");
    assert_eq!(
        suite.try_admit_execution(&coordination_key),
        Err(KernelError::UnknownCase(coordination_key.clone())),
    );
    assert_eq!(
        suite.reject_non_receipt_credit(coordination_key),
        CoverageRejectionKind::NonAuthoritativeClaim,
    );
    assert!(!report.canonical().windows(4).any(|bytes| bytes == b"COV-"));
    assert_eq!(
        std::str::from_utf8(report.canonical())
            .expect("kernel report is UTF-8")
            .lines()
            .count(),
        29,
    );
}

#[test]
fn legacy_and_kernel_receipts_cannot_be_combined() {
    let probe = probe_fresh_legacy_claim_boundary()
        .expect("legacy evidence must be rejected before kernel receipts close coverage");

    assert_eq!(probe.characterization_claims(), 28);
    assert_eq!(
        probe.rejection_kinds(),
        vec![CoverageRejectionKind::NonAuthoritativeClaim; 28]
    );
    assert_eq!(probe.retained_diagnostic_claims(), 28);
    assert_eq!(probe.rejected_claim_receipts(), 0);
    assert_eq!(probe.unexecuted_after_legacy_claims(), 28);
    assert_eq!(probe.credited_kernel_receipts(), 28);
    assert_eq!(
        std::str::from_utf8(probe.authoritative_report())
            .expect("receipt-only report is UTF-8")
            .lines()
            .count(),
        29,
    );
}

#[test]
fn res03_requires_private_interruption_without_driver_owned_evidence() {
    let run = execute_res03_through_kernel()
        .expect("RES-03 must execute through its authoritative exceptional binding");
    let [receipt] = run.receipts() else {
        panic!("RES-03 must mint one authoritative receipt");
    };
    let evidence = receipt.view();

    assert_eq!(
        evidence.binding(),
        &DriverBindingEvidence::Exceptional(ExceptionalCapability::PrivateInterruption)
    );
    let interruption = evidence
        .interruption()
        .expect("the minted receipt must retain actual interruption evidence");
    assert_eq!(
        interruption.classification(),
        "lifecycle.planning_snapshot_proposed"
    );
    assert_eq!(interruption.point(), "before_commit");
    assert_eq!(run.interruption().failure_interruption(), "before_commit");
    assert_eq!(
        evidence.cleanup().closed_resources(),
        evidence.registered_resources()
    );
    assert!(evidence.cleanup().residual_resources().is_empty());
}

#[test]
fn duplicate_or_missing_product_binding_is_rejected_before_transport() {
    let probe = probe_duplicate_and_missing_product_bindings_before_transport()
        .expect("typed catalog fault probes must reach registry validation");
    assert_eq!(
        probe.duplicate_error(),
        &ProductRegistrationError::Registry(RegistryError::ExpectationBindingCount {
            key: key("TOP-01"),
            actual: 2,
        })
    );
    assert_eq!(
        probe.missing_error(),
        &ProductRegistrationError::Registry(RegistryError::DriverBindingCount {
            key: key("RES-03"),
            actual: 0,
        })
    );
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

#[test]
fn fourteen_invalid_graph_cases_close_with_exact_result_and_readback() {
    let run = execute_invalid_topology_through_kernel()
        .expect("all fourteen invalid graph programs must close through the case kernel");
    let expected_ids = [
        "NEG-01", "NEG-02", "NEG-03", "NEG-04", "NEG-05", "NEG-06", "NEG-07", "NEG-08", "NEG-09",
        "NEG-10", "NEG-11", "NEG-12", "NEG-13", "NEG-14",
    ];
    let actual_ids = run
        .receipts()
        .iter()
        .map(|receipt| receipt.view().key().case_id().as_str())
        .collect::<Vec<_>>();

    assert_eq!(actual_ids, expected_ids);
    for receipt in run.receipts() {
        let evidence = receipt.view();
        let raw: serde_json::Value = serde_json::from_str(evidence.raw_result().as_str())
            .expect("invalid graph result must be compact actual JSON");
        let operations = raw["operations"]
            .as_array()
            .expect("complete actual public operation trace");
        assert_eq!(raw["target"], "P01");
        assert!(matches!(
            raw["class"]["kind"].as_str(),
            Some("success" | "coordination_rejected" | "stale_generation")
        ));
        assert!(
            evidence
                .raw_result()
                .as_str()
                .starts_with("{\"operations\":")
        );
        assert!(
            evidence
                .raw_result()
                .as_str()
                .contains("],\"target\":\"P01\",\"class\":{\"kind\":")
        );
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
            .expect("normalized invalid graph pre-readback");
        let post: serde_json::Value =
            serde_json::from_str(evidence.public_readback().normalized().as_str())
                .expect("normalized invalid graph post-readback");
        assert_eq!(pre["owner_client"], "stdio:primary");
        assert_eq!(pre["owner_target"], "P01");
        assert_eq!(pre["owner_workspace_matches_state"], true);
        assert_eq!(post["document_unchanged"], true);
        assert_eq!(post["foreign_project_unchanged"], true);
        let class = raw["class"]["kind"].as_str().expect("closed result class");
        if matches!(class, "coordination_rejected" | "stale_generation") {
            assert_eq!(
                post, pre,
                "rejected or stale edit requires exact no-effect readback"
            );
        }
        if class == "stale_generation" {
            assert_eq!(raw["class"]["expected"], 0);
            assert_eq!(raw["class"]["observed"], 1);
            assert_eq!(raw["class"].as_object().expect("stale class").len(), 3);
        } else {
            assert_eq!(raw["class"].as_object().expect("result class").len(), 1);
        }
        assert_eq!(
            evidence.public_readback().request(),
            evidence.driver_readback_request()
        );
        assert_eq!(
            evidence.cleanup().closed_resources(),
            evidence.registered_resources()
        );
        assert!(evidence.cleanup().residual_resources().is_empty());
    }

    let neg01 = run.receipts()[0].view();
    let neg01_post: serde_json::Value =
        serde_json::from_str(neg01.public_readback().normalized().as_str())
            .expect("NEG-01 post-readback");
    assert_eq!(
        neg01_post["state"]["dependencies"],
        serde_json::json!([[2, 1]])
    );
    assert_eq!(neg01_post["state"]["lifecycle_revision"], 1);
    let neg12 = run.receipts()[11].view();
    let neg12_post: serde_json::Value =
        serde_json::from_str(neg12.public_readback().normalized().as_str())
            .expect("NEG-12 post-readback");
    assert_eq!(neg12_post["candidate_active"], true);
    assert_eq!(neg12_post["state"]["stage"], "replanning_review");
}

#[test]
fn rejected_dependency_edit_without_no_effect_readback_produces_no_receipt() {
    assert_eq!(
        execute_invalid_topology_with_divergence_for_test(
            InvalidTopologyEvidenceDivergence::MissingNoEffectReadback,
        ),
        Err(TopologyKernelExecutionError::PublicReadbackDivergence)
    );
}

#[test]
fn partial_batch_effect_cannot_earn_kernel_credit() {
    let partial = execute_partial_batch_evidence_mutation_for_test()
        .expect("NEG-13 must expose its typed captured-evidence mutation");
    assert_eq!(
        partial.failure(),
        Some(&TopologyKernelExecutionError::PublicReadbackDivergence),
        "a captured document-half mutation must diverge from the prepared atomic readback"
    );
    assert!(!partial.receipt_minted());
    assert_eq!(
        partial.coverage_admission_rejection(),
        Some(&CoverageRejectionKind::NonAuthoritativeClaim),
    );
    assert!(
        partial
            .coverage_incomplete()
            .unexecuted()
            .iter()
            .any(|entry| {
                entry.key().case_id().as_str() == "NEG-13"
                    && entry.obligation().as_str() == "c05-neg-13"
            }),
        "the real coverage audit must retain NEG-13 as uncredited"
    );

    assert_eq!(
        partial.mutation_provenance().boundary(),
        PartialBatchMutationBoundary::CaseDriverCapturedNormalizedEvidence,
    );
    assert_eq!(
        partial.mutation_provenance().half(),
        PartialBatchMutationHalf::ValidDocument,
    );

    let genuine = partial.genuine_driver();
    let arguments = genuine.coordinator_edit_arguments();
    assert!(
        arguments["document_operations"]
            .as_array()
            .is_some_and(|operations| !operations.is_empty()),
        "the actual wire request must contain the valid document half"
    );
    assert!(
        arguments["dependency_operations"]
            .as_array()
            .is_some_and(|operations| !operations.is_empty()),
        "the actual wire request must contain the rejected dependency half"
    );
    assert_eq!(
        genuine
            .production_response()
            .pointer("/result/structuredContent/code")
            .and_then(serde_json::Value::as_str),
        Some("coordination_rejected"),
    );
    assert!(
        !genuine
            .production_response()
            .to_string()
            .contains("faulted"),
        "captured evidence must retain the unchanged production response"
    );
    assert_eq!(
        genuine
            .operation_trace()
            .iter()
            .filter(|operation| operation.as_str() == "coordinator_edit")
            .count(),
        1,
        "one full mixed coordinator_edit must cross stdio"
    );
    let genuine_pre: serde_json::Value = serde_json::from_str(genuine.public_pre_readback())
        .expect("genuine partial-batch pre-readback");
    let genuine_post: serde_json::Value = serde_json::from_str(genuine.public_post_readback())
        .expect("genuine partial-batch post-readback");
    assert_eq!(genuine_post["state"], genuine_pre["state"]);
    assert_eq!(genuine_post["assignments"], genuine_pre["assignments"]);
    assert_eq!(genuine_post["document"], genuine_pre["document"]);

    let driver = partial.mutated_driver();
    assert_eq!(driver.production_response(), genuine.production_response());
    assert_eq!(
        driver.operation_trace(),
        [
            "coordinator_status",
            "document_read",
            "coordinator_edit",
            "coordinator_status",
            "coordinator_status",
            "document_read",
        ],
        "the genuine mixed batch must be the only logical coordinator_edit"
    );
    let raw: serde_json::Value =
        serde_json::from_str(driver.raw_result()).expect("partial-batch RawDriverResult");
    assert_eq!(
        raw["operations"],
        serde_json::json!(driver.operation_trace())
    );
    assert_eq!(raw["target"], "P01");
    assert_eq!(raw["class"]["kind"], "coordination_rejected");

    let pre: serde_json::Value =
        serde_json::from_str(driver.public_pre_readback()).expect("partial-batch pre-readback");
    let post: serde_json::Value =
        serde_json::from_str(driver.public_post_readback()).expect("partial-batch post-readback");
    assert_eq!(pre["state"]["dependencies"], serde_json::json!([]));
    assert_eq!(post["state"]["dependencies"], serde_json::json!([]));
    assert_eq!(pre["state"]["lifecycle_revision"], 0);
    assert_eq!(post["state"]["lifecycle_revision"], 1);
    assert_eq!(pre["state"]["allocation_cursor"], 8);
    assert_eq!(post["state"]["allocation_cursor"], 8);
    assert_eq!(pre["state"]["stage"], "implementation");
    assert_eq!(post["state"]["stage"], "implementation");
    assert_eq!(post["assignments"], pre["assignments"]);
    assert_eq!(pre["document"]["generation"], 1);
    assert_eq!(pre["document"]["total_sections"], 1);
    assert_eq!(post["document"]["generation"], 2);
    assert_eq!(post["document"]["total_sections"], 2);
    assert_eq!(post["document"]["sections"][1]["number"], "02");
    assert_eq!(post["document"]["sections"][1]["heading"], "Atomic section");
    assert_eq!(post["document"]["sections"][1]["kind"], "narrative");
    assert_eq!(post["document_unchanged"], false);
    assert_eq!(post["foreign_project_unchanged"], true);
    assert_eq!(driver.cleanup().spawned_processes, 0);
    assert_eq!(driver.cleanup().database_residue, 0);

    let graph_partial = execute_partial_batch_half_evidence_mutation_for_test(
        PartialBatchMutationHalf::ValidDependency,
    )
    .expect("NEG-14 must expose its typed captured-evidence mutation");
    assert_eq!(
        graph_partial.failure(),
        Some(&TopologyKernelExecutionError::PublicReadbackDivergence)
    );
    assert!(!graph_partial.receipt_minted());
    assert_eq!(
        graph_partial.coverage_admission_rejection(),
        Some(&CoverageRejectionKind::NonAuthoritativeClaim),
    );
    assert!(
        graph_partial
            .coverage_incomplete()
            .unexecuted()
            .iter()
            .any(|entry| {
                entry.key().case_id().as_str() == "NEG-14"
                    && entry.obligation().as_str() == "c05-neg-14"
            }),
        "the real coverage audit must retain NEG-14 as uncredited"
    );
    assert_eq!(
        graph_partial.mutation_provenance().boundary(),
        PartialBatchMutationBoundary::CaseDriverCapturedNormalizedEvidence,
    );
    assert_eq!(
        graph_partial.mutation_provenance().half(),
        PartialBatchMutationHalf::ValidDependency,
    );
    let graph_genuine = graph_partial.genuine_driver();
    assert!(
        graph_genuine.coordinator_edit_arguments()["document_operations"]
            .as_array()
            .is_some_and(|operations| !operations.is_empty())
    );
    assert!(
        graph_genuine.coordinator_edit_arguments()["dependency_operations"]
            .as_array()
            .is_some_and(|operations| !operations.is_empty())
    );
    assert_eq!(
        graph_genuine
            .operation_trace()
            .iter()
            .filter(|operation| operation.as_str() == "coordinator_edit")
            .count(),
        1,
    );
    assert!(
        !graph_genuine
            .production_response()
            .to_string()
            .contains("faulted")
    );
    let graph_genuine_pre: serde_json::Value =
        serde_json::from_str(graph_genuine.public_pre_readback())
            .expect("genuine graph-half pre-readback");
    let graph_genuine_post: serde_json::Value =
        serde_json::from_str(graph_genuine.public_post_readback())
            .expect("genuine graph-half post-readback");
    assert_eq!(graph_genuine_post["state"], graph_genuine_pre["state"]);
    assert_eq!(
        graph_genuine_post["assignments"],
        graph_genuine_pre["assignments"]
    );
    assert_eq!(
        graph_genuine_post["document"],
        graph_genuine_pre["document"]
    );
    let graph_driver = graph_partial.mutated_driver();
    assert_eq!(
        graph_driver.production_response(),
        graph_genuine.production_response()
    );
    assert_eq!(graph_driver.operation_trace(), driver.operation_trace());
    let graph_raw: serde_json::Value =
        serde_json::from_str(graph_driver.raw_result()).expect("graph-half RawDriverResult");
    assert_eq!(
        graph_raw["operations"],
        serde_json::json!(graph_driver.operation_trace())
    );
    assert_eq!(graph_raw["class"]["kind"], "coordination_rejected");
    let graph_pre: serde_json::Value =
        serde_json::from_str(graph_driver.public_pre_readback()).expect("graph-half pre-readback");
    let graph_post: serde_json::Value = serde_json::from_str(graph_driver.public_post_readback())
        .expect("graph-half post-readback");
    assert_eq!(graph_pre["state"]["dependencies"], serde_json::json!([]));
    assert_eq!(
        graph_post["state"]["dependencies"],
        serde_json::json!([[2, 1]])
    );
    assert_eq!(graph_pre["state"]["lifecycle_revision"], 0);
    assert_eq!(graph_post["state"]["lifecycle_revision"], 1);
    assert_eq!(graph_pre["state"]["allocation_cursor"], 8);
    assert_eq!(graph_post["state"]["allocation_cursor"], 8);
    assert_eq!(graph_post["state"]["stage"], "implementation");
    assert_eq!(
        graph_post["assignments"][1]["dependencies"],
        serde_json::json!([1])
    );
    assert_eq!(graph_post["document"], graph_pre["document"]);
    assert_eq!(graph_post["document_unchanged"], true);
    assert_eq!(graph_driver.cleanup().spawned_processes, 0);
    assert_eq!(graph_driver.cleanup().database_residue, 0);

    assert_eq!(
        execute_invalid_topology_with_divergence_for_test(
            InvalidTopologyEvidenceDivergence::RawResult,
        ),
        Err(TopologyKernelExecutionError::RawResultDivergence)
    );
    for divergence in [
        InvalidTopologyEvidenceDivergence::Edge,
        InvalidTopologyEvidenceDivergence::Generation,
        InvalidTopologyEvidenceDivergence::Cursor,
        InvalidTopologyEvidenceDivergence::PostState,
    ] {
        assert_eq!(
            execute_invalid_topology_with_divergence_for_test(divergence),
            Err(TopologyKernelExecutionError::PublicReadbackDivergence)
        );
    }
}

#[test]
fn replanning_cases_require_prepared_successor_readback_before_receipt() {
    let run = execute_replanning_through_kernel()
        .expect("the three ordinary replanning programs must close through the shared kernel");
    let case_ids = run
        .receipts()
        .iter()
        .map(|receipt| receipt.view().key().case_id().as_str())
        .collect::<Vec<_>>();

    assert_eq!(case_ids, ["RPL-01", "RPL-02", "RPL-03"]);
    assert_eq!(case_ids.iter().copied().collect::<BTreeSet<_>>().len(), 3);
    for receipt in run.receipts() {
        let evidence = receipt.view();
        let raw: serde_json::Value = serde_json::from_str(evidence.raw_result().as_str())
            .expect("replanning RawDriverResult must be compact JSON");
        assert_eq!(raw["target"], "P01");
        assert!(matches!(
            raw["class"]["kind"].as_str(),
            Some("success" | "coordination_rejected")
        ));
        assert_eq!(
            evidence.public_readback().request(),
            evidence.driver_readback_request()
        );
        assert_eq!(
            evidence.cleanup().closed_resources(),
            evidence.registered_resources()
        );
        assert!(evidence.cleanup().residual_resources().is_empty());
    }

    let rpl01 = run.receipts()[0].view();
    let rpl01_pre: serde_json::Value =
        serde_json::from_str(rpl01.public_pre_state().as_str()).expect("RPL-01 pre-readback");
    let rpl01_post: serde_json::Value =
        serde_json::from_str(rpl01.public_readback().normalized().as_str())
            .expect("RPL-01 successor readback");
    assert_eq!(rpl01_pre["candidate_active"], false);
    assert_eq!(rpl01_post["candidate_active"], true);
    assert_eq!(rpl01_post["candidate_review_state"], "checked_out");
    assert_eq!(rpl01_post["candidate_review_matches_candidate"], true);

    for receipt in &run.receipts()[1..] {
        let evidence = receipt.view();
        assert_eq!(
            evidence.public_pre_state().as_str(),
            evidence.public_readback().normalized().as_str(),
            "frozen and nested candidate rejections require exact no-effect readback"
        );
    }

    for divergence in [
        ReplanningReadbackDivergence::PublicPre,
        ReplanningReadbackDivergence::PublicPost,
    ] {
        let mutation = execute_replanning_with_actual_readback_divergence_for_test(divergence)
            .expect("the actual replanning readback mutation probe must execute");
        assert_eq!(
            mutation.failure(),
            Some(&TopologyKernelExecutionError::PublicReadbackDivergence)
        );
        assert!(!mutation.receipt_minted());
        assert_eq!(
            mutation.coverage_admission_rejection(),
            Some(&CoverageRejectionKind::NonAuthoritativeClaim)
        );
    }
}

#[test]
fn private_interruption_driver_cannot_mint_or_credit_res03() {
    let evidence = execute_res03_without_prepared_intent_for_test()
        .expect("missing prepared intent must fail before private interruption control");

    assert_eq!(
        evidence.failure,
        TopologyKernelExecutionError::PreparationRequired
    );
    assert!(!evidence.driver_entered);
    assert!(!evidence.receipt_minted);
    assert_eq!(
        evidence.coverage_admission_rejection,
        Some(CoverageRejectionKind::NonAuthoritativeClaim)
    );
}

#[test]
fn res03_rollback_and_retry_close_with_zero_live_processes() {
    let run = execute_res03_through_kernel()
        .expect("RES-03 must close through its sole private-interruption driver and shared kernel");
    let [receipt] = run.receipts() else {
        panic!("RES-03 must mint exactly one authoritative kernel receipt");
    };
    let evidence = receipt.view();
    let raw: serde_json::Value = serde_json::from_str(evidence.raw_result().as_str())
        .expect("RES-03 RawDriverResult must be compact JSON");

    assert_eq!(evidence.key().case_id().as_str(), "RES-03");
    assert_eq!(
        raw["operations"],
        serde_json::json!(["coordinator_publish"])
    );
    assert_eq!(raw["target"], "P02");
    assert_eq!(raw["class"]["kind"], "retryable_backend_failure");
    assert_eq!(
        evidence.public_pre_state().as_str(),
        evidence.public_readback().normalized().as_str(),
        "before-commit interruption must leave exact public state unchanged"
    );
    assert_eq!(
        evidence.binding(),
        &super::case_kernel::DriverBindingEvidence::Exceptional(
            ExceptionalCapability::PrivateInterruption
        )
    );
    assert_eq!(
        evidence.cleanup().closed_resources(),
        evidence.registered_resources()
    );
    assert!(evidence.cleanup().residual_resources().is_empty());
    assert!(!evidence.cleanup().retained_diagnostic_fixture());
    let interruption = evidence
        .interruption()
        .expect("RES-03 receipt must retain actual interruption evidence");
    assert_eq!(
        interruption.classification(),
        "lifecycle.planning_snapshot_proposed"
    );
    assert_eq!(interruption.point(), "before_commit");
    let artifact = run.interruption();
    assert_eq!(artifact.failure_code(), "backend_error");
    assert!(artifact.failure_retryable());
    assert_eq!(artifact.failure_interruption(), "before_commit");
    assert_eq!(artifact.durable_pre_state(), artifact.durable_post_state());
    let durable_readback = evidence
        .durable_readback()
        .expect("RES-03 receipt must retain actual durable pre/post evidence");
    assert_eq!(
        durable_readback.pre_state().as_str(),
        artifact.durable_pre_state()
    );
    assert_eq!(
        durable_readback.post_state().as_str(),
        artifact.durable_post_state()
    );
    assert_eq!(artifact.retry_planning_event_delta(), 1);
    assert_eq!(artifact.retry_role_event_delta(), 1);
    assert_eq!(
        artifact
            .retry_public_readback()
            .pointer("/scope/lifecycle_stage")
            .and_then(serde_json::Value::as_str),
        Some("planning_review")
    );
    assert!(
        artifact
            .retry_public_readback()
            .pointer("/scope/planning/candidate")
            .is_some_and(|candidate| !candidate.is_null())
    );
    assert_eq!(artifact.cleanup().spawned_processes, 1);
    assert_eq!(artifact.cleanup().live_processes, 0);
    assert!(!artifact.cleanup().pending_reaper);
    assert!(!artifact.cleanup().retained_fixture);

    for divergence in [
        Res03ReadbackDivergence::PublicPre,
        Res03ReadbackDivergence::PublicPost,
        Res03ReadbackDivergence::DurablePost,
    ] {
        let mutation = execute_res03_with_actual_readback_divergence_for_test(divergence)
            .expect("the actual RES-03 readback mutation probe must execute");
        assert_eq!(
            mutation.failure(),
            Some(&TopologyKernelExecutionError::PublicReadbackDivergence)
        );
        assert!(!mutation.receipt_minted());
        assert_eq!(
            mutation.coverage_admission_rejection(),
            Some(&CoverageRejectionKind::NonAuthoritativeClaim)
        );
    }

    for divergence in [
        Res03ReadbackDivergence::MissingInterruption,
        Res03ReadbackDivergence::InterruptionClassification,
        Res03ReadbackDivergence::InterruptionPoint,
    ] {
        let mutation = execute_res03_with_actual_readback_divergence_for_test(divergence)
            .expect("the actual RES-03 interruption mutation probe must execute");
        assert_eq!(
            mutation.failure(),
            Some(&TopologyKernelExecutionError::InterruptionDivergence)
        );
        assert!(!mutation.receipt_minted());
        assert_eq!(
            mutation.coverage_admission_rejection(),
            Some(&CoverageRejectionKind::NonAuthoritativeClaim)
        );
    }
}
