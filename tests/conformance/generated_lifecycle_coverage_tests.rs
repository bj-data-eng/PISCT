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
    source_blocks: Vec<String>,
    paragraphs: Vec<String>,
    paragraph_records: Vec<Vec<String>>,
    table_lines: Vec<String>,
    normalized_index: String,
    normalized_index_lowercase: String,
    normalized_authority_index_lowercase: String,
}

fn normalize_p04_c05_record(record: &str) -> String {
    record
        .split_ascii_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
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

fn p04_c05_contains_html_syntax(source: &str) -> bool {
    let bytes = source.as_bytes();
    bytes.iter().enumerate().any(|(start, byte)| match *byte {
        b'<' => {
            let mut cursor = start + 1;
            while bytes.get(cursor).is_some_and(u8::is_ascii_whitespace) {
                cursor += 1;
            }
            bytes.get(cursor).is_some_and(|next| {
                next.is_ascii_alphabetic() || matches!(next, b'/' | b'!' | b'?')
            })
        }
        b'&' => bytes
            .get(start + 1)
            .is_some_and(|next| next.is_ascii_alphabetic() || *next == b'#'),
        _ => false,
    })
}

fn p04_c05_link_destination_end(source: &str, start: usize) -> Option<usize> {
    let bytes = source.as_bytes();
    let opener = *bytes.get(start)?;
    let closer = match opener {
        b'(' => b')',
        b'[' => b']',
        _ => return None,
    };
    let mut depth = 1_u32;
    let mut cursor = start + 1;
    while let Some(&byte) = bytes.get(cursor) {
        if byte == b'\\' {
            cursor = cursor.saturating_add(2);
            continue;
        }
        if byte == opener && opener == b'(' {
            depth += 1;
        } else if byte == closer {
            depth -= 1;
            if depth == 0 {
                return Some(cursor + 1);
            }
        }
        cursor += 1;
    }
    None
}

fn p04_c05_markdown_delimiters(source: &str) -> Vec<bool> {
    let bytes = source.as_bytes();
    let mut delimiters = vec![false; bytes.len()];
    let mut cursor = 0;
    while let Some(&byte) = bytes.get(cursor) {
        if byte == b'['
            && let Some(relative_close) = source[cursor + 1..].find(']')
        {
            let close = cursor + 1 + relative_close;
            if p04_c05_link_destination_end(source, close + 1).is_some() {
                delimiters[cursor] = true;
                delimiters[close] = true;
            }
        }

        if matches!(byte, b'*' | b'_' | b'~' | b'`') {
            let run_end = bytes[cursor..]
                .iter()
                .position(|candidate| *candidate != byte)
                .map_or(bytes.len(), |offset| cursor + offset);
            let run_length = run_end - cursor;
            if byte != b'~' || run_length >= 2 {
                let mut candidate = run_end;
                while candidate + run_length <= bytes.len() {
                    let matching_run = bytes[candidate..candidate + run_length]
                        .iter()
                        .all(|value| *value == byte);
                    let exact_run = bytes.get(candidate.wrapping_sub(1)) != Some(&byte)
                        && bytes.get(candidate + run_length) != Some(&byte);
                    let nonempty_content = bytes[run_end..candidate]
                        .iter()
                        .any(|value| !value.is_ascii_whitespace());
                    if matching_run && exact_run && nonempty_content {
                        delimiters[cursor..run_end].fill(true);
                        delimiters[candidate..candidate + run_length].fill(true);
                        break;
                    }
                    candidate += 1;
                }
            }
            cursor = run_end;
            continue;
        }
        cursor += 1;
    }
    delimiters
}

fn normalize_p04_c05_authority_markdown(source: &str) -> String {
    let bytes = source.as_bytes();
    let delimiters = p04_c05_markdown_delimiters(source);
    let mut rendered = String::with_capacity(source.len());
    let mut cursor = 0;
    while let Some(&byte) = bytes.get(cursor) {
        match byte {
            b']' if delimiters[cursor] => {
                cursor += 1;
                if let Some(end) = p04_c05_link_destination_end(source, cursor) {
                    cursor = end;
                }
            }
            b'[' | b'*' | b'_' | b'~' | b'`' if delimiters[cursor] => cursor += 1,
            b'\\' => {
                if let Some(&escaped) = bytes.get(cursor + 1)
                    && escaped.is_ascii_punctuation()
                {
                    rendered.push(char::from(escaped));
                    cursor += 2;
                } else {
                    rendered.push('\\');
                    cursor += 1;
                }
            }
            _ => {
                rendered.push(char::from(byte));
                cursor += 1;
            }
        }
    }
    normalize_p04_c05_record(&rendered)
}

fn p04_c05_active_packet(index: &str) -> Result<P04C05ActivePacket, P04C05PlanningIndexError> {
    const ACTIVE_HEADING: &str = "## 1. Active Packet";
    const HISTORICAL_HEADING: &str = "## 2. Historical Evidence";
    if !index.ends_with('\n')
        || index
            .bytes()
            .any(|byte| byte != b'\n' && !(b' '..=b'~').contains(&byte))
        || index
            .lines()
            .any(|line| line.starts_with(' ') || line.ends_with(' ') || line.contains("  "))
    {
        return Err(P04C05PlanningIndexError::MissingAuthority(
            "canonical ASCII Markdown structure",
        ));
    }
    if p04_c05_contains_html_syntax(index) {
        return Err(P04C05PlanningIndexError::MissingAuthority(
            "HTML-free planning authority",
        ));
    }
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
    let normalized_index = normalize_p04_c05_record(index);
    let normalized_index_lowercase = normalized_index.to_ascii_lowercase();
    let normalized_authority_index_lowercase =
        normalize_p04_c05_authority_markdown(index).to_ascii_lowercase();
    Ok(P04C05ActivePacket {
        source_blocks: source_paragraphs
            .iter()
            .map(|block| (*block).to_owned())
            .collect(),
        paragraphs,
        paragraph_records,
        table_lines,
        normalized_index,
        normalized_index_lowercase,
        normalized_authority_index_lowercase,
    })
}

fn require_canonical_p04_c05_active_packet_structure(
    packet: &P04C05ActivePacket,
) -> Result<(), P04C05PlanningIndexError> {
    const OVERLAY_RERUN: &str = "```sh\nSURGEIST_CONFORMANCE_SCENARIO=replanning-dependency-topology cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture\n```";
    if packet.source_blocks.len() != 7
        || packet.source_blocks[1].lines().count() != 10
        || packet.source_blocks[4] != OVERLAY_RERUN
    {
        return Err(P04C05PlanningIndexError::MissingAuthority(
            "canonical Active Packet records",
        ));
    }
    for paragraph in [0, 2, 3, 5, 6] {
        if packet.source_blocks[paragraph].lines().any(|line| {
            line.is_empty()
                || line.starts_with('#')
                || line.starts_with('>')
                || line.starts_with('|')
                || line.starts_with("- ")
                || line.starts_with("* ")
                || line.starts_with("+ ")
                || line.starts_with("```")
        }) {
            return Err(P04C05PlanningIndexError::MissingAuthority(
                "canonical Active Packet records",
            ));
        }
    }
    Ok(())
}

fn p04_c05_authority_marker(kind: P04C05AuthorityKind) -> &'static str {
    match kind {
        P04C05AuthorityKind::TaskCleanHeads => "T01 is task-clean through",
        P04C05AuthorityKind::ReportDigest => "The current T07 authority reruns",
        P04C05AuthorityKind::C06Handoff => "The C06 handoff vocabulary is frozen",
        P04C05AuthorityKind::NoDetailedC06Plan => "No detailed C06 plan exists",
        P04C05AuthorityKind::StatusBoundCloseout => "Final verification",
    }
}

