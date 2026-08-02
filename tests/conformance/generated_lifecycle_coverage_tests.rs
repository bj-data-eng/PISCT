use std::sync::OnceLock;

use super::{
    generated_lifecycle_coverage::{CoverageClosureError, GeneratedCoverageAudit},
    generated_lifecycle_model::{Axis, FrozenSeed},
    generated_lifecycle_runner::{
        generated_filter_variables, rerun_command, run_full_coverage_audit_for_test,
    },
    scenario_model::Tier,
    scenario_tiers::validate_mandatory_tier,
};

fn executed_audit() -> GeneratedCoverageAudit {
    static AUDIT: OnceLock<Result<GeneratedCoverageAudit, String>> = OnceLock::new();
    AUDIT
        .get_or_init(run_full_coverage_audit_for_test)
        .as_ref()
        .unwrap_or_else(|error| panic!("generated coverage execution failed: {error}"))
        .clone()
}

#[test]
fn p04_c04_t08_uncovered_required_pair_is_rejected() {
    let mut audit = executed_audit();
    let pair = audit.remove_first_required_pair_claim_for_test();
    assert_eq!(
        audit.close(),
        Err(CoverageClosureError::UncoveredRequiredPair(pair))
    );
}

#[test]
fn p04_c04_t08_uncovered_generated_transition_is_rejected() {
    let mut audit = executed_audit();
    let transition = audit.remove_first_transition_claim_for_test();
    assert_eq!(
        audit.close(),
        Err(CoverageClosureError::UncoveredGeneratedTransition(
            transition
        ))
    );
}

#[test]
fn p04_c04_t08_excluded_pair_cannot_receive_executed_credit() {
    let mut audit = executed_audit();
    let pair = audit.credit_first_excluded_pair_for_test();
    assert_eq!(
        audit.close(),
        Err(CoverageClosureError::CreditedExcludedPair(pair))
    );
}

#[test]
fn p04_c04_t08_receipt_free_witness_is_rejected() {
    let mut audit = executed_audit();
    let (pair, ordinal) = audit.replace_first_pair_witness_with_missing_receipt_for_test();
    assert_eq!(
        audit.close(),
        Err(CoverageClosureError::ReceiptFreePairWitness { pair, ordinal })
    );
}

#[test]
fn p04_c04_t08_label_derived_digest_is_rejected() {
    let mut audit = executed_audit();
    let ordinal = audit.replace_first_digest_with_label_digest_for_test();
    assert_eq!(
        audit.close(),
        Err(CoverageClosureError::SemanticDigestMismatch { ordinal })
    );
}

#[test]
fn p04_c04_t08_missing_axis_value_mutation_is_rejected() {
    let mut audit = executed_audit();
    let value = audit.remove_first_axis_value_claim_for_test(Axis::LifecycleAction);
    assert_eq!(
        audit.close(),
        Err(CoverageClosureError::MissingAxisValue(value))
    );
}

#[test]
fn p04_c04_t08_generated_comprehensive_evidence_cannot_satisfy_fast_only_rows() {
    let error = validate_mandatory_tier(
        "named-fast-lifecycle-row",
        Tier::Fast,
        &[Tier::Comprehensive],
    )
    .expect_err("generated comprehensive evidence replaced a named fast row");
    assert!(
        error.contains("expensive-only"),
        "unexpected error: {error}"
    );
}

#[test]
fn p04_c04_t08_docs_have_no_stale_1013_count_or_dependency_shape_axis() {
    let docs = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/conformance.md"));
    let readme = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/README.md"));
    for text in [docs, readme] {
        assert!(!text.contains("1,013") && !text.contains("1013"));
        assert!(!text.contains("dependency-shape axis"));
    }
    let model = include_str!("generated_lifecycle_model.rs");
    assert!(!model.contains("DependencyShape"));
}

