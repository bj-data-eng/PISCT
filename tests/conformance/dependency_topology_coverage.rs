use std::collections::{BTreeMap, BTreeSet};

use super::{
    dependency_replanning_matrix::{
        CaseFamily, DependencyReplanningMatrix, ExpectedResult, P04_C05_T01_REVIEWED_MATRIX_SHA256,
    },
    dependency_replanning_program::DependencyReplanningPrograms,
    dependency_replanning_receipt::{AuthoritativeTestReceipt, PublicResultClass},
    dependency_topology_runner::{
        execute_reviewed_invalid_topology, execute_reviewed_replanning,
        execute_reviewed_resumption, execute_valid_topology, runner_case_ids_for_test,
    },
};

const MATRIX: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/plans/cycles/p04-server-owned-hierarchy-c05-topology-replanning-matrix.tsv"
));
const OPERATIONAL_ROWS: usize = 28;
const META_ROWS: usize = 4;
const TOTAL_ROWS: usize = OPERATIONAL_ROWS + META_ROWS;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct C05CoverageError(String);

impl std::fmt::Display for C05CoverageError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum EvidenceClass {
    ExecutedSuccessEffect,
    ExecutedSuccessNoEffect,
    ExecutedRejectionNoEffect,
    ExecutedRollbackNoEffect,
    DerivedMetaReceipt,
}

