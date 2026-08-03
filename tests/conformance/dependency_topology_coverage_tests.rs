use std::sync::OnceLock;

use super::dependency_topology_coverage::{C05CoverageReport, execute_reviewed_coverage};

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
    assert!(report.digest().starts_with("sha256:"));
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
fn p04_c05_t07_docs_freeze_reruns_zero_residue_and_c06_inputs() {
    let readme = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/README.md"));
    let conformance = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/conformance.md"));
    let planning = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/plans/README.md"));
    let combined = format!("{readme}\n{conformance}\n{planning}");
    for required in [
        "replanning-dependency-topology",
        "TOP-01..10",
        "NEG-01..14",
        "RPL-01..03",
        "RES-03",
        "COV-01..04",
        "RPL-04..07",
        "REC-01..09",
        "RES-01/02/04/05",
        "C06 structured review-report writer",
        "zero residue",
        "No detailed C06 plan exists before C05 publication",
    ] {
        assert!(
            combined.contains(required),
            "documentation omitted {required:?}"
        );
    }
}
