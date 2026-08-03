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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum P04C05AdministrativeState {
    InProgress,
    Complete,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum P04C05PlanningIndexError {
    ComputedMatrixDigest,
    CyclePlanDigest,
    CyclePlanStatus,
    StatusDisagreement,
    MissingAuthority(&'static str),
    LaterDetailedCycle(u8),
    StaleText(&'static str),
}

const P04_C05_CYCLE_PATH: &str =
    "plans/cycles/p04-server-owned-hierarchy-c05-replanning-and-dependency-topology.md";
const P04_C05_REVIEWED_CYCLE_SHA256: &str =
    "6e47465b194b56d94780457c552adef9283f43d7be4cbbc1a0adaa717be40432";
const P04_C05_REVIEWED_CYCLE_COMMIT: &str = "d19fe26b9af52c7cf7b88fef3ad37ad0a6d923da";
const P04_C05_T07_TASK_CLEAN_HEAD: &str = "595513f94d5e44edf52438e57496019fa3374620";
const P04_C05_T07_REPORT_SHA256: &str =
    "sha256:ded8a7e98216edb7941de6bf2000e628ad1340ea7b6b44008a83f0ff73018ba9";
const P04_C05_IN_PROGRESS_ROW_FRAGMENT: &str =
    "| in progress | `6e47465b194b56d94780457c552adef9283f43d7be4cbbc1a0adaa717be40432` |";
const P04_C05_COMPLETE_ROW_FRAGMENT: &str =
    "| complete | `6e47465b194b56d94780457c552adef9283f43d7be4cbbc1a0adaa717be40432` |";
const P04_C05_IN_PROGRESS_CLOSEOUT: &str = "Final verification returned C05 to `in_progress` for a closeout-cursor compatibility correction.";
const P04_C05_COMPLETE_CLOSEOUT: &str =
    "Final verification and holistic review are the current action.";
const P04_C05_IN_PROGRESS_CLOSEOUT_SOURCE: &str = "Final verification returned C05\nto `in_progress` for a closeout-cursor compatibility correction.";
const P04_C05_COMPLETE_CLOSEOUT_SOURCE: &str =
    "Final verification and holistic\nreview are the current action.";
const P04_C05_TASK_CLEAN_HEADS_SOURCE: &str = "T01 is task-clean through its\ncorrection head `e9ca804ac2ac7e9c9788ccfc456c179ac6f9f1e2`; T02 is task-clean through\nits correction head `35a479cb67da95c38a8e5e9ef076c0841c487006`; T05 is task-clean through its\ncorrection head `52a83fff3af3b4abf1d41730fdc40423cfd908d3`; T06 is task-clean through\n`70bdc52c7eee605a2642c5838f85445e28caae0c`; T07 is task-clean through\n`595513f94d5e44edf52438e57496019fa3374620`.";
const P04_C05_C06_HANDOFF_SOURCE: &str = "The C06 handoff vocabulary is frozen at `RPL-04..07`, `REC-01..09`,\n`RES-01/02/04/05`, and the C06 structured review-report writer.\nNo detailed C06 plan exists before C05 publication.";
const P04_C05_T07_REPORT_SOURCE: &str = "The current T07 authority reruns `replanning-dependency-topology` for exact rows\n`TOP-01..10`, `NEG-01..14`, `RPL-01..03`, `RES-03`, and `COV-01..04`, requires\nzero residue, and freezes report digest\n`sha256:ded8a7e98216edb7941de6bf2000e628ad1340ea7b6b44008a83f0ff73018ba9`.";

#[derive(Clone, Copy, PartialEq, Eq)]
enum P04C05AuthorityKind {
    TaskCleanHeads,
    ReportDigest,
    C06Handoff,
    NoDetailedC06Plan,
    StatusBoundCloseout,
}

struct P04C05ActivePacket {
    paragraphs: Vec<String>,
    paragraph_records: Vec<Vec<String>>,
    table_lines: Vec<String>,
    all_records: Vec<String>,
}

fn normalize_p04_c05_record(record: &str) -> String {
    record.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn p04_c05_sentence_records(paragraph: &str) -> Vec<String> {
    let mut records = Vec::new();
    let mut remainder = paragraph.trim();
    while let Some(end) = remainder.find(". ") {
        records.push(remainder[..=end].to_owned());
        remainder = remainder[end + 2..].trim_start();
    }
    if !remainder.is_empty() {
        records.push(remainder.to_owned());
    }
    records
}

fn p04_c05_active_packet(index: &str) -> Result<P04C05ActivePacket, P04C05PlanningIndexError> {
    const ACTIVE_HEADING: &str = "## 1. Active Packet";
    const HISTORICAL_HEADING: &str = "## 2. Historical Evidence";
    for heading in [ACTIVE_HEADING, HISTORICAL_HEADING] {
        if index.lines().filter(|line| *line == heading).count() != 1 {
            return Err(P04C05PlanningIndexError::MissingAuthority(
                "canonical Active Packet section",
            ));
        }
    }

    let (_, after_active_heading) = index.split_once(&format!("{ACTIVE_HEADING}\n\n")).ok_or(
        P04C05PlanningIndexError::MissingAuthority("canonical Active Packet section"),
    )?;
    let (active_packet, _) = after_active_heading
        .split_once(&format!("\n\n{HISTORICAL_HEADING}"))
        .ok_or(P04C05PlanningIndexError::MissingAuthority(
            "canonical Active Packet section",
        ))?;
    let source_paragraphs = active_packet.split("\n\n").collect::<Vec<_>>();
    let paragraphs = source_paragraphs
        .iter()
        .copied()
        .map(normalize_p04_c05_record)
        .filter(|paragraph| !paragraph.is_empty())
        .collect::<Vec<_>>();
    if paragraphs.len() < 3 {
        return Err(P04C05PlanningIndexError::MissingAuthority(
            "canonical Active Packet records",
        ));
    }
    let paragraph_records = paragraphs
        .iter()
        .map(|paragraph| p04_c05_sentence_records(paragraph))
        .collect::<Vec<_>>();
    let table_lines = source_paragraphs
        .get(1)
        .into_iter()
        .flat_map(|table| table.lines())
        .map(normalize_p04_c05_record)
        .collect::<Vec<_>>();
    let all_records = index
        .split("\n\n")
        .map(normalize_p04_c05_record)
        .flat_map(|paragraph| p04_c05_sentence_records(&paragraph))
        .collect::<Vec<_>>();
    Ok(P04C05ActivePacket {
        paragraphs,
        paragraph_records,
        table_lines,
        all_records,
    })
}

fn p04_c05_authority_kind(record: &str) -> Option<P04C05AuthorityKind> {
    if record.starts_with("T01 is task-clean through") {
        Some(P04C05AuthorityKind::TaskCleanHeads)
    } else if record.starts_with("The current T07 authority reruns") {
        Some(P04C05AuthorityKind::ReportDigest)
    } else if record.starts_with("The C06 handoff vocabulary is frozen") {
        Some(P04C05AuthorityKind::C06Handoff)
    } else if record.starts_with("No detailed C06 plan exists") {
        Some(P04C05AuthorityKind::NoDetailedC06Plan)
    } else if record.starts_with("Final verification") {
        Some(P04C05AuthorityKind::StatusBoundCloseout)
    } else {
        None
    }
}

fn require_exact_p04_c05_authority(
    packet: &P04C05ActivePacket,
    kind: P04C05AuthorityKind,
    expected: &str,
    name: &'static str,
) -> Result<(), P04C05PlanningIndexError> {
    let candidates = packet
        .all_records
        .iter()
        .filter(|record| p04_c05_authority_kind(record) == Some(kind))
        .collect::<Vec<_>>();
    if candidates.len() != 1 || candidates[0].as_str() != expected {
        return Err(P04C05PlanningIndexError::MissingAuthority(name));
    }
    Ok(())
}

fn require_p04_c05_record_position(
    packet: &P04C05ActivePacket,
    paragraph: usize,
    record: usize,
    expected: &str,
    name: &'static str,
) -> Result<(), P04C05PlanningIndexError> {
    if packet
        .paragraph_records
        .get(paragraph)
        .and_then(|records| records.get(record))
        .map(String::as_str)
        != Some(expected)
    {
        return Err(P04C05PlanningIndexError::MissingAuthority(name));
    }
    Ok(())
}

fn p04_c05_cycle_state(
    cycle_plan: &str,
) -> Result<P04C05AdministrativeState, P04C05PlanningIndexError> {
    let status_lines = [
        (
            "- Status: `in_progress`",
            P04C05AdministrativeState::InProgress,
        ),
        ("- Status: `complete`", P04C05AdministrativeState::Complete),
    ];
    let matches = status_lines
        .into_iter()
        .filter(|(line, _)| cycle_plan.lines().any(|candidate| candidate == *line))
        .collect::<Vec<_>>();
    let [(status_line, state)] = matches.as_slice() else {
        return Err(P04C05PlanningIndexError::CyclePlanStatus);
    };
    if cycle_plan
        .lines()
        .filter(|line| line == status_line)
        .count()
        != 1
    {
        return Err(P04C05PlanningIndexError::CyclePlanStatus);
    }

    let reviewed = cycle_plan.replacen(status_line, "- Status: `<administrative-status>`", 1);
    if super::sha256::digest_hex(reviewed.as_bytes())
        != format!("sha256:{P04_C05_REVIEWED_CYCLE_SHA256}")
    {
        return Err(P04C05PlanningIndexError::CyclePlanDigest);
    }
    Ok(*state)
}

fn validate_p04_c05_planning_index(
    index: &str,
    cycle_plan: &str,
    computed_matrix_digest: &str,
) -> Result<P04C05AdministrativeState, P04C05PlanningIndexError> {
    const SPEC_ROW: &str = "| `plans/specs/p04-server-owned-hierarchy.md` | reviewed | `32fc3f86bc647bcbc97e4ab4c4680b1e39d806cd524738769ff91898a2903f9b` | `5d8fdeb415e9b5645309cab5d53f7478e38ac4f7` |";
    const SEQUENCE_ROW: &str = "| `plans/sequences/p04-server-owned-hierarchy.md` | reviewed | `2dc3ac8c7b51365f87cd5f9eab518fd9954e1b22b4a78f18dbfd1ea6ab7e80d5` | `cbfe3c1a9e67a62a89303f4eea18e9644ab717d7` |";
    const C04_ROW: &str = "| `plans/cycles/p04-server-owned-hierarchy-c04-generated-lifecycle-model-cases.md` | complete | `fe72fddd0cd30279c0d012ec9fd4daaa58192d4c7969d691fb9d1520e86f02a7` | `3368e1fcf6687820f27cb97f46545a9a4c9e8062` |";
    const ACTIVE_PACKET: &str = "The standalone P04 packet is the only active planning authority.";
    const C04_PUBLICATION: &str = "`C04 Generated Lifecycle Model Cases` received a clean holistic verdict, was published, and was remotely read back at `e6f8f4851717615f40efd8254289a152df97f078`.";
    const ACTIVE_C05: &str =
        "The current cycle is `C05 Replanning And Dependency Topology` at that exact base.";

    if computed_matrix_digest
        != super::dependency_replanning_matrix::P04_C05_T01_REVIEWED_MATRIX_SHA256
    {
        return Err(P04C05PlanningIndexError::ComputedMatrixDigest);
    }
    let cycle_state = p04_c05_cycle_state(cycle_plan)?;
    let packet = p04_c05_active_packet(index)?;

    let matrix_row = format!(
        "| `plans/cycles/p04-server-owned-hierarchy-c05-topology-replanning-matrix.tsv` | reviewed companion matrix | `{computed_matrix_digest}` | `3b6e348e4f49e14c2b453b11af58e37877e4e657` |"
    );
    let c05_status = match cycle_state {
        P04C05AdministrativeState::InProgress => "in progress",
        P04C05AdministrativeState::Complete => "complete",
    };
    let c05_row = format!(
        "| `{P04_C05_CYCLE_PATH}` | {c05_status} | `{P04_C05_REVIEWED_CYCLE_SHA256}` | `{P04_C05_REVIEWED_CYCLE_COMMIT}` |"
    );
    for (name, required) in [
        ("reviewed P04 specification row", SPEC_ROW),
        ("reviewed P04 sequence row", SEQUENCE_ROW),
        ("published C04 artifact row", C04_ROW),
        ("active C05 artifact row", c05_row.as_str()),
        ("reviewed C05 matrix row", matrix_row.as_str()),
    ] {
        if packet
            .table_lines
            .iter()
            .filter(|line| *line == required)
            .count()
            != 1
        {
            return Err(P04C05PlanningIndexError::MissingAuthority(name));
        }
    }
    let c05_rows = packet
        .table_lines
        .iter()
        .filter(|line| line.starts_with(&format!("| `{P04_C05_CYCLE_PATH}` |")))
        .count();
    if c05_rows != 1 {
        return Err(P04C05PlanningIndexError::StatusDisagreement);
    }

    if packet.paragraphs.first().map(String::as_str) != Some(ACTIVE_PACKET) {
        return Err(P04C05PlanningIndexError::MissingAuthority(
            "active P04 packet",
        ));
    }
    require_p04_c05_record_position(&packet, 2, 0, C04_PUBLICATION, "published C04 readback")?;
    require_p04_c05_record_position(&packet, 2, 2, ACTIVE_C05, "active C05 cycle")?;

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
        "C05 is published",
        "C05 was published",
        "C05 has been published",
        "C05 received a clean holistic verdict",
        "The current cycle is `C06",
    ] {
        if index.contains(stale) {
            return Err(P04C05PlanningIndexError::StaleText(stale));
        }
    }
    Ok(cycle_state)
}

pub(super) fn validate_current_p04_c05_planning_authority(
    index: &str,
    cycle_plan: &str,
    computed_matrix_digest: &str,
) -> Result<(), P04C05PlanningIndexError> {
    let cycle_state = validate_p04_c05_planning_index(index, cycle_plan, computed_matrix_digest)?;
    let packet = p04_c05_active_packet(index)?;
    require_p04_c05_record_position(
        &packet,
        2,
        3,
        "Its revised 32-row matrix and 386-line cycle plan received a clean planning review.",
        "reviewed matrix and plan dimensions",
    )?;

    let task_clean_heads = normalize_p04_c05_record(P04_C05_TASK_CLEAN_HEADS_SOURCE);
    require_p04_c05_record_position(
        &packet,
        2,
        6,
        &task_clean_heads,
        "task-clean prerequisite heads",
    )?;
    require_exact_p04_c05_authority(
        &packet,
        P04C05AuthorityKind::TaskCleanHeads,
        &task_clean_heads,
        "task-clean prerequisite heads",
    )?;

    let required_closeout = match cycle_state {
        P04C05AdministrativeState::InProgress => P04_C05_IN_PROGRESS_CLOSEOUT,
        P04C05AdministrativeState::Complete => P04_C05_COMPLETE_CLOSEOUT,
    };
    require_p04_c05_record_position(
        &packet,
        2,
        7,
        required_closeout,
        "status-bound T07 closeout evidence",
    )?;
    require_exact_p04_c05_authority(
        &packet,
        P04C05AuthorityKind::StatusBoundCloseout,
        required_closeout,
        "status-bound T07 closeout evidence",
    )?;

    let c06_handoff =
        p04_c05_sentence_records(&normalize_p04_c05_record(P04_C05_C06_HANDOFF_SOURCE));
    let [handoff, no_detailed_plan] = c06_handoff.as_slice() else {
        return Err(P04C05PlanningIndexError::MissingAuthority(
            "frozen C06 handoff without a detailed plan",
        ));
    };
    require_p04_c05_record_position(
        &packet,
        2,
        8,
        handoff,
        "frozen C06 handoff without a detailed plan",
    )?;
    require_p04_c05_record_position(
        &packet,
        2,
        9,
        no_detailed_plan,
        "frozen C06 handoff without a detailed plan",
    )?;
    require_exact_p04_c05_authority(
        &packet,
        P04C05AuthorityKind::C06Handoff,
        handoff,
        "frozen C06 handoff without a detailed plan",
    )?;
    require_exact_p04_c05_authority(
        &packet,
        P04C05AuthorityKind::NoDetailedC06Plan,
        no_detailed_plan,
        "frozen C06 handoff without a detailed plan",
    )?;

    let report_digest = normalize_p04_c05_record(P04_C05_T07_REPORT_SOURCE);
    require_p04_c05_record_position(&packet, 3, 0, &report_digest, "frozen T07 report digest")?;
    require_exact_p04_c05_authority(
        &packet,
        P04C05AuthorityKind::ReportDigest,
        &report_digest,
        "frozen T07 report digest",
    )?;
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

fn planning_index_with_historical_record(index: &str, record: &str) -> String {
    const HISTORICAL_HEADING: &str = "## 2. Historical Evidence";
    replace_planning_index_once(
        index,
        HISTORICAL_HEADING,
        &format!("{HISTORICAL_HEADING}\n\n{record}"),
    )
}

fn p04_c05_closeout_authority_fixtures() -> Vec<(&'static str, &'static str, String)> {
    vec![
        (
            "task-clean heads",
            P04_C05_TASK_CLEAN_HEADS_SOURCE,
            P04_C05_TASK_CLEAN_HEADS_SOURCE.replacen(
                "e9ca804ac2ac7e9c9788ccfc456c179ac6f9f1e2",
                "0000000000000000000000000000000000000000",
                1,
            ),
        ),
        (
            "frozen report digest",
            P04_C05_T07_REPORT_SOURCE,
            P04_C05_T07_REPORT_SOURCE.replacen(
                P04_C05_T07_REPORT_SHA256,
                "sha256:0000000000000000000000000000000000000000000000000000000000000000",
                1,
            ),
        ),
        (
            "C06 handoff",
            P04_C05_C06_HANDOFF_SOURCE,
            P04_C05_C06_HANDOFF_SOURCE.replacen("RPL-04..07", "RPL-04..06", 1),
        ),
        (
            "status-bound closeout",
            P04_C05_IN_PROGRESS_CLOSEOUT_SOURCE,
            P04_C05_IN_PROGRESS_CLOSEOUT_SOURCE.replacen(
                "closeout-cursor compatibility correction",
                "different closeout correction",
                1,
            ),
        ),
    ]
}

fn assert_p04_c05_closeout_authority_rejected(index: &str, context: &str) {
    let cycle_plan = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/plans/cycles/p04-server-owned-hierarchy-c05-replanning-and-dependency-topology.md"
    ));
    assert!(
        validate_current_p04_c05_planning_authority(
            index,
            cycle_plan,
            super::dependency_replanning_matrix::P04_C05_T01_REVIEWED_MATRIX_SHA256,
        )
        .is_err(),
        "planning-index validator accepted {context}"
    );
}

fn planning_index_with_administrative_state(
    index: &str,
    target: P04C05AdministrativeState,
) -> String {
    let in_progress = index.matches(P04_C05_IN_PROGRESS_ROW_FRAGMENT).count() == 1
        && index.matches(P04_C05_IN_PROGRESS_CLOSEOUT_SOURCE).count() == 1;
    let complete = index.matches(P04_C05_COMPLETE_ROW_FRAGMENT).count() == 1
        && index.matches(P04_C05_COMPLETE_CLOSEOUT_SOURCE).count() == 1;
    assert_ne!(
        in_progress, complete,
        "planning-index fixture requires exactly one canonical C05 administrative state"
    );
    let current = if in_progress {
        P04C05AdministrativeState::InProgress
    } else {
        P04C05AdministrativeState::Complete
    };
    if current == target {
        return index.to_owned();
    }

    let (from_row, to_row, from_closeout, to_closeout) = match target {
        P04C05AdministrativeState::InProgress => (
            P04_C05_COMPLETE_ROW_FRAGMENT,
            P04_C05_IN_PROGRESS_ROW_FRAGMENT,
            P04_C05_COMPLETE_CLOSEOUT_SOURCE,
            P04_C05_IN_PROGRESS_CLOSEOUT_SOURCE,
        ),
        P04C05AdministrativeState::Complete => (
            P04_C05_IN_PROGRESS_ROW_FRAGMENT,
            P04_C05_COMPLETE_ROW_FRAGMENT,
            P04_C05_IN_PROGRESS_CLOSEOUT_SOURCE,
            P04_C05_COMPLETE_CLOSEOUT_SOURCE,
        ),
    };
    replace_planning_index_once(
        &replace_planning_index_once(index, from_row, to_row),
        from_closeout,
        to_closeout,
    )
}

fn cycle_plan_with_administrative_state(
    cycle_plan: &str,
    target: P04C05AdministrativeState,
) -> String {
    let in_progress = cycle_plan
        .lines()
        .filter(|line| *line == "- Status: `in_progress`")
        .count()
        == 1;
    let complete = cycle_plan
        .lines()
        .filter(|line| *line == "- Status: `complete`")
        .count()
        == 1;
    assert_ne!(
        in_progress, complete,
        "cycle-plan fixture requires exactly one canonical C05 administrative state"
    );
    let (from, to) = match target {
        P04C05AdministrativeState::InProgress => {
            ("- Status: `complete`", "- Status: `in_progress`")
        }
        P04C05AdministrativeState::Complete => ("- Status: `in_progress`", "- Status: `complete`"),
    };
    if cycle_plan.lines().any(|line| line == to) {
        cycle_plan.to_owned()
    } else {
        cycle_plan.replacen(from, to, 1)
    }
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
    let cycle_plan = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/plans/cycles/p04-server-owned-hierarchy-c05-replanning-and-dependency-topology.md"
    ));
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
    validate_current_p04_c05_planning_authority(index, cycle_plan, computed_matrix_digest)
        .expect("planning index retains the reviewed C05 authority");
}