fn require_exact_p04_c05_authority(
    packet: &P04C05ActivePacket,
    kind: P04C05AuthorityKind,
    expected: &str,
    name: &'static str,
) -> Result<(), P04C05PlanningIndexError> {
    let marker = p04_c05_authority_marker(kind);
    if packet
        .normalized_authority_index_lowercase
        .matches(&marker.to_ascii_lowercase())
        .count()
        != 1
        || packet.normalized_index.matches(expected).count() != 1
    {
        return Err(P04C05PlanningIndexError::MissingAuthority(name));
    }
    Ok(())
}

fn require_unique_p04_c05_authority_anchor(
    packet: &P04C05ActivePacket,
    anchor: &str,
    name: &'static str,
) -> Result<(), P04C05PlanningIndexError> {
    if packet
        .normalized_index_lowercase
        .matches(&anchor.to_ascii_lowercase())
        .count()
        != 1
    {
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
    const C01_ROW: &str = "| `plans/cycles/p04-server-owned-hierarchy-c01-atomic-hierarchy-cutover.md` | complete | `1fc37bce7280e5cc27ba27b4763ddf35a2ad7763e409a5c7cd208ed51a42bf2a` | `624f4a8f8bd89914a84dea5c63b78d411b3ac0e1` |";
    const C02_ROW: &str = "| `plans/cycles/p04-server-owned-hierarchy-c02-declarative-harness-foundation.md` | complete | `0f00faac02fba94f693edfffbf5388524b0c0ca2caa1289e734e39d6caf99e7e` | `5f70414b33c713830cfa83eb2d2e1152423b6671` |";
    const C03_ROW: &str = "| `plans/cycles/p04-server-owned-hierarchy-c03-lifecycle-authority-matrix.md` | complete | `9001ee145bc93636c1600470cd02f19bd3c111e77401982823cf544b9f3f1b14` | `8d588fff59d6c72c4adebd821d2c616cc5f92a54` |";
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
    let expected_table = [
        "| Artifact | Administrative status | Reviewed revision | Reviewed artifact commit |",
        "| --- | --- | --- | --- |",
        SPEC_ROW,
        SEQUENCE_ROW,
        C01_ROW,
        C02_ROW,
        C03_ROW,
        C04_ROW,
        c05_row.as_str(),
        matrix_row.as_str(),
    ];
    if packet
        .table_lines
        .iter()
        .filter(|line| line.as_str() == c05_row)
        .count()
        != 1
    {
        return Err(P04C05PlanningIndexError::MissingAuthority(
            "active C05 artifact row",
        ));
    }
    if packet
        .table_lines
        .iter()
        .map(String::as_str)
        .ne(expected_table)
    {
        return Err(P04C05PlanningIndexError::MissingAuthority(
            "canonical Active Packet table",
        ));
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
    require_canonical_p04_c05_active_packet_structure(&packet)?;
    if packet.paragraph_records[2].len() != 11 || packet.paragraph_records[3].len() != 2 {
        return Err(P04C05PlanningIndexError::MissingAuthority(
            "canonical Active Packet narrative",
        ));
    }
    require_p04_c05_record_position(
        &packet,
        2,
        3,
        "Its revised 32-row matrix and 386-line cycle plan received a clean planning review.",
        "reviewed matrix and plan dimensions",
    )?;
    require_p04_c05_record_position(
        &packet,
        2,
        10,
        "No later detailed cycle plan exists.",
        "no later detailed cycle plan",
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
    require_p04_c05_record_position(
        &packet,
        3,
        1,
        "Its exact overlay rerun is:",
        "frozen T07 overlay rerun",
    )?;
    require_exact_p04_c05_authority(
        &packet,
        P04C05AuthorityKind::ReportDigest,
        &report_digest,
        "frozen T07 report digest",
    )?;
    for (name, anchor) in [
        (
            "T01 task-clean head",
            "e9ca804ac2ac7e9c9788ccfc456c179ac6f9f1e2",
        ),
        (
            "T02 task-clean head",
            "35a479cb67da95c38a8e5e9ef076c0841c487006",
        ),
        (
            "T05 task-clean head",
            "52a83fff3af3b4abf1d41730fdc40423cfd908d3",
        ),
        (
            "T06 task-clean head",
            "70bdc52c7eee605a2642c5838f85445e28caae0c",
        ),
        ("T07 task-clean head", P04_C05_T07_TASK_CLEAN_HEAD),
        ("tagged report digest", "sha256:"),
        ("TOP report range", "TOP-01..10"),
        ("NEG report range", "NEG-01..14"),
        ("RPL report range", "RPL-01..03"),
        ("RES report case", "RES-03"),
        ("COV report range", "COV-01..04"),
        ("deferred RPL range", "RPL-04..07"),
        ("deferred REC range", "REC-01..09"),
        ("deferred RES cases", "RES-01/02/04/05"),
    ] {
        require_unique_p04_c05_authority_anchor(&packet, anchor, name)?;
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

fn planning_index_with_historical_record(index: &str, record: &str) -> String {
    const HISTORICAL_HEADING: &str = "## 2. Historical Evidence";
    replace_planning_index_once(
        index,
        HISTORICAL_HEADING,
        &format!("{HISTORICAL_HEADING}\n\n{record}"),
    )
}

fn p04_c05_closeout_authority_fixtures(
    state: P04C05AdministrativeState,
) -> Vec<(&'static str, &'static str, String)> {
    let closeout = match state {
        P04C05AdministrativeState::InProgress => P04_C05_IN_PROGRESS_CLOSEOUT_SOURCE,
        P04C05AdministrativeState::Complete => P04_C05_COMPLETE_CLOSEOUT_SOURCE,
    };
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
            closeout,
            match state {
                P04C05AdministrativeState::InProgress => closeout.replacen(
                    "closeout-cursor compatibility correction",
                    "different closeout correction",
                    1,
                ),
                P04C05AdministrativeState::Complete => closeout.replacen(
                    "holistic review are the current action",
                    "holistic review are a different action",
                    1,
                ),
            },
        ),
    ]
}

fn assert_p04_c05_closeout_authority_rejected(
    index: &str,
    state: P04C05AdministrativeState,
    context: &str,
) {
    let checked_in_cycle = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/plans/cycles/p04-server-owned-hierarchy-c05-replanning-and-dependency-topology.md"
    ));
    let cycle_plan = cycle_plan_with_administrative_state(checked_in_cycle, state);
    assert!(
        validate_current_p04_c05_planning_authority(
            index,
            &cycle_plan,
            super::dependency_replanning_matrix::P04_C05_T01_REVIEWED_MATRIX_SHA256,
        )
        .is_err(),
        "planning-index validator accepted {context}"
    );
}

fn planning_index_with_wrapped_historical_record(
    index: &str,
    wrapper: &str,
    record: &str,
) -> String {
    let wrapped = match wrapper {
        "list item" => record
            .lines()
            .map(|line| format!("- {line}"))
            .collect::<Vec<_>>()
            .join("\n"),
        "table cell" => record
            .lines()
            .map(|line| format!("| {line} |"))
            .collect::<Vec<_>>()
            .join("\n"),
        "fenced code" => format!("```text\n{record}\n```"),
        "blockquote" => record
            .lines()
            .map(|line| format!("> {line}"))
            .collect::<Vec<_>>()
            .join("\n"),
        "heading" => record
            .lines()
            .map(|line| format!("### {line}"))
            .collect::<Vec<_>>()
            .join("\n"),
        "indented code" => record
            .lines()
            .map(|line| format!("    {line}"))
            .collect::<Vec<_>>()
            .join("\n"),
        other => panic!("unknown authority wrapper {other:?}"),
    };
    planning_index_with_historical_record(index, &wrapped)
}

fn p04_c05_inline_authority_variants(source: &str, marker: &str) -> Vec<(&'static str, String)> {
    let (prefix, final_word) = marker
        .rsplit_once(' ')
        .expect("authority marker contains a final word");
    let split = final_word.len() / 2;
    let entity_character = final_word.as_bytes()[split];
    let entity_split = format!(
        "{}&#{};{}",
        &final_word[..split],
        entity_character,
        &final_word[split + 1..]
    );
    let delimiter_split = format!(
        "{}**{}**{}",
        &final_word[..split],
        &final_word[split..split + 1],
        &final_word[split + 1..]
    );
    [
        ("inline emphasis", format!("{prefix} *{final_word}*")),
        ("inline strong", format!("{prefix} **{final_word}**")),
        ("inline code", format!("{prefix} `{final_word}`")),
        (
            "link text",
            format!("{prefix} [{final_word}](https://example.invalid/authority)"),
        ),
        (
            "nested HTML",
            format!("{prefix} <strong data-kind=\"authority\"><em>{final_word}</em></strong>"),
        ),
        ("numeric HTML entity", format!("{prefix} {entity_split}")),
        ("delimiter split", format!("{prefix} {delimiter_split}")),
    ]
    .into_iter()
    .map(|(name, inline_marker)| (name, source.replacen(marker, &inline_marker, 1)))
    .collect()
}

fn p04_c05_html_concealed_authority_variants(
    source: &str,
    marker: &str,
) -> Vec<(&'static str, String)> {
    let split = marker.len() / 2;
    let named_zero_width_marker =
        format!("{}&ZeroWidthSpace;{}", &marker[..split], &marker[split..]);
    let unquoted_source = source
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':') {
                char::from(byte).to_string()
            } else {
                format!("&#{byte};")
            }
        })
        .collect::<String>();
    let named_entities = [
        "ZeroWidthSpace",
        "zwnj",
        "zwj",
        "NoBreak",
        "NegativeVeryThinSpace",
    ];
    let mut variants = vec![
        ("HTML comment", format!("<!-- {source} -->")),
        (
            "double-quoted HTML attribute",
            format!("<span data-authority=\"{source}\">archived</span>"),
        ),
        (
            "single-quoted HTML attribute",
            format!("<span data-authority='{source}'>archived</span>"),
        ),
        (
            "unquoted HTML attribute",
            format!("<span data-authority={unquoted_source}>archived</span>"),
        ),
        (
            "nested HTML attribute",
            format!("<span><em data-authority=\"{source}\">archived</em></span>"),
        ),
        ("HTML tag text", format!("<span>{source}</span>")),
        (
            "unterminated HTML comment",
            source.replacen(marker, &format!("<!--{named_zero_width_marker}"), 1),
        ),
        (
            "malformed HTML comment",
            source.replacen(marker, &format!("<!-{named_zero_width_marker}->"), 1),
        ),
        (
            "unterminated HTML tag",
            source.replacen(
                marker,
                &format!("<span data-authority=\"{named_zero_width_marker}\""),
                1,
            ),
        ),
        (
            "unterminated quoted HTML attribute",
            source.replacen(
                marker,
                &format!("<span data-authority=\"{named_zero_width_marker}"),
                1,
            ),
        ),
        (
            "numeric HTML entity without semicolon",
            source.replacen(
                marker,
                &format!("{}&#8203{}", &marker[..split], &marker[split..]),
                1,
            ),
        ),
        (
            "named HTML entity without semicolon",
            source.replacen(
                marker,
                &format!("{}&nbsp{}", &marker[..split], &marker[split..]),
                1,
            ),
        ),
    ];
    variants.extend(named_entities.into_iter().map(|entity| {
        (
            "named zero-width HTML entity",
            source.replacen(
                marker,
                &format!("{}&{entity};{}", &marker[..split], &marker[split..]),
                1,
            ),
        )
    }));
    variants
}

