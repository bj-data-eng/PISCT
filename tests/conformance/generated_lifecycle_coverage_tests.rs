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

#[derive(Debug, PartialEq, Eq)]
enum P04C05PlanningIndexError {
    ComputedMatrixDigest,
    MissingAuthority(&'static str),
    LaterDetailedCycle(u8),
    StaleText(&'static str),
}

fn validate_p04_c05_planning_index(
    index: &str,
    computed_matrix_digest: &str,
) -> Result<(), P04C05PlanningIndexError> {
    const C04_ROW: &str = "| `plans/cycles/p04-server-owned-hierarchy-c04-generated-lifecycle-model-cases.md` | complete | `fe72fddd0cd30279c0d012ec9fd4daaa58192d4c7969d691fb9d1520e86f02a7` | `3368e1fcf6687820f27cb97f46545a9a4c9e8062` |";
    const C05_ROW: &str = "| `plans/cycles/p04-server-owned-hierarchy-c05-replanning-and-dependency-topology.md` | in progress | `6e47465b194b56d94780457c552adef9283f43d7be4cbbc1a0adaa717be40432` | `d19fe26b9af52c7cf7b88fef3ad37ad0a6d923da` |";
    const ACTIVE_PACKET: &str = "The standalone P04 packet is the only active planning authority.";
    const C04_PUBLICATION: &str = "`C04 Generated Lifecycle Model Cases` received a clean holistic verdict, was published, and was remotely read back at `e6f8f4851717615f40efd8254289a152df97f078`.";
    const ACTIVE_C05: &str =
        "The current cycle is `C05 Replanning And Dependency Topology` at that exact base.";

    if computed_matrix_digest
        != super::dependency_replanning_matrix::P04_C05_T01_REVIEWED_MATRIX_SHA256
    {
        return Err(P04C05PlanningIndexError::ComputedMatrixDigest);
    }

    let matrix_row = format!(
        "| `plans/cycles/p04-server-owned-hierarchy-c05-topology-replanning-matrix.tsv` | reviewed companion matrix | `{computed_matrix_digest}` | `3b6e348e4f49e14c2b453b11af58e37877e4e657` |"
    );
    let normalized_lines = index
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect::<Vec<_>>();
    for (name, required) in [
        ("published C04 artifact row", C04_ROW),
        ("active C05 artifact row", C05_ROW),
        ("reviewed C05 matrix row", matrix_row.as_str()),
    ] {
        if !normalized_lines.iter().any(|line| line == required) {
            return Err(P04C05PlanningIndexError::MissingAuthority(name));
        }
    }

    let normalized = index.split_whitespace().collect::<Vec<_>>().join(" ");
    for (name, required) in [
        ("active P04 packet", ACTIVE_PACKET),
        ("published C04 readback", C04_PUBLICATION),
        ("active C05 cycle", ACTIVE_C05),
    ] {
        if !normalized.contains(required) {
            return Err(P04C05PlanningIndexError::MissingAuthority(name));
        }
    }

    const CYCLE_ROW_PREFIX: &str = "| `plans/cycles/p04-server-owned-hierarchy-c";
    if let Some(cycle) = index.lines().find_map(|line| {
        let suffix = line.trim().strip_prefix(CYCLE_ROW_PREFIX)?;
        let cycle = suffix.get(..2)?.parse::<u8>().ok()?;
        (cycle > 5).then_some(cycle)
    }) {
        return Err(P04C05PlanningIndexError::LaterDetailedCycle(cycle));
    }

    for stale in [
        "C04 has not been published or remotely read back",
        "No C05 cycle plan exists",
        "Final checks and holistic review remain pending",
    ] {
        if index.contains(stale) {
            return Err(P04C05PlanningIndexError::StaleText(stale));
        }
    }
    Ok(())
}

fn validate_current_p04_c05_planning_index(
    index: &str,
    computed_matrix_digest: &str,
) -> Result<(), P04C05PlanningIndexError> {
    validate_p04_c05_planning_index(index, computed_matrix_digest)?;
    let normalized = index.split_whitespace().collect::<Vec<_>>().join(" ");
    for (name, required) in [
        (
            "reviewed matrix and plan dimensions",
            "Its revised 32-row matrix and 386-line cycle plan received a clean planning review.",
        ),
        (
            "current T07 cursor with clean T01/T02/T05/T06 heads",
            "T01 is task-clean through its correction head `e9ca804ac2ac7e9c9788ccfc456c179ac6f9f1e2`; T02 is task-clean through its correction head `35a479cb67da95c38a8e5e9ef076c0841c487006`; T05 is task-clean through its correction head `52a83fff3af3b4abf1d41730fdc40423cfd908d3`; T06 is task-clean through `70bdc52c7eee605a2642c5838f85445e28caae0c`; T07 implementation is the current action.",
        ),
        (
            "frozen C06 handoff without a detailed plan",
            "The C06 handoff vocabulary is frozen at `RPL-04..07`, `REC-01..09`, `RES-01/02/04/05`, and the C06 structured review-report writer. No detailed C06 plan exists before C05 publication.",
        ),
    ] {
        if !normalized.contains(required) {
            return Err(P04C05PlanningIndexError::MissingAuthority(name));
        }
    }
    Ok(())
}

fn replace_planning_index_once(index: &str, from: &str, to: &str) -> String {
    assert_eq!(
        index.matches(from).count(),
        1,
        "planning-index fixture must mutate exactly one occurrence of {from:?}"
    );
    index.replacen(from, to, 1)
}

fn planning_index_with_later_c05_current_action(index: &str) -> String {
    const CURRENT_CYCLE_SENTENCE_END: &str =
        "`C05 Replanning And Dependency Topology` at that exact base.";
    const HISTORICAL_EVIDENCE: &str = "## 2. Historical Evidence";

    assert_eq!(
        index.matches(CURRENT_CYCLE_SENTENCE_END).count(),
        1,
        "planning-index fixture requires one durable C05 cycle sentence"
    );
    assert_eq!(
        index.matches(HISTORICAL_EVIDENCE).count(),
        1,
        "planning-index fixture requires one historical-evidence heading"
    );
    let (durable_prefix, transient_c05_and_history) = index
        .split_once(CURRENT_CYCLE_SENTENCE_END)
        .expect("count assertion established the durable C05 cycle sentence");
    let (_, durable_history) = transient_c05_and_history
        .split_once(HISTORICAL_EVIDENCE)
        .expect("historical evidence follows the active C05 narrative");

    format!(
        "{durable_prefix}{CURRENT_CYCLE_SENTENCE_END} Its revised 32-row matrix and 386-line cycle plan remain reviewed; T01 correction is task-clean; T02 is the current action. No later detailed cycle plan exists.\n\n{HISTORICAL_EVIDENCE}{durable_history}"
    )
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
    validate_current_p04_c05_planning_index(index, computed_matrix_digest)
        .expect("planning index retains the reviewed C05 authority");
}

#[test]
fn p04_c05_t01_planning_index_accepts_a_later_c05_current_action() {
    let current = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/plans/README.md"));
    let later_c05 = planning_index_with_later_c05_current_action(current);
    let normalized_later_c05 = later_c05.split_whitespace().collect::<Vec<_>>().join(" ");

    for transient in [
        "T01 correction is the current action",
        "No C05 implementation commit",
    ] {
        assert!(
            !normalized_later_c05.contains(transient),
            "later C05 fixture retained transient narrative {transient:?}"
        );
    }
    for advanced in [
        "T02 is the current action",
        "T01 correction is task-clean",
        "32-row matrix and 386-line cycle plan remain reviewed",
        "No later detailed cycle plan exists",
    ] {
        assert!(
            normalized_later_c05.contains(advanced),
            "later C05 fixture omitted advanced state {advanced:?}"
        );
    }

    validate_p04_c05_planning_index(
        &later_c05,
        super::dependency_replanning_matrix::P04_C05_T01_REVIEWED_MATRIX_SHA256,
    )
    .expect("a later C05 task cursor must preserve the durable planning authority");
}

#[test]
fn p04_c05_t01_planning_index_rejects_stale_digest_and_authority_mutations() {
    let current = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/plans/README.md"));
    let digest = super::dependency_replanning_matrix::P04_C05_T01_REVIEWED_MATRIX_SHA256;
    let mutations = [
        (
            "stale C04 pre-publication text",
            format!("{current}\nC04 has not been published or remotely read back.\n"),
        ),
        (
            "stale no-C05 text",
            format!("{current}\nNo C05 cycle plan exists.\n"),
        ),
        (
            "missing matrix digest",
            replace_planning_index_once(current, digest, ""),
        ),
        (
            "wrong matrix digest",
            replace_planning_index_once(
                current,
                digest,
                "0000000000000000000000000000000000000000000000000000000000000000",
            ),
        ),
        (
            "missing active authority",
            replace_planning_index_once(
                current,
                "The standalone P04 packet is the only active planning authority.",
                "",
            ),
        ),
        (
            "wrong active authority",
            replace_planning_index_once(
                current,
                "The standalone P04 packet is the only active planning authority.",
                "The standalone P04 packet is historical planning evidence.",
            ),
        ),
        (
            "missing current T07 cursor",
            replace_planning_index_once(current, "T07 implementation is the current\naction.", ""),
        ),
        (
            "missing frozen C06 handoff",
            replace_planning_index_once(
                current,
                "The C06 handoff vocabulary is frozen at `RPL-04..07`, `REC-01..09`,\n`RES-01/02/04/05`, and the C06 structured review-report writer.\nNo detailed C06 plan exists before C05 publication.",
                "",
            ),
        ),
        (
            "wrong C05 status",
            replace_planning_index_once(
                current,
                "| in progress | `6e47465b194b56d94780457c552adef9283f43d7be4cbbc1a0adaa717be40432` |",
                "| reviewed | `6e47465b194b56d94780457c552adef9283f43d7be4cbbc1a0adaa717be40432` |",
            ),
        ),
        (
            "later detailed cycle plan",
            format!(
                "{current}\n| `plans/cycles/p04-server-owned-hierarchy-c06-documents.md` | draft | pending review | pending review |\n"
            ),
        ),
    ];
    for (name, mutation) in mutations {
        assert!(
            validate_current_p04_c05_planning_index(&mutation, digest).is_err(),
            "planning-index validator accepted {name}"
        );
    }
    assert_eq!(
        validate_current_p04_c05_planning_index(current, "wrong-computed-digest"),
        Err(P04C05PlanningIndexError::ComputedMatrixDigest)
    );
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