#[test]
fn p04_c05_t01_planning_index_accepts_a_later_c05_current_action() {
    let checked_in_index = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/plans/README.md"));
    let checked_in_cycle = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/plans/cycles/p04-server-owned-hierarchy-c05-replanning-and-dependency-topology.md"
    ));
    let current = planning_index_with_administrative_state(
        checked_in_index,
        P04C05AdministrativeState::InProgress,
    );
    let cycle_plan = cycle_plan_with_administrative_state(
        checked_in_cycle,
        P04C05AdministrativeState::InProgress,
    );
    let later_c05 = planning_index_with_later_c05_current_action(&current);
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
        &cycle_plan,
        super::dependency_replanning_matrix::P04_C05_T01_REVIEWED_MATRIX_SHA256,
    )
    .expect("a later C05 task cursor must preserve the durable planning authority");
}

#[test]
fn p04_c05_t01_planning_authority_accepts_status_only_complete_closeout() {
    let current_index = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/plans/README.md"));
    let current_cycle = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/plans/cycles/p04-server-owned-hierarchy-c05-replanning-and-dependency-topology.md"
    ));
    let complete_index = planning_index_with_administrative_state(
        current_index,
        P04C05AdministrativeState::Complete,
    );
    let complete_cycle =
        cycle_plan_with_administrative_state(current_cycle, P04C05AdministrativeState::Complete);

    validate_current_p04_c05_planning_authority(
        &complete_index,
        &complete_cycle,
        super::dependency_replanning_matrix::P04_C05_T01_REVIEWED_MATRIX_SHA256,
    )
    .expect("the canonical status-only complete closeout must retain C05 authority");
}