fn p04_c05_alternate_authority_claims(
    state: P04C05AdministrativeState,
) -> Vec<(&'static str, String, &'static str)> {
    let mut claims = p04_c05_closeout_authority_fixtures(state)
        .into_iter()
        .map(|(name, _, alternate)| {
            let marker = match name {
                "task-clean heads" => p04_c05_authority_marker(P04C05AuthorityKind::TaskCleanHeads),
                "frozen report digest" => {
                    p04_c05_authority_marker(P04C05AuthorityKind::ReportDigest)
                }
                "C06 handoff" => p04_c05_authority_marker(P04C05AuthorityKind::C06Handoff),
                "status-bound closeout" => {
                    p04_c05_authority_marker(P04C05AuthorityKind::StatusBoundCloseout)
                }
                other => panic!("unknown alternate authority claim {other:?}"),
            };
            (name, alternate, marker)
        })
        .collect::<Vec<_>>();
    claims.push((
        "no detailed C06 plan",
        "No detailed C06 plan exists after C05 publication.".to_owned(),
        p04_c05_authority_marker(P04C05AuthorityKind::NoDetailedC06Plan),
    ));
    claims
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
    for (name, canonical, stale) in
        p04_c05_closeout_authority_fixtures(P04C05AdministrativeState::InProgress)
    {
        let stale_canonical = replace_planning_index_once(index, canonical, &stale);
        let transplanted = planning_index_with_historical_record(&stale_canonical, canonical);
        assert_p04_c05_closeout_authority_rejected(
            &transplanted,
            P04C05AdministrativeState::InProgress,
            &format!("stale canonical {name} plus a transplanted expected value"),
        );
    }
}