impl EvidenceClass {
    const fn as_str(self) -> &'static str {
        match self {
            Self::ExecutedSuccessEffect => "executed-success-effect",
            Self::ExecutedSuccessNoEffect => "executed-success-no-effect",
            Self::ExecutedRejectionNoEffect => "executed-rejection-no-effect",
            Self::ExecutedRollbackNoEffect => "executed-rollback-no-effect",
            Self::DerivedMetaReceipt => "derived-meta-receipt",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CoverageEntry {
    case_id: String,
    owner: &'static str,
    family: &'static str,
    result: &'static str,
    evidence_class: EvidenceClass,
    evidence_link: String,
    receipt_closure: &'static str,
    readback_closure: &'static str,
    cleanup_closure: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct C05CoverageReport {
    entries: Vec<CoverageEntry>,
    rendered: String,
    digest: String,
    owner_counts: BTreeMap<&'static str, usize>,
    family_counts: BTreeMap<&'static str, usize>,
    byte_stable_under_reorder: bool,
    semantic_mutations_rejected: bool,
}

impl C05CoverageReport {
    pub(super) fn row_count(&self) -> usize {
        self.entries.len()
    }

    pub(super) fn operational_receipt_count(&self) -> usize {
        self.entries
            .iter()
            .filter(|entry| entry.evidence_class != EvidenceClass::DerivedMetaReceipt)
            .count()
    }

    pub(super) fn meta_receipt_count(&self) -> usize {
        self.entries
            .iter()
            .filter(|entry| entry.evidence_class == EvidenceClass::DerivedMetaReceipt)
            .count()
    }

    pub(super) fn rendered(&self) -> &str {
        &self.rendered
    }

    pub(super) fn digest(&self) -> &str {
        &self.digest
    }

    pub(super) fn evidence_links(&self) -> Vec<&str> {
        self.entries
            .iter()
            .map(|entry| entry.evidence_link.as_str())
            .collect()
    }

    pub(super) fn owner_counts(&self) -> &BTreeMap<&'static str, usize> {
        &self.owner_counts
    }

    pub(super) fn family_counts(&self) -> &BTreeMap<&'static str, usize> {
        &self.family_counts
    }

    pub(super) const fn byte_stable_under_reorder(&self) -> bool {
        self.byte_stable_under_reorder
    }

    pub(super) const fn semantic_mutations_rejected(&self) -> bool {
        self.semantic_mutations_rejected
    }
}

pub(super) fn execute_reviewed_coverage() -> Result<C05CoverageReport, C05CoverageError> {
    let matrix = DependencyReplanningMatrix::parse(MATRIX)
        .map_err(|error| rejected(format!("reviewed matrix: {error:?}")))?;
    let programs = DependencyReplanningPrograms::lower(&matrix)
        .map_err(|error| rejected(format!("reviewed program registry: {error:?}")))?;
    let order = matrix
        .cases()
        .iter()
        .enumerate()
        .map(|(index, case)| (case.id().as_str(), index))
        .collect::<BTreeMap<_, _>>();
    validate_inventory_authority(&matrix, &programs)?;

    let mut receipts = execute_valid_topology(&matrix, &programs)
        .map_err(|error| rejected(format!("TOP execution: {error:?}")))?;
    receipts.extend(
        execute_reviewed_invalid_topology()
            .map_err(|error| rejected(format!("NEG execution: {error:?}")))?,
    );
    receipts.extend(
        execute_reviewed_replanning()
            .map_err(|error| rejected(format!("RPL execution: {error:?}")))?,
    );
    let resumption = execute_reviewed_resumption()
        .map_err(|error| rejected(format!("RES-03 execution: {error:?}")))?;
    if resumption.case_id() != "RES-03"
        || resumption.operation() != "coordinator_publish"
        || resumption.result_class() != "retryable backend failure"
        || resumption.interruption_classification() != "lifecycle.planning_snapshot_proposed"
        || resumption.interruption_point() != "before_commit"
        || !resumption.public_readback_unchanged()
        || !resumption.durable_state_unchanged()
        || !resumption.clean_retry_committed_once()
        || resumption.authoritative_receipt_count() != 1
        || resumption.cleanup().spawned_processes != 1
        || resumption.cleanup().live_processes != 0
        || resumption.cleanup().pending_reaper
        || resumption.cleanup().retained_fixture
    {
        return Err(rejected(
            "RES-03 T06 receipt bridge did not close execution, rollback, retry, and cleanup",
        ));
    }
    receipts.push(resumption.authoritative_receipt().clone());
    if receipts.len() != OPERATIONAL_ROWS {
        return Err(rejected(format!(
            "expected {OPERATIONAL_ROWS} authoritative operational receipts, found {}",
            receipts.len()
        )));
    }

    let mut entries = receipts
        .iter()
        .map(|receipt| operational_entry(&matrix, &programs, receipt))
        .collect::<Result<Vec<_>, _>>()?;
    validate_operational_closure(&entries)?;

    super::scenarios::validate_c05_overlay_contract()
        .map_err(|error| rejected(format!("C05 tier authority: {error}")))?;
    validate_c06_handoff_sources()?;

    for (case_id, evidence_link) in [
        (
            "COV-01",
            "meta:COV-01#matrix+program+runner+coverage+evidence-bidirectional",
        ),
        (
            "COV-02",
            "meta:COV-02#canonical-report+receipt-readback-links",
        ),
        (
            "COV-03",
            "meta:COV-03#comprehensive-overlay+mandatory-fast-authority",
        ),
        ("COV-04", "meta:COV-04#frozen-c06-inputs+no-premature-plan"),
    ] {
        entries.push(CoverageEntry {
            case_id: case_id.to_owned(),
            owner: "T07",
            family: "coverage",
            result: "success",
            evidence_class: EvidenceClass::DerivedMetaReceipt,
            evidence_link: evidence_link.to_owned(),
            receipt_closure: "derived-after-28-operational-receipts",
            readback_closure: "source-authority-closed",
            cleanup_closure: "zero-residue",
        });
    }

    validate_entries(&matrix, &programs, &entries)?;
    let rendered = render_report(&matrix, &entries, &order)?;
    let mut reordered = entries.clone();
    reordered.reverse();
    let reordered_render = render_report(&matrix, &reordered, &order)?;
    if reordered_render != rendered {
        return Err(rejected("reordered equal evidence changed report bytes"));
    }
    let semantic_mutations_rejected = prove_semantic_mutations_reject(&matrix, &programs, &entries);
    if !semantic_mutations_rejected {
        return Err(rejected(
            "one semantic coverage mutation received report credit",
        ));
    }
    let digest = super::sha256::digest_hex(rendered.as_bytes());
    let owner_counts = count_labels(entries.iter().map(|entry| entry.owner));
    let family_counts = count_labels(entries.iter().map(|entry| entry.family));
    Ok(C05CoverageReport {
        entries,
        rendered,
        digest,
        owner_counts,
        family_counts,
        byte_stable_under_reorder: true,
        semantic_mutations_rejected,
    })
}

fn validate_inventory_authority(
    matrix: &DependencyReplanningMatrix,
    programs: &DependencyReplanningPrograms,
) -> Result<(), C05CoverageError> {
    let matrix_ids = matrix
        .cases()
        .iter()
        .map(|case| case.id().as_str())
        .collect::<BTreeSet<_>>();
    let program_ids = programs
        .programs()
        .iter()
        .map(|program| program.case_id().as_str())
        .collect::<BTreeSet<_>>();
    let runner_ids = runner_case_ids_for_test()
        .into_iter()
        .map(str::to_owned)
        .collect::<BTreeSet<_>>();
    if matrix_ids.len() != TOTAL_ROWS || matrix_ids != program_ids || matrix_ids != runner_ids {
        return Err(rejected(format!(
            "matrix/program/runner asymmetry: matrix={} program={} runner={}",
            matrix_ids.len(),
            program_ids.len(),
            runner_ids.len()
        )));
    }
    Ok(())
}

fn operational_entry(
    matrix: &DependencyReplanningMatrix,
    programs: &DependencyReplanningPrograms,
    receipt: &AuthoritativeTestReceipt,
) -> Result<CoverageEntry, C05CoverageError> {
    let case = matrix
        .case(receipt.case_id())
        .ok_or_else(|| rejected(format!("unowned receipt case {:?}", receipt.case_id())))?;
    if case.family() == CaseFamily::Coverage {
        return Err(rejected(format!(
            "coverage row {} claimed an operational receipt",
            receipt.case_id()
        )));
    }
    let program = programs
        .program(receipt.case_id())
        .ok_or_else(|| rejected(format!("receipt {} has no program", receipt.case_id())))?;
    if receipt.program_id() != program.id()
        || receipt.program_id().as_str() != format!("p04-c05-t02-{}", receipt.case_id())
        || receipt.required_readback() != case.required_readback()
        || receipt.result().target != receipt.target()
        || receipt.cleanup().workspace != receipt.workspace()
        || receipt.execution_id().is_empty()
        || receipt.client().is_empty()
        || receipt.target().is_empty()
        || receipt.cleanup().owner.is_empty()
        || receipt.result().operations.is_empty()
        || receipt.result().operation_names.is_empty()
    {
        return Err(rejected(format!(
            "receipt/program/result/readback linkage failed for {}",
            receipt.case_id()
        )));
    }
    if receipt.pre_readback().owner.client != receipt.client()
        || receipt.post_readback().owner.client != receipt.client()
        || receipt.pre_readback().owner.workspace != receipt.workspace()
        || receipt.post_readback().owner.workspace != receipt.workspace()
        || receipt.pre_readback().owner.target != receipt.target()
        || receipt.post_readback().owner.target != receipt.target()
    {
        return Err(rejected(format!(
            "receipt {} is linked to the wrong public readback owner",
            receipt.case_id()
        )));
    }
    if receipt.cleanup().spawned_processes != 0 || receipt.cleanup().database_residue != 0 {
        return Err(rejected(format!(
            "receipt {} retained process/database residue",
            receipt.case_id()
        )));
    }
    let expected_result = result_token(case.expected_result());
    let actual_result = public_result_token(receipt.result().class);
    if expected_result != actual_result {
        return Err(rejected(format!(
            "receipt {} result mismatch: expected={expected_result} actual={actual_result}",
            receipt.case_id()
        )));
    }
    let no_effect = receipt.pre_readback() == receipt.post_readback();
    if !matches!(case.expected_result(), ExpectedResult::Success) && !no_effect {
        return Err(rejected(format!(
            "rejected/rollback row {} changed normalized public state",
            receipt.case_id()
        )));
    }
    let evidence_class = match (case.expected_result(), no_effect) {
        (ExpectedResult::Success, false) => EvidenceClass::ExecutedSuccessEffect,
        (ExpectedResult::Success, true) => EvidenceClass::ExecutedSuccessNoEffect,
        (ExpectedResult::RetryableBackendFailure, true) => EvidenceClass::ExecutedRollbackNoEffect,
        (_, true) => EvidenceClass::ExecutedRejectionNoEffect,
        (_, false) => {
            return Err(rejected(format!(
                "non-success row {} lacked exact no-effect proof",
                receipt.case_id()
            )));
        }
    };
    let readback_digest = super::sha256::digest_hex(case.required_readback().as_bytes());
    let evidence_link = format!(
        "receipt:{}#result={actual_result};effect={};readback={readback_digest};cleanup=zero",
        receipt.program_id().as_str(),
        if no_effect { "no-effect" } else { "effect" },
    );
    let (owner, family) = owner_and_family(case.family());
    Ok(CoverageEntry {
        case_id: receipt.case_id().to_owned(),
        owner,
        family,
        result: actual_result,
        evidence_class,
        evidence_link,
        receipt_closure: "committed",
        readback_closure: "normalized-and-repeated",
        cleanup_closure: "zero-residue",
    })
}

fn validate_operational_closure(entries: &[CoverageEntry]) -> Result<(), C05CoverageError> {
    let ids = entries
        .iter()
        .map(|entry| entry.case_id.as_str())
        .collect::<BTreeSet<_>>();
    if entries.len() != OPERATIONAL_ROWS || ids.len() != OPERATIONAL_ROWS {
        return Err(rejected(format!(
            "operational evidence is missing or duplicated: rows={} unique={}",
            entries.len(),
            ids.len()
        )));
    }
    if entries.iter().any(|entry| {
        entry.evidence_class == EvidenceClass::DerivedMetaReceipt
            || entry.receipt_closure != "committed"
            || entry.readback_closure != "normalized-and-repeated"
            || entry.cleanup_closure != "zero-residue"
    }) {
        return Err(rejected(
            "operational row received receipt-free coverage credit",
        ));
    }
    Ok(())
}

fn validate_entries(
    matrix: &DependencyReplanningMatrix,
    programs: &DependencyReplanningPrograms,
    entries: &[CoverageEntry],
) -> Result<(), C05CoverageError> {
    validate_inventory_authority(matrix, programs)?;
    if entries.len() != TOTAL_ROWS {
        return Err(rejected(format!(
            "coverage registry count drift: expected={TOTAL_ROWS} actual={}",
            entries.len()
        )));
    }
    let mut links = BTreeSet::new();
    let mut ids = BTreeSet::new();
    for entry in entries {
        if !ids.insert(entry.case_id.as_str()) {
            return Err(rejected(format!(
                "duplicate coverage row {}",
                entry.case_id
            )));
        }
        if !links.insert(entry.evidence_link.as_str()) {
            return Err(rejected(format!(
                "duplicate evidence link {:?}",
                entry.evidence_link
            )));
        }
        let case = matrix
            .case(&entry.case_id)
            .ok_or_else(|| rejected(format!("extra coverage row {}", entry.case_id)))?;
        let (owner, family) = owner_and_family(case.family());
        if entry.owner != owner
            || entry.family != family
            || entry.result != result_token(case.expected_result())
            || entry.cleanup_closure != "zero-residue"
        {
            return Err(rejected(format!(
                "coverage row {} disagrees with matrix owner/family/result/cleanup",
                entry.case_id
            )));
        }
        if case.family() == CaseFamily::Coverage {
            let expected_link = match entry.case_id.as_str() {
                "COV-01" => "meta:COV-01#matrix+program+runner+coverage+evidence-bidirectional",
                "COV-02" => "meta:COV-02#canonical-report+receipt-readback-links",
                "COV-03" => "meta:COV-03#comprehensive-overlay+mandatory-fast-authority",
                "COV-04" => "meta:COV-04#frozen-c06-inputs+no-premature-plan",
                _ => return Err(rejected(format!("unowned meta row {}", entry.case_id))),
            };
            if entry.evidence_class != EvidenceClass::DerivedMetaReceipt
                || entry.evidence_link != expected_link
                || entry.receipt_closure != "derived-after-28-operational-receipts"
                || entry.readback_closure != "source-authority-closed"
            {
                return Err(rejected(format!(
                    "meta row {} lacks its exact derived receipt",
                    entry.case_id
                )));
            }
        } else {
            let effect = match entry.evidence_class {
                EvidenceClass::ExecutedSuccessEffect => "effect",
                EvidenceClass::ExecutedSuccessNoEffect
                | EvidenceClass::ExecutedRejectionNoEffect
                | EvidenceClass::ExecutedRollbackNoEffect => "no-effect",
                EvidenceClass::DerivedMetaReceipt => "receipt-free",
            };
            let program = programs
                .program(&entry.case_id)
                .ok_or_else(|| rejected(format!("{} has no registered program", entry.case_id)))?;
            let expected_link = format!(
                "receipt:{}#result={};effect={effect};readback={};cleanup=zero",
                program.id().as_str(),
                result_token(case.expected_result()),
                super::sha256::digest_hex(case.required_readback().as_bytes()),
            );
            if entry.evidence_class == EvidenceClass::DerivedMetaReceipt
                || entry.evidence_link != expected_link
                || entry.evidence_link.contains("coordinator_submit")
                || entry.evidence_link.contains("admin_correct")
                || entry.receipt_closure != "committed"
                || entry.readback_closure != "normalized-and-repeated"
            {
                return Err(rejected(format!(
                    "operational row {} received receipt-free or wrong-link credit",
                    entry.case_id
                )));
            }
        }
    }
    let matrix_ids = matrix
        .cases()
        .iter()
        .map(|case| case.id().as_str())
        .collect::<BTreeSet<_>>();
    let entry_ids = ids.into_iter().map(str::to_owned).collect::<BTreeSet<_>>();
    if matrix_ids != entry_ids {
        return Err(rejected(
            "matrix and coverage row IDs are not bidirectionally equal",
        ));
    }
    let owners = count_labels(entries.iter().map(|entry| entry.owner));
    let families = count_labels(entries.iter().map(|entry| entry.family));
    if owners != BTreeMap::from([("T03", 10), ("T04", 14), ("T05", 3), ("T06", 1), ("T07", 4)])
        || families
            != BTreeMap::from([
                ("coverage", 4),
                ("invalid-topology", 14),
                ("replanning", 3),
                ("resumption", 1),
                ("topology", 10),
            ])
    {
        return Err(rejected(format!(
            "owner/family counts drifted: owners={owners:?} families={families:?}"
        )));
    }
    Ok(())
}

fn render_report(
    matrix: &DependencyReplanningMatrix,
    entries: &[CoverageEntry],
    order: &BTreeMap<String, usize>,
) -> Result<String, C05CoverageError> {
    if entries.len() != TOTAL_ROWS {
        return Err(rejected("report input does not contain exactly 32 rows"));
    }
    let mut sorted = entries.iter().collect::<Vec<_>>();
    sorted.sort_by_key(|entry| order.get(&entry.case_id).copied().unwrap_or(usize::MAX));
    if sorted
        .iter()
        .any(|entry| !order.contains_key(&entry.case_id))
    {
        return Err(rejected(
            "report input contains a case outside matrix order",
        ));
    }
    let result_counts = count_labels(sorted.iter().map(|entry| entry.result));
    let mut report = format!(
        "c05_dependency_topology_coverage=v1\nmatrix_sha256={P04_C05_T01_REVIEWED_MATRIX_SHA256}\nrows={TOTAL_ROWS}\noperational_receipts={OPERATIONAL_ROWS}\nmeta_receipts={META_ROWS}\nowner_counts=T03:10,T04:14,T05:3,T06:1,T07:4\nfamily_counts=topology:10,invalid-topology:14,replanning:3,resumption:1,coverage:4\nresult_counts={}\n",
        render_counts(&result_counts)
    );
    for entry in sorted {
        report.push_str(&format!(
            "case={}|owner={}|family={}|result={}|evidence_class={}|evidence_link={}|receipt={}|readback={}|cleanup={}\n",
            entry.case_id,
            entry.owner,
            entry.family,
            entry.result,
            entry.evidence_class.as_str(),
            entry.evidence_link,
            entry.receipt_closure,
            entry.readback_closure,
            entry.cleanup_closure,
        ));
    }
    let expected_ids = matrix
        .cases()
        .iter()
        .map(|case| case.id().as_str())
        .collect::<Vec<_>>();
    let rendered_ids = report
        .lines()
        .filter_map(|line| line.strip_prefix("case="))
        .filter_map(|line| line.split('|').next())
        .map(str::to_owned)
        .collect::<Vec<_>>();
    if rendered_ids != expected_ids {
        return Err(rejected(
            "report rows drifted from canonical matrix block order",
        ));
    }
    Ok(report)
}

fn prove_semantic_mutations_reject(
    matrix: &DependencyReplanningMatrix,
    programs: &DependencyReplanningPrograms,
    entries: &[CoverageEntry],
) -> bool {
    let mut duplicate = entries.to_vec();
    duplicate[1] = duplicate[0].clone();
    let mut missing = entries.to_vec();
    missing.pop();
    let mut extra = entries.to_vec();
    let mut extra_row = extra[0].clone();
    extra_row.case_id = "EXTRA-01".into();
    extra.push(extra_row);
    let mut wrong_link = entries.to_vec();
    wrong_link[0].evidence_link.push_str("-mutated");
    let mut wrong_result = entries.to_vec();
    wrong_result[0].result = "coordination_rejected";
    let mut receipt_free = entries.to_vec();
    receipt_free[0].evidence_class = EvidenceClass::DerivedMetaReceipt;
    [
        duplicate,
        missing,
        extra,
        wrong_link,
        wrong_result,
        receipt_free,
    ]
    .into_iter()
    .all(|mutation| validate_entries(matrix, programs, &mutation).is_err())
}

fn validate_c06_handoff_sources() -> Result<(), C05CoverageError> {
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
        if !combined.contains(required) {
            return Err(rejected(format!(
                "C05/C06 documentation omitted {required:?}"
            )));
        }
    }
    if !planning.contains("T07 implementation is the current")
        || !planning.contains("action.\nThe C06 handoff vocabulary")
        || planning.contains("T07 is complete")
        || planning.contains("C05 is complete")
    {
        return Err(rejected(
            "planning cursor no longer identifies T07 as current and C05 as in progress",
        ));
    }
    let cycle_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("plans/cycles");
    let premature_c06 = std::fs::read_dir(cycle_root)
        .map_err(|error| rejected(format!("read active cycle plans: {error}")))?
        .filter_map(Result::ok)
        .filter_map(|entry| entry.file_name().into_string().ok())
        .any(|name| name.starts_with("p04-server-owned-hierarchy-c06-"));
    if premature_c06 {
        return Err(rejected(
            "a detailed C06 cycle plan exists before C05 publication",
        ));
    }
    Ok(())
}