#[test]
fn p04_c05_t01_planning_index_rejects_stale_digest_and_authority_mutations() {
    let checked_in_index = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/plans/README.md"));
    let checked_in_cycle = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/plans/cycles/p04-server-owned-hierarchy-c05-replanning-and-dependency-topology.md"
    ));
    let current = planning_index_with_administrative_state(
        checked_in_index,
        P04C05AdministrativeState::InProgress,
    );
    let cycle_plan = cycle_plan_with_administrative_state(
        checked_in_cycle,
        P04C05AdministrativeState::InProgress,
    );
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
            replace_planning_index_once(&current, digest, ""),
        ),
        (
            "wrong matrix digest",
            replace_planning_index_once(
                &current,
                digest,
                "0000000000000000000000000000000000000000000000000000000000000000",
            ),
        ),
        (
            "missing active authority",
            replace_planning_index_once(
                &current,
                "The standalone P04 packet is the only active planning authority.",
                "",
            ),
        ),
        (
            "wrong active authority",
            replace_planning_index_once(
                &current,
                "The standalone P04 packet is the only active planning authority.",
                "The standalone P04 packet is historical planning evidence.",
            ),
        ),
        (
            "missing current T07 closeout cursor",
            replace_planning_index_once(
                &current,
                "T07 is task-clean through\n`595513f94d5e44edf52438e57496019fa3374620`. Final verification returned C05\nto `in_progress` for a closeout-cursor compatibility correction.",
                "",
            ),
        ),
        (
            "mutated T07 task-clean head",
            replace_planning_index_once(
                &current,
                P04_C05_T07_TASK_CLEAN_HEAD,
                "0000000000000000000000000000000000000000",
            ),
        ),
        (
            "missing frozen C06 handoff",
            replace_planning_index_once(
                &current,
                "The C06 handoff vocabulary is frozen at `RPL-04..07`, `REC-01..09`,\n`RES-01/02/04/05`, and the C06 structured review-report writer.\nNo detailed C06 plan exists before C05 publication.",
                "",
            ),
        ),
        (
            "wrong C05 status",
            replace_planning_index_once(
                &current,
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
            validate_current_p04_c05_planning_authority(&mutation, &cycle_plan, digest).is_err(),
            "planning-index validator accepted {name}"
        );
    }
    assert_eq!(
        validate_current_p04_c05_planning_authority(&current, &cycle_plan, "wrong-computed-digest"),
        Err(P04C05PlanningIndexError::ComputedMatrixDigest)
    );
}