#[test]
fn p04_c05_t07_duplicate_exact_closeout_authority_is_rejected() {
    let index = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/plans/README.md"));
    for (name, canonical, _) in
        p04_c05_closeout_authority_fixtures(P04C05AdministrativeState::InProgress)
    {
        let duplicate = planning_index_with_historical_record(index, canonical);
        assert_p04_c05_closeout_authority_rejected(
            &duplicate,
            P04C05AdministrativeState::InProgress,
            &format!("duplicate exact {name} claim"),
        );
    }
}

#[test]
fn p04_c05_t07_conflicting_alternate_closeout_authority_is_rejected() {
    let index = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/plans/README.md"));
    for (name, _, alternate) in
        p04_c05_closeout_authority_fixtures(P04C05AdministrativeState::InProgress)
    {
        let conflicting = planning_index_with_historical_record(index, &alternate);
        assert_p04_c05_closeout_authority_rejected(
            &conflicting,
            P04C05AdministrativeState::InProgress,
            &format!("conflicting alternate {name} claim"),
        );
    }
}

#[test]
fn p04_c05_t07_wrong_section_closeout_authority_relocation_is_rejected() {
    let index = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/plans/README.md"));
    for (name, canonical, _) in
        p04_c05_closeout_authority_fixtures(P04C05AdministrativeState::InProgress)
    {
        let without_canonical = replace_planning_index_once(index, canonical, "");
        let relocated = planning_index_with_historical_record(&without_canonical, canonical);
        assert_p04_c05_closeout_authority_rejected(
            &relocated,
            P04C05AdministrativeState::InProgress,
            &format!("wrong-section relocation of {name}"),
        );
    }
}