const fn owner_and_family(family: CaseFamily) -> (&'static str, &'static str) {
    match family {
        CaseFamily::Topology => ("T03", "topology"),
        CaseFamily::InvalidTopology => ("T04", "invalid-topology"),
        CaseFamily::Replanning => ("T05", "replanning"),
        CaseFamily::Resumption => ("T06", "resumption"),
        CaseFamily::Coverage => ("T07", "coverage"),
    }
}

const fn result_token(result: ExpectedResult) -> &'static str {
    match result {
        ExpectedResult::Success => "success",
        ExpectedResult::CoordinationRejected => "coordination_rejected",
        ExpectedResult::StaleGeneration => "stale_generation",
        ExpectedResult::AuthorizationDenied => "authorization_denied",
        ExpectedResult::RetryableBackendFailure => "retryable backend failure",
    }
}

const fn public_result_token(result: PublicResultClass) -> &'static str {
    match result {
        PublicResultClass::Success => "success",
        PublicResultClass::CoordinationRejected => "coordination_rejected",
        PublicResultClass::StaleGeneration { .. } => "stale_generation",
        PublicResultClass::AuthorizationDenied => "authorization_denied",
        PublicResultClass::RetryableBackendFailure => "retryable backend failure",
    }
}

fn count_labels<'a>(labels: impl IntoIterator<Item = &'a str>) -> BTreeMap<&'a str, usize> {
    let mut counts = BTreeMap::new();
    for label in labels {
        *counts.entry(label).or_insert(0) += 1;
    }
    counts
}

fn render_counts(counts: &BTreeMap<&str, usize>) -> String {
    counts
        .iter()
        .map(|(label, count)| format!("{label}:{count}"))
        .collect::<Vec<_>>()
        .join(",")
}

fn rejected(message: impl Into<String>) -> C05CoverageError {
    C05CoverageError(message.into())
}