#[test]
fn p04_c05_t07_stale_canonical_closeout_authority_cannot_borrow_transplanted_value() {
    let index = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/plans/README.md"));
    for (name, canonical, stale) in p04_c05_closeout_authority_fixtures() {
        let stale_canonical = replace_planning_index_once(index, canonical, &stale);
        let transplanted = planning_index_with_historical_record(&stale_canonical, canonical);
        assert_p04_c05_closeout_authority_rejected(
            &transplanted,
            &format!("stale canonical {name} plus a transplanted expected value"),
        );
    }
}

#[test]
fn p04_c05_t07_duplicate_exact_closeout_authority_is_rejected() {
    let index = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/plans/README.md"));
    for (name, canonical, _) in p04_c05_closeout_authority_fixtures() {
        let duplicate = planning_index_with_historical_record(index, canonical);
        assert_p04_c05_closeout_authority_rejected(
            &duplicate,
            &format!("duplicate exact {name} claim"),
        );
    }
}

#[test]
fn p04_c05_t07_conflicting_alternate_closeout_authority_is_rejected() {
    let index = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/plans/README.md"));
    for (name, _, alternate) in p04_c05_closeout_authority_fixtures() {
        let conflicting = planning_index_with_historical_record(index, &alternate);
        assert_p04_c05_closeout_authority_rejected(
            &conflicting,
            &format!("conflicting alternate {name} claim"),
        );
    }
}