#[test]
fn p04_c05_t07_markdown_wrapped_duplicate_authorities_are_rejected_in_both_states() {
    let checked_in_index = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/plans/README.md"));
    for state in [
        P04C05AdministrativeState::InProgress,
        P04C05AdministrativeState::Complete,
    ] {
        let index = planning_index_with_administrative_state(checked_in_index, state);
        for (name, canonical, _) in p04_c05_closeout_authority_fixtures(state) {
            for wrapper in [
                "list item",
                "table cell",
                "fenced code",
                "blockquote",
                "heading",
                "indented code",
            ] {
                let duplicate =
                    planning_index_with_wrapped_historical_record(&index, wrapper, canonical);
                assert_p04_c05_closeout_authority_rejected(
                    &duplicate,
                    state,
                    &format!("{wrapper} duplicate exact {name} claim in {state:?}"),
                );
            }
        }
    }
}

#[test]
fn p04_c05_t07_markdown_wrapped_conflicting_authorities_are_rejected_in_both_states() {
    let checked_in_index = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/plans/README.md"));
    for state in [
        P04C05AdministrativeState::InProgress,
        P04C05AdministrativeState::Complete,
    ] {
        let index = planning_index_with_administrative_state(checked_in_index, state);
        for (name, _, alternate) in p04_c05_closeout_authority_fixtures(state) {
            for wrapper in [
                "list item",
                "table cell",
                "fenced code",
                "blockquote",
                "heading",
                "indented code",
            ] {
                let conflicting =
                    planning_index_with_wrapped_historical_record(&index, wrapper, &alternate);
                assert_p04_c05_closeout_authority_rejected(
                    &conflicting,
                    state,
                    &format!("{wrapper} conflicting alternate {name} claim in {state:?}"),
                );
            }
        }
    }
}

