use std::sync::OnceLock;

use super::dependency_topology_coverage::{
    C05CoverageReport, P04_C05_T07_FROZEN_REPORT_SHA256, execute_reviewed_coverage,
    register_rejected_mutation_probe,
};

fn reviewed_report() -> &'static C05CoverageReport {
    static REPORT: OnceLock<C05CoverageReport> = OnceLock::new();
    REPORT.get_or_init(|| execute_reviewed_coverage().expect("reviewed C05 coverage must execute"))
}

#[test]
fn p04_c05_t07_all_32_rows_close_through_unique_receipt_readback_links() {
    let report = reviewed_report();
    assert_eq!(report.row_count(), 32);
    assert_eq!(report.operational_receipt_count(), 28);
    assert_eq!(report.meta_receipt_count(), 4);
    let links = report.evidence_links();
    assert_eq!(links.len(), 32);
    assert_eq!(
        links
            .iter()
            .copied()
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        32
    );
}

#[test]
fn p04_c05_t07_report_is_canonical_and_receipt_readback_linked() {
    let report = reviewed_report();
    let rendered = report.rendered();
    assert!(rendered.starts_with("c05_dependency_topology_coverage=v1\n"));
    assert_eq!(rendered.matches("\ncase=").count(), 32);
    assert!(!rendered.contains("/tmp/"));
    assert!(!rendered.contains("timestamp"));
    assert_eq!(report.digest(), P04_C05_T07_FROZEN_REPORT_SHA256);
    assert!(report.byte_stable_under_reorder());
    assert!(report.semantic_mutations_rejected());
    assert_eq!(
        report.owner_counts(),
        &std::collections::BTreeMap::from([
            ("T03", 10),
            ("T04", 14),
            ("T05", 3),
            ("T06", 1),
            ("T07", 4),
        ])
    );
    assert_eq!(
        report.family_counts(),
        &std::collections::BTreeMap::from([
            ("coverage", 4),
            ("invalid-topology", 14),
            ("replanning", 3),
            ("resumption", 1),
            ("topology", 10),
        ])
    );
}

#[test]
fn p04_c05_t07_meta_credit_is_typed_ordered_and_receipt_derived() {
    let report = reviewed_report();
    assert_eq!(
        report.meta_derivation_order(),
        ["COV-01", "COV-03", "COV-04", "COV-02"]
    );
    assert!(
        report
            .evidence_links()
            .into_iter()
            .take(28)
            .all(|link| link.starts_with("receipt-semantic:sha256:"))
    );
    assert!(report.raw_meta_reconstruction_rejected());
}

#[test]
fn p04_c05_t07_non_fixture_git_and_digest_evidence_remains_link_bound() {
    let report = reviewed_report();
    assert!(report.non_fixture_evidence_mutations_rejected());
    assert!(report.raw_git_evidence_mutation_rejected());
    assert!(report.raw_digest_mutation_rejected());
    assert!(report.pre_receipt_git_evidence_mutation_rejected());
    assert!(report.pre_receipt_digest_mutation_rejected());
}

#[test]
fn p04_c05_t07_fixture_provenance_mismatch_missing_stale_and_tampered_facts_fail_closed() {
    assert!(reviewed_report().fixture_provenance_mismatches_rejected());
}

#[test]
fn p04_c05_t07_named_mutation_probes_cover_every_fail_closed_class() {
    assert_eq!(
        reviewed_report().rejected_mutation_classes(),
        &std::collections::BTreeSet::from([
            "cleanup-mutation",
            "coordinator-submit-admin-correct-credit",
            "count-header-mutation",
            "coverage-entry-result-mutation",
            "duplicate",
            "extra",
            "family-mutation",
            "missing",
            "observed-post-readback-mutation",
            "observed-pre-readback-mutation",
            "owner-mutation",
            "receipt-proof-result-class-mutation",
            "report-line-order-mutation",
            "required-readback-binding-mutation",
            "stale-matrix-digest",
            "stale-report-digest",
            "unexecuted-receipt-free",
            "unowned",
            "wrong-evidence-link",
        ])
    );
}

#[test]
fn p04_c05_t07_duplicate_mutation_probe_registration_is_rejected() {
    let mut names = std::collections::BTreeSet::new();
    register_rejected_mutation_probe(&mut names, "duplicate-label")
        .expect("first mutation probe registration must succeed");
    let error = register_rejected_mutation_probe(&mut names, "duplicate-label")
        .expect_err("duplicate mutation probe registration must reject");
    assert_eq!(
        error.to_string(),
        "duplicate semantic mutation probe name \"duplicate-label\""
    );
}

#[test]
fn p04_c05_t07_docs_freeze_reruns_zero_residue_and_c06_inputs() {
    let readme = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/README.md"));
    let conformance = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/conformance.md"));
    let planning = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/plans/README.md"));
    for (name, document) in [
        ("README.md", readme),
        ("docs/conformance.md", conformance),
        ("plans/README.md", planning),
    ] {
        for required in [
            "replanning-dependency-topology",
            "SURGEIST_CONFORMANCE_SCENARIO=replanning-dependency-topology cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture",
            "TOP-01..10",
            "NEG-01..14",
            "RPL-01..03",
            "RES-03",
            "COV-01..04",
            P04_C05_T07_FROZEN_REPORT_SHA256,
            "RPL-04..07",
            "REC-01..09",
            "RES-01/02/04/05",
            "C06 structured review-report writer",
            "zero residue",
            "No detailed C06 plan exists before C05 publication",
        ] {
            assert!(document.contains(required), "{name} omitted {required:?}");
        }
    }
}