#[test]
fn p04_c05_t07_wrong_section_closeout_authority_relocation_is_rejected() {
    let index = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/plans/README.md"));
    for (name, canonical, _) in p04_c05_closeout_authority_fixtures() {
        let without_canonical = replace_planning_index_once(index, canonical, "");
        let relocated = planning_index_with_historical_record(&without_canonical, canonical);
        assert_p04_c05_closeout_authority_rejected(
            &relocated,
            &format!("wrong-section relocation of {name}"),
        );
    }
}

#[test]
fn p04_c05_t01_planning_authority_rejects_mixed_status_and_closeout_claims() {
    let checked_in_index = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/plans/README.md"));
    let checked_in_cycle = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/plans/cycles/p04-server-owned-hierarchy-c05-replanning-and-dependency-topology.md"
    ));
    let current_index = planning_index_with_administrative_state(
        checked_in_index,
        P04C05AdministrativeState::InProgress,
    );
    let current_cycle = cycle_plan_with_administrative_state(
        checked_in_cycle,
        P04C05AdministrativeState::InProgress,
    );
    let complete_cycle =
        cycle_plan_with_administrative_state(checked_in_cycle, P04C05AdministrativeState::Complete);
    let digest = super::dependency_replanning_matrix::P04_C05_T01_REVIEWED_MATRIX_SHA256;
    assert_eq!(
        validate_current_p04_c05_planning_authority(&current_index, &complete_cycle, digest),
        Err(P04C05PlanningIndexError::MissingAuthority(
            "active C05 artifact row"
        ))
    );

    let mixed_index = format!("{current_index}\n{P04_C05_COMPLETE_CLOSEOUT}\n");
    assert!(
        validate_current_p04_c05_planning_authority(&mixed_index, &current_cycle, digest).is_err(),
        "mixed in-progress and complete closeout claims must fail closed"
    );

    let published_index = format!("{current_index}\nC05 is published.\n");
    assert!(
        validate_current_p04_c05_planning_authority(&published_index, &current_cycle, digest)
            .is_err(),
        "pre-publication C05 publication claims must fail closed"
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