#[test]
fn p04_c05_t07_inline_markdown_conflicting_authorities_are_rejected_in_both_states() {
    let checked_in_index = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/plans/README.md"));
    for state in [
        P04C05AdministrativeState::InProgress,
        P04C05AdministrativeState::Complete,
    ] {
        let index = planning_index_with_administrative_state(checked_in_index, state);
        for (claim_name, alternate, marker) in p04_c05_alternate_authority_claims(state) {
            for (inline_name, rendered_claim) in
                p04_c05_inline_authority_variants(&alternate, marker)
            {
                let conflicting = planning_index_with_historical_record(&index, &rendered_claim);
                assert_p04_c05_closeout_authority_rejected(
                    &conflicting,
                    state,
                    &format!("{inline_name} conflicting alternate {claim_name} claim in {state:?}"),
                );
            }
        }
    }
}

#[test]
fn p04_c05_t07_combined_block_and_inline_authorities_are_rejected_in_both_states() {
    let checked_in_index = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/plans/README.md"));
    for state in [
        P04C05AdministrativeState::InProgress,
        P04C05AdministrativeState::Complete,
    ] {
        let index = planning_index_with_administrative_state(checked_in_index, state);
        for (claim_name, alternate, marker) in p04_c05_alternate_authority_claims(state) {
            let (_, delimiter_claim) = p04_c05_inline_authority_variants(&alternate, marker)
                .into_iter()
                .find(|(name, _)| *name == "delimiter split")
                .expect("delimiter-split authority fixture");
            for wrapper in [
                "list item",
                "table cell",
                "fenced code",
                "blockquote",
                "heading",
                "indented code",
            ] {
                let conflicting = planning_index_with_wrapped_historical_record(
                    &index,
                    wrapper,
                    &delimiter_claim,
                );
                assert_p04_c05_closeout_authority_rejected(
                    &conflicting,
                    state,
                    &format!(
                        "{wrapper} plus inline delimiter conflicting alternate {claim_name} claim in {state:?}"
                    ),
                );
            }
        }
    }
}