#[test]
fn p04_c04_t08_seed_prefix_filter_and_exact_rerun_are_documented() {
    let docs = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/conformance.md"));
    let (seed_variable, prefix_variable) = generated_filter_variables();
    for required in [
        seed_variable,
        prefix_variable,
        FrozenSeed::from_compatibility().as_str(),
        &rerun_command(1),
    ] {
        assert!(
            docs.contains(required),
            "conformance documentation omitted {required}"
        );
    }
}

#[test]
fn p04_c05_t01_planning_index_records_published_c04_and_frozen_c05_inputs() {
    let index = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/plans/README.md"));
    let matrix = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/plans/cycles/p04-server-owned-hierarchy-c05-topology-replanning-matrix.tsv"
    ));
    let computed_matrix_digest = super::sha256::digest_hex(matrix);
    let computed_matrix_digest = computed_matrix_digest
        .strip_prefix("sha256:")
        .expect("shared digest utility returns a tagged SHA-256");
    assert_eq!(
        computed_matrix_digest,
        super::dependency_replanning_matrix::P04_C05_T01_REVIEWED_MATRIX_SHA256,
        "reviewed C05 matrix digest drifted from the included TSV bytes"
    );
    let normalized = index.split_whitespace().collect::<Vec<_>>().join(" ");
    for required in [
        "fe72fddd0cd30279c0d012ec9fd4daaa58192d4c7969d691fb9d1520e86f02a7",
        "was published, and was remotely read back at `e6f8f4851717615f40efd8254289a152df97f078`",
        "93e85aff3d13eea78b4a43747d009a6e9586e32a745dbde2a6df55c85ea094ff",
        computed_matrix_digest,
        "| in progress |",
        "T01 is the current action",
        "No C05 implementation commit or later detailed cycle plan exists",
    ] {
        assert!(
            normalized.contains(required),
            "planning index omitted {required}"
        );
    }
    for stale in [
        "C04 has not been published or remotely read back",
        "No C05 cycle plan exists",
        "Final checks and holistic review remain pending",
    ] {
        assert!(!index.contains(stale), "planning index retained {stale}");
    }
}

#[test]
fn p04_c04_t08_generated_sources_retain_no_abandoned_t03_execution_path() {
    let compatibility = include_str!("generated_lifecycle_compatibility.rs");
    let covering = include_str!("generated_lifecycle_covering.rs");
    let receipt = include_str!("generated_lifecycle_receipt.rs");
    let runner = include_str!("generated_lifecycle_runner.rs");
    let templates = include_str!("generated_lifecycle_templates.rs");
    for forbidden in [
        "canonical_fallback",
        "narrative_probe",
        "dependency_shape",
        "abandoned_t03",
        "expected_fingerprint",
    ] {
        assert!(
            !compatibility.contains(forbidden)
                && !covering.contains(forbidden)
                && !runner.contains(forbidden)
                && !templates.contains(forbidden)
                && !receipt.contains(forbidden),
            "generated execution source retained {forbidden}"
        );
    }
    assert!(!templates.contains("filter_map"));
    assert!(!compatibility.contains("filter_map"));
}

#[test]
fn p04_c04_t08_executed_report_is_sorted_byte_stable_and_cleanup_closed() {
    let first = executed_audit()
        .close()
        .expect("executed generated coverage");
    let second = run_full_coverage_audit_for_test()
        .expect("fresh generated coverage execution")
        .close()
        .expect("fresh executed generated coverage");
    assert_eq!(first.report_bytes(), second.report_bytes());
    assert!(first.report_bytes().ends_with(b"\n"));
    assert_eq!(first.executed_receipts(), first.selected_cases());
    assert!(first.cleanup_closed());
    let docs = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/conformance.md"));
    let report = std::str::from_utf8(first.report_bytes()).expect("UTF-8 coverage report");
    for line in report.lines().take_while(|line| *line != "receipts") {
        assert!(
            docs.lines().any(|documented| documented == line),
            "conformance documentation drifted from generated report line {line:?}"
        );
    }
}