#[test]
fn p04_c05_t07_html_concealed_authorities_are_rejected_in_both_states() {
    let checked_in_index = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/plans/README.md"));
    for state in [
        P04C05AdministrativeState::InProgress,
        P04C05AdministrativeState::Complete,
    ] {
        let index = planning_index_with_administrative_state(checked_in_index, state);
        for (claim_name, alternate, marker) in p04_c05_alternate_authority_claims(state) {
            for (concealment, concealed_claim) in
                p04_c05_html_concealed_authority_variants(&alternate, marker)
            {
                let conflicting = planning_index_with_historical_record(&index, &concealed_claim);
                assert_p04_c05_closeout_authority_rejected(
                    &conflicting,
                    state,
                    &format!("{concealment} conflicting alternate {claim_name} claim in {state:?}"),
                );
            }
        }
    }
}

#[test]
fn p04_c05_t07_wrapped_html_concealed_authorities_are_rejected_in_both_states() {
    let checked_in_index = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/plans/README.md"));
    for state in [
        P04C05AdministrativeState::InProgress,
        P04C05AdministrativeState::Complete,
    ] {
        let index = planning_index_with_administrative_state(checked_in_index, state);
        for (claim_name, alternate, marker) in p04_c05_alternate_authority_claims(state) {
            for (concealment, concealed_claim) in
                p04_c05_html_concealed_authority_variants(&alternate, marker)
            {
                for wrapper in [
                    "list item",
                    "table cell",
                    "fenced code",
                    "blockquote",
                    "heading",
                    "indented code",
                ] {
                    let conflicting = planning_index_with_wrapped_historical_record(
                        &index,
                        wrapper,
                        &concealed_claim,
                    );
                    assert_p04_c05_closeout_authority_rejected(
                        &conflicting,
                        state,
                        &format!(
                            "{wrapper} plus {concealment} conflicting alternate {claim_name} claim in {state:?}"
                        ),
                    );
                }
            }
        }
    }
}

#[test]
fn p04_c05_t07_non_markdown_punctuation_does_not_create_authority_equivalence() {
    let checked_in_index = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/plans/README.md"));
    let historical = planning_index_with_historical_record(
        checked_in_index,
        "Final_verification and Final~verification are historical identifiers, not closeout claims.",
    );
    let checked_in_cycle = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/plans/cycles/p04-server-owned-hierarchy-c05-replanning-and-dependency-topology.md"
    ));

    validate_current_p04_c05_planning_authority(
        &historical,
        checked_in_cycle,
        super::dependency_replanning_matrix::P04_C05_T01_REVIEWED_MATRIX_SHA256,
    )
    .expect("non-Markdown punctuation must not become closeout authority");
}

#[test]
fn p04_c05_t07_noncanonical_case_and_whitespace_authorities_are_rejected() {
    let checked_in_index = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/plans/README.md"));
    for state in [
        P04C05AdministrativeState::InProgress,
        P04C05AdministrativeState::Complete,
    ] {
        let index = planning_index_with_administrative_state(checked_in_index, state);
        for (name, canonical, _) in p04_c05_closeout_authority_fixtures(state) {
            for (mutation, malformed) in [
                ("ASCII case-folded", canonical.to_ascii_lowercase()),
                ("repeated ASCII space", canonical.replacen(' ', "  ", 1)),
                (
                    "Unicode non-breaking space",
                    canonical.replacen(' ', "\u{a0}", 1),
                ),
            ] {
                let wrapped =
                    planning_index_with_wrapped_historical_record(&index, "blockquote", &malformed);
                assert_p04_c05_closeout_authority_rejected(
                    &wrapped,
                    state,
                    &format!("{mutation} {name} claim in {state:?}"),
                );
            }
        }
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
