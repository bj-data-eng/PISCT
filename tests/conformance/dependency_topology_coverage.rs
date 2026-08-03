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
use derived_proofs::{Cov01Proof, Cov02Proof, Cov03Proof, Cov04Proof};

const MATRIX: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/plans/cycles/p04-server-owned-hierarchy-c05-topology-replanning-matrix.tsv"
));
const OPERATIONAL_ROWS: usize = 28;
const META_ROWS: usize = 4;
const TOTAL_ROWS: usize = OPERATIONAL_ROWS + META_ROWS;
const EXPECTED_REJECTED_MUTATION_PROBES: [&str; 19] = [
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
];
pub(super) const P04_C05_T07_FROZEN_REPORT_SHA256: &str =
    "sha256:41b23713aa90352e3179899a098c3ad40f668a475d58f14100be06aa980d92de";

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
struct ReceiptEvidenceProof {
    case_id: String,
    program_id: String,
    program_token_id: String,
    program_token_fixture: String,
    result_class: String,
    result_operations: Vec<String>,
    result_operation_names: Vec<String>,
    result_target: String,
    pre_readback: String,
    post_readback: String,
    required_readback: String,
    cleanup_owner: String,
    cleanup_workspace: String,
    cleanup_spawned_processes: usize,
    cleanup_database_residue: usize,
    evidence_link: String,
}

#[derive(Debug, Clone)]
struct OperationalCoverageAuthority {
    entries: Vec<CoverageEntry>,
    receipt_proofs: BTreeMap<String, ReceiptEvidenceProof>,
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
    meta_derivation_order: [&'static str; META_ROWS],
    rejected_mutation_classes: BTreeSet<&'static str>,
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

    pub(super) const fn meta_derivation_order(&self) -> [&'static str; META_ROWS] {
        self.meta_derivation_order
    }

    pub(super) const fn rejected_mutation_classes(&self) -> &BTreeSet<&'static str> {
        &self.rejected_mutation_classes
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

    let operational = OperationalCoverageAuthority::consume(&matrix, &programs, receipts)?;
    let cov01 = Cov01Proof::derive(&matrix, &programs, &operational)?;

    let cov03 = Cov03Proof::derive()?;
    let cov04 = Cov04Proof::derive()?;

    let mut entries = operational.entries.clone();
    entries.push(CoverageEntry::from_cov01(cov01));
    entries.push(CoverageEntry::from_cov03(cov03));
    entries.push(CoverageEntry::from_cov04(cov04));
    let cov02 = Cov02Proof::derive(&entries, &order)?;
    entries.push(CoverageEntry::from_cov02(cov02));

    validate_entries(&matrix, &programs, &entries, &operational.receipt_proofs)?;
    let rendered = render_report(&matrix, &entries, &order)?;
    let mut reordered = entries.clone();
    reordered.reverse();
    let reordered_render = render_report(&matrix, &reordered, &order)?;
    if reordered_render != rendered {
        return Err(rejected("reordered equal evidence changed report bytes"));
    }
    let digest = super::sha256::digest_hex(rendered.as_bytes());
    validate_rendered_report(&matrix, &entries, &order, &rendered, &digest)?;
    let rejected_mutation_classes = prove_semantic_mutations_reject(
        &matrix,
        &programs,
        &entries,
        &operational.receipt_proofs,
        &order,
        &rendered,
        &digest,
    )?;
    let owner_counts = count_labels(entries.iter().map(|entry| entry.owner));
    let family_counts = count_labels(entries.iter().map(|entry| entry.family));
    Ok(C05CoverageReport {
        entries,
        rendered,
        digest,
        owner_counts,
        family_counts,
        byte_stable_under_reorder: true,
        semantic_mutations_rejected: true,
        meta_derivation_order: ["COV-01", "COV-03", "COV-04", "COV-02"],
        rejected_mutation_classes,
    })
}

impl OperationalCoverageAuthority {
    fn consume(
        matrix: &DependencyReplanningMatrix,
        programs: &DependencyReplanningPrograms,
        receipts: Vec<AuthoritativeTestReceipt>,
    ) -> Result<Self, C05CoverageError> {
        let mut entries = Vec::with_capacity(OPERATIONAL_ROWS);
        let mut receipt_proofs = BTreeMap::new();
        for receipt in receipts {
            let (entry, proof) = operational_entry(matrix, programs, &receipt)?;
            if receipt_proofs
                .insert(entry.case_id.clone(), proof)
                .is_some()
            {
                return Err(rejected(format!(
                    "duplicate authoritative receipt for {}",
                    entry.case_id
                )));
            }
            entries.push(entry);
        }
        validate_operational_closure(&entries, &receipt_proofs)?;
        Ok(Self {
            entries,
            receipt_proofs,
        })
    }
}

impl CoverageEntry {
    fn derived(case_id: &'static str, evidence_link: String) -> Self {
        Self {
            case_id: case_id.to_owned(),
            owner: "T07",
            family: "coverage",
            result: "success",
            evidence_class: EvidenceClass::DerivedMetaReceipt,
            evidence_link,
            receipt_closure: "derived-after-28-operational-receipts",
            readback_closure: "source-authority-closed",
            cleanup_closure: "zero-residue",
        }
    }

    fn from_cov01(proof: Cov01Proof) -> Self {
        Self::derived("COV-01", proof.into_evidence_link())
    }

    fn from_cov02(proof: Cov02Proof) -> Self {
        Self::derived("COV-02", proof.into_evidence_link())
    }

    fn from_cov03(_: Cov03Proof) -> Self {
        Self::derived(
            "COV-03",
            "meta:COV-03#comprehensive-overlay+mandatory-fast-authority".to_owned(),
        )
    }

    fn from_cov04(_: Cov04Proof) -> Self {
        Self::derived(
            "COV-04",
            "meta:COV-04#frozen-c06-inputs+no-premature-plan".to_owned(),
        )
    }
}

fn cov01_authority_digest(entries: &[CoverageEntry]) -> String {
    let mut authority = entries
        .iter()
        .filter(|entry| entry.evidence_class != EvidenceClass::DerivedMetaReceipt)
        .collect::<Vec<_>>();
    authority.sort_by_key(|entry| entry.case_id.as_str());
    let material = authority
        .into_iter()
        .map(|entry| format!("{}={}", entry.case_id, entry.evidence_link))
        .collect::<Vec<_>>()
        .join("\n");
    super::sha256::digest_hex(material.as_bytes())
}

mod derived_proofs {
    use super::*;

    pub(super) struct Cov01Proof {
        authority_digest: String,
    }

    impl Cov01Proof {
        pub(super) fn derive(
            matrix: &DependencyReplanningMatrix,
            programs: &DependencyReplanningPrograms,
            operational: &OperationalCoverageAuthority,
        ) -> Result<Self, C05CoverageError> {
            validate_inventory_authority(matrix, programs)?;
            validate_operational_closure(&operational.entries, &operational.receipt_proofs)?;
            Ok(Self {
                authority_digest: cov01_authority_digest(&operational.entries),
            })
        }

        pub(super) fn into_evidence_link(self) -> String {
            format!("meta:COV-01#authority={}", self.authority_digest)
        }
    }

    pub(super) struct Cov02Proof {
        staged_report_digest: String,
    }

    impl Cov02Proof {
        pub(super) fn derive(
            completed_non_cov02_authority: &[CoverageEntry],
            order: &BTreeMap<String, usize>,
        ) -> Result<Self, C05CoverageError> {
            let staged = render_report_rows(completed_non_cov02_authority, order)?;
            let mut reordered = completed_non_cov02_authority.to_vec();
            reordered.reverse();
            if render_report_rows(&reordered, order)? != staged {
                return Err(rejected(
                    "reordered equal non-COV-02 authority changed report bytes",
                ));
            }
            Ok(Self {
                staged_report_digest: super::super::sha256::digest_hex(staged.as_bytes()),
            })
        }

        pub(super) fn into_evidence_link(self) -> String {
            format!("meta:COV-02#staged-report={}", self.staged_report_digest)
        }
    }

    pub(super) struct Cov03Proof {
        _validated: (),
    }

    impl Cov03Proof {
        pub(super) fn derive() -> Result<Self, C05CoverageError> {
            super::super::scenarios::validate_c05_overlay_contract()
                .map_err(|error| rejected(format!("C05 tier authority: {error}")))?;
            Ok(Self { _validated: () })
        }
    }

    pub(super) struct Cov04Proof {
        _validated: (),
    }

    impl Cov04Proof {
        pub(super) fn derive() -> Result<Self, C05CoverageError> {
            validate_c06_handoff_sources()?;
            Ok(Self { _validated: () })
        }
    }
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
) -> Result<(CoverageEntry, ReceiptEvidenceProof), C05CoverageError> {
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
    let proof = ReceiptEvidenceProof::from_receipt(receipt);
    let evidence_link = proof.evidence_link.clone();
    let (owner, family) = owner_and_family(case.family());
    Ok((
        CoverageEntry {
            case_id: receipt.case_id().to_owned(),
            owner,
            family,
            result: actual_result,
            evidence_class,
            evidence_link,
            receipt_closure: "committed",
            readback_closure: "normalized-and-repeated",
            cleanup_closure: "zero-residue",
        },
        proof,
    ))
}

impl ReceiptEvidenceProof {
    fn from_receipt(receipt: &AuthoritativeTestReceipt) -> Self {
        let mut proof = Self {
            case_id: receipt.case_id().to_owned(),
            program_id: receipt.program_id().as_str().to_owned(),
            program_token_id: receipt.program_token().id().as_str().to_owned(),
            program_token_fixture: receipt.program_token().fixture_identity().to_owned(),
            result_class: public_result_material(receipt.result().class),
            result_operations: receipt
                .result()
                .operations
                .iter()
                .map(|operation| operation.tool().to_owned())
                .collect(),
            result_operation_names: receipt.result().operation_names.clone(),
            result_target: stable_observed_text(receipt, &receipt.result().target),
            pre_readback: stable_readback_material(receipt, receipt.pre_readback()),
            post_readback: stable_readback_material(receipt, receipt.post_readback()),
            required_readback: receipt.required_readback().to_owned(),
            cleanup_owner: stable_observed_text(receipt, &receipt.cleanup().owner),
            cleanup_workspace: stable_observed_text(receipt, &receipt.cleanup().workspace),
            cleanup_spawned_processes: receipt.cleanup().spawned_processes,
            cleanup_database_residue: receipt.cleanup().database_residue,
            evidence_link: String::new(),
        };
        proof.evidence_link = proof.recomputed_link();
        proof
    }

    fn recomputed_link(&self) -> String {
        let material = format!(
            "receipt-semantic=v1\ncase={:?}\nprogram_id={:?}\nprogram_token_id={:?}\nprogram_token_fixture={:?}\nresult_class={:?}\nresult_operations={:?}\nresult_operation_names={:?}\nresult_target={:?}\npre_readback={:?}\npost_readback={:?}\nrequired_readback={:?}\ncleanup_owner={:?}\ncleanup_workspace={:?}\ncleanup_spawned_processes={}\ncleanup_database_residue={}\n",
            self.case_id,
            self.program_id,
            self.program_token_id,
            self.program_token_fixture,
            self.result_class,
            self.result_operations,
            self.result_operation_names,
            self.result_target,
            self.pre_readback,
            self.post_readback,
            self.required_readback,
            self.cleanup_owner,
            self.cleanup_workspace,
            self.cleanup_spawned_processes,
            self.cleanup_database_residue,
        );
        format!(
            "receipt-semantic:{}",
            super::sha256::digest_hex(material.as_bytes())
        )
    }
}

fn stable_readback_material(
    receipt: &AuthoritativeTestReceipt,
    readback: &impl std::fmt::Debug,
) -> String {
    stable_observed_text(receipt, &format!("{readback:?}"))
}

fn stable_observed_text(receipt: &AuthoritativeTestReceipt, observed: &str) -> String {
    let mut stable = observed.to_owned();
    for (volatile, marker) in [
        (receipt.workspace(), "<workspace>"),
        (receipt.client(), "<client>"),
        (receipt.target(), "<target>"),
        (receipt.cleanup().owner.as_str(), "<cleanup-owner>"),
        (receipt.cleanup().workspace.as_str(), "<cleanup-workspace>"),
    ] {
        if !volatile.is_empty() {
            stable = stable.replace(volatile, marker);
        }
    }
    let temporary_directory = std::env::temp_dir();
    let temporary_root = temporary_directory.to_string_lossy();
    if !temporary_root.is_empty() {
        stable = stable.replace(temporary_root.as_ref(), "<temporary-root>");
    }
    let stable = normalize_uuid_values(&stable);
    let stable = normalize_git_fixture_object_ids(&stable);
    let stable = normalize_labeled_digest(&stable, "context_digest: Some(\"");
    let stable = normalize_labeled_digest(&stable, "persisted_gate_digest: Some(\"");
    normalize_digest_section(&stable, "evidence_digests: {", "}, reconciliation:")
}

fn normalize_digest_section(value: &str, start_label: &str, end_label: &str) -> String {
    let Some(start) = value.find(start_label) else {
        return value.to_owned();
    };
    let section_start = start + start_label.len();
    let Some(relative_end) = value[section_start..].find(end_label) else {
        return value.to_owned();
    };
    let section_end = section_start + relative_end;
    let mut normalized = value.to_owned();
    let section = normalize_all_sha256_values(&value[section_start..section_end]);
    normalized.replace_range(section_start..section_end, &section);
    normalized
}

fn normalize_all_sha256_values(value: &str) -> String {
    let mut normalized = value.to_owned();
    let mut cursor = 0;
    while let Some(relative_start) = normalized[cursor..].find("sha256:") {
        let start = cursor + relative_start;
        let end = start + 71;
        if end > normalized.len()
            || !normalized[start + 7..end]
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
        {
            cursor = start + 7;
            continue;
        }
        normalized.replace_range(start..end, "<volatile-git-evidence-digest>");
        cursor = start + "<volatile-git-evidence-digest>".len();
    }
    normalized
}

fn normalize_git_fixture_object_ids(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut normalized = String::with_capacity(value.len());
    let mut cursor = 0;
    while cursor < bytes.len() {
        let end = cursor.saturating_add(40);
        let bounded = (cursor == 0 || !bytes[cursor - 1].is_ascii_hexdigit())
            && (end == bytes.len() || !bytes.get(end).is_some_and(u8::is_ascii_hexdigit));
        if end <= bytes.len()
            && bounded
            && bytes[cursor..end]
                .iter()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
        {
            normalized.push_str("<fixture-git-object>");
            cursor = end;
        } else {
            let character = value[cursor..]
                .chars()
                .next()
                .expect("cursor remains on a UTF-8 boundary");
            normalized.push(character);
            cursor += character.len_utf8();
        }
    }
    normalized
}

fn normalize_labeled_digest(value: &str, label: &str) -> String {
    let prefix = format!("{label}sha256:");
    let mut normalized = value.to_owned();
    while let Some(start) = normalized.find(&prefix) {
        let digest_start = start + label.len();
        let digest_end = digest_start + 71;
        if digest_end > normalized.len()
            || !normalized[digest_start + 7..digest_end]
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
        {
            break;
        }
        normalized.replace_range(digest_start..digest_end, "<volatile-context-digest>");
    }
    normalized
}

fn normalize_uuid_values(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut normalized = String::with_capacity(value.len());
    let mut cursor = 0;
    while cursor < bytes.len() {
        let end = cursor.saturating_add(36);
        if end <= bytes.len() && is_uuid_text(&bytes[cursor..end]) {
            normalized.push_str("<uuid>");
            cursor = end;
        } else {
            let character = value[cursor..]
                .chars()
                .next()
                .expect("cursor remains on a UTF-8 boundary");
            normalized.push(character);
            cursor += character.len_utf8();
        }
    }
    normalized
}

fn is_uuid_text(candidate: &[u8]) -> bool {
    candidate.len() == 36
        && candidate
            .iter()
            .enumerate()
            .all(|(index, byte)| match index {
                8 | 13 | 18 | 23 => *byte == b'-',
                _ => byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase(),
            })
}

fn public_result_material(result: PublicResultClass) -> String {
    match result {
        PublicResultClass::Success => "success".to_owned(),
        PublicResultClass::CoordinationRejected => "coordination_rejected".to_owned(),
        PublicResultClass::StaleGeneration { expected, observed } => {
            format!("stale_generation(expected={expected},observed={observed})")
        }
        PublicResultClass::AuthorizationDenied => "authorization_denied".to_owned(),
        PublicResultClass::RetryableBackendFailure => "retryable_backend_failure".to_owned(),
    }
}

fn validate_operational_closure(
    entries: &[CoverageEntry],
    receipt_proofs: &BTreeMap<String, ReceiptEvidenceProof>,
) -> Result<(), C05CoverageError> {
    let ids = entries
        .iter()
        .map(|entry| entry.case_id.as_str())
        .collect::<BTreeSet<_>>();
    if entries.len() != OPERATIONAL_ROWS
        || ids.len() != OPERATIONAL_ROWS
        || receipt_proofs.len() != OPERATIONAL_ROWS
        || ids
            != receipt_proofs
                .keys()
                .map(String::as_str)
                .collect::<BTreeSet<_>>()
    {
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
    for entry in entries {
        let proof = receipt_proofs.get(&entry.case_id).ok_or_else(|| {
            rejected(format!("{} lacks an executed receipt proof", entry.case_id))
        })?;
        if proof.case_id != entry.case_id
            || proof.program_id != proof.program_token_id
            || proof.evidence_link != proof.recomputed_link()
            || entry.evidence_link != proof.evidence_link
        {
            return Err(rejected(format!(
                "operational row {} is not bound to its actual receipt semantics",
                entry.case_id
            )));
        }
    }
    Ok(())
}

fn validate_entries(
    matrix: &DependencyReplanningMatrix,
    programs: &DependencyReplanningPrograms,
    entries: &[CoverageEntry],
    receipt_proofs: &BTreeMap<String, ReceiptEvidenceProof>,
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
                "COV-01" => format!("meta:COV-01#authority={}", cov01_authority_digest(entries)),
                "COV-02" => {
                    let non_cov02 = entries
                        .iter()
                        .filter(|candidate| candidate.case_id != "COV-02")
                        .cloned()
                        .collect::<Vec<_>>();
                    let order = matrix
                        .cases()
                        .iter()
                        .enumerate()
                        .map(|(index, case)| (case.id().as_str(), index))
                        .collect::<BTreeMap<_, _>>();
                    format!(
                        "meta:COV-02#staged-report={}",
                        super::sha256::digest_hex(
                            render_report_rows(&non_cov02, &order)?.as_bytes()
                        )
                    )
                }
                "COV-03" => "meta:COV-03#comprehensive-overlay+mandatory-fast-authority".to_owned(),
                "COV-04" => "meta:COV-04#frozen-c06-inputs+no-premature-plan".to_owned(),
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
            let proof = receipt_proofs.get(&entry.case_id).ok_or_else(|| {
                rejected(format!("{} lacks an executed receipt proof", entry.case_id))
            })?;
            if entry.evidence_class == EvidenceClass::DerivedMetaReceipt
                || proof.program_id
                    != programs
                        .program(&entry.case_id)
                        .ok_or_else(|| {
                            rejected(format!("{} has no registered program", entry.case_id))
                        })?
                        .id()
                        .as_str()
                || proof.required_readback != case.required_readback()
                || proof.evidence_link != proof.recomputed_link()
                || entry.evidence_link != proof.evidence_link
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
    validate_operational_closure(
        &entries
            .iter()
            .filter(|entry| entry.evidence_class != EvidenceClass::DerivedMetaReceipt)
            .cloned()
            .collect::<Vec<_>>(),
        receipt_proofs,
    )?;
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
    let result_counts = count_labels(entries.iter().map(|entry| entry.result));
    let mut report = format!(
        "c05_dependency_topology_coverage=v1\nmatrix_sha256={P04_C05_T01_REVIEWED_MATRIX_SHA256}\nrows={TOTAL_ROWS}\noperational_receipts={OPERATIONAL_ROWS}\nmeta_receipts={META_ROWS}\nowner_counts=T03:10,T04:14,T05:3,T06:1,T07:4\nfamily_counts=topology:10,invalid-topology:14,replanning:3,resumption:1,coverage:4\nresult_counts={}\n",
        render_counts(&result_counts)
    );
    report.push_str(&render_report_rows(entries, order)?);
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

fn render_report_rows(
    entries: &[CoverageEntry],
    order: &BTreeMap<String, usize>,
) -> Result<String, C05CoverageError> {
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
    let mut report = String::new();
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
    Ok(report)
}

fn prove_semantic_mutations_reject(
    matrix: &DependencyReplanningMatrix,
    programs: &DependencyReplanningPrograms,
    entries: &[CoverageEntry],
    receipt_proofs: &BTreeMap<String, ReceiptEvidenceProof>,
    order: &BTreeMap<String, usize>,
    rendered: &str,
    digest: &str,
) -> Result<BTreeSet<&'static str>, C05CoverageError> {
    let mut rejected_classes = BTreeSet::new();
    let mut require_entry_rejection =
        |name: &'static str,
         mutation: Vec<CoverageEntry>,
         proofs: &BTreeMap<String, ReceiptEvidenceProof>| {
            if validate_entries(matrix, programs, &mutation, proofs).is_err() {
                register_rejected_mutation_probe(&mut rejected_classes, name)
            } else {
                Err(rejected(format!(
                    "semantic mutation {name} received coverage credit"
                )))
            }
        };

    let mut duplicate = entries.to_vec();
    duplicate[1] = duplicate[0].clone();
    require_entry_rejection("duplicate", duplicate, receipt_proofs)?;

    let mut missing = entries.to_vec();
    missing.pop();
    require_entry_rejection("missing", missing, receipt_proofs)?;

    let mut extra = entries.to_vec();
    let mut extra_row = extra[0].clone();
    extra_row.case_id = "EXTRA-01".into();
    extra.push(extra_row);
    require_entry_rejection("extra", extra, receipt_proofs)?;

    let mut unowned = entries.to_vec();
    unowned[0].case_id = "UNOWNED-01".into();
    require_entry_rejection("unowned", unowned, receipt_proofs)?;

    let mut wrong_link = entries.to_vec();
    wrong_link[0].evidence_link.push_str("-mutated");
    require_entry_rejection("wrong-evidence-link", wrong_link, receipt_proofs)?;

    let mut wrong_result = entries.to_vec();
    wrong_result[0].result = "coordination_rejected";
    require_entry_rejection(
        "coverage-entry-result-mutation",
        wrong_result,
        receipt_proofs,
    )?;

    let mut wrong_owner = entries.to_vec();
    wrong_owner[0].owner = "T07";
    require_entry_rejection("owner-mutation", wrong_owner, receipt_proofs)?;

    let mut wrong_family = entries.to_vec();
    wrong_family[0].family = "coverage";
    require_entry_rejection("family-mutation", wrong_family, receipt_proofs)?;

    let mut unexecuted = receipt_proofs.clone();
    unexecuted.remove(&entries[0].case_id);
    require_entry_rejection("unexecuted-receipt-free", entries.to_vec(), &unexecuted)?;

    for (name, mutate) in [
        (
            "observed-pre-readback-mutation",
            |proof: &mut ReceiptEvidenceProof| proof.pre_readback.push_str("-mutated"),
        ),
        (
            "observed-post-readback-mutation",
            |proof: &mut ReceiptEvidenceProof| proof.post_readback.push_str("-mutated"),
        ),
        (
            "required-readback-binding-mutation",
            |proof: &mut ReceiptEvidenceProof| proof.required_readback.push_str("-mutated"),
        ),
        ("cleanup-mutation", |proof: &mut ReceiptEvidenceProof| {
            proof.cleanup_database_residue += 1
        }),
        (
            "receipt-proof-result-class-mutation",
            |proof: &mut ReceiptEvidenceProof| proof.result_class.push_str("-mutated"),
        ),
    ] as [(&str, fn(&mut ReceiptEvidenceProof)); 5]
    {
        let mut proofs = receipt_proofs.clone();
        let proof = proofs
            .get_mut(&entries[0].case_id)
            .expect("reviewed operational proof");
        mutate(proof);
        require_entry_rejection(name, entries.to_vec(), &proofs)?;
    }

    let mut submission_credit = entries.to_vec();
    submission_credit[0]
        .evidence_link
        .push_str(";coordinator_submit;admin_correct");
    require_entry_rejection(
        "coordinator-submit-admin-correct-credit",
        submission_credit,
        receipt_proofs,
    )?;

    let stale_matrix = rendered.replacen(
        P04_C05_T01_REVIEWED_MATRIX_SHA256,
        "sha256:ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff",
        1,
    );
    require_report_rejection(
        "stale-matrix-digest",
        matrix,
        entries,
        order,
        &stale_matrix,
        &super::sha256::digest_hex(stale_matrix.as_bytes()),
        &mut rejected_classes,
    )?;
    require_report_rejection(
        "stale-report-digest",
        matrix,
        entries,
        order,
        rendered,
        "sha256:ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff",
        &mut rejected_classes,
    )?;
    let count_mutation = rendered.replacen("rows=32", "rows=31", 1);
    require_report_rejection(
        "count-header-mutation",
        matrix,
        entries,
        order,
        &count_mutation,
        &super::sha256::digest_hex(count_mutation.as_bytes()),
        &mut rejected_classes,
    )?;
    let mut lines = rendered.lines().map(str::to_owned).collect::<Vec<_>>();
    let first_row = lines
        .iter()
        .position(|line| line.starts_with("case="))
        .expect("reviewed report row");
    lines.swap(first_row, first_row + 1);
    let reordered_report = format!("{}\n", lines.join("\n"));
    require_report_rejection(
        "report-line-order-mutation",
        matrix,
        entries,
        order,
        &reordered_report,
        &super::sha256::digest_hex(reordered_report.as_bytes()),
        &mut rejected_classes,
    )?;

    if digest != P04_C05_T07_FROZEN_REPORT_SHA256 {
        return Err(rejected(format!(
            "frozen report digest drift: expected={P04_C05_T07_FROZEN_REPORT_SHA256} actual={digest}"
        )));
    }
    let expected = BTreeSet::from(EXPECTED_REJECTED_MUTATION_PROBES);
    if rejected_classes != expected {
        return Err(rejected(format!(
            "semantic mutation probe inventory drift: expected={expected:?} actual={rejected_classes:?}"
        )));
    }
    Ok(rejected_classes)
}

pub(super) fn register_rejected_mutation_probe(
    rejected_classes: &mut BTreeSet<&'static str>,
    name: &'static str,
) -> Result<(), C05CoverageError> {
    if !rejected_classes.insert(name) {
        return Err(rejected(format!(
            "duplicate semantic mutation probe name {name:?}"
        )));
    }
    Ok(())
}

fn require_report_rejection(
    name: &'static str,
    matrix: &DependencyReplanningMatrix,
    entries: &[CoverageEntry],
    order: &BTreeMap<String, usize>,
    rendered: &str,
    digest: &str,
    rejected_classes: &mut BTreeSet<&'static str>,
) -> Result<(), C05CoverageError> {
    if validate_rendered_report(matrix, entries, order, rendered, digest).is_err() {
        register_rejected_mutation_probe(rejected_classes, name)
    } else {
        Err(rejected(format!(
            "semantic mutation {name} received report credit"
        )))
    }
}

fn validate_rendered_report(
    matrix: &DependencyReplanningMatrix,
    entries: &[CoverageEntry],
    order: &BTreeMap<String, usize>,
    rendered: &str,
    digest: &str,
) -> Result<(), C05CoverageError> {
    let expected = render_report(matrix, entries, order)?;
    let actual_digest = super::sha256::digest_hex(rendered.as_bytes());
    if rendered != expected || digest != actual_digest || digest != P04_C05_T07_FROZEN_REPORT_SHA256
    {
        return Err(rejected(format!(
            "canonical report or digest drift: expected_digest={P04_C05_T07_FROZEN_REPORT_SHA256} actual_digest={actual_digest} supplied_digest={digest}"
        )));
    }
    Ok(())
}

fn validate_c06_handoff_sources() -> Result<(), C05CoverageError> {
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
            if !document.contains(required) {
                return Err(rejected(format!("{name} omitted {required:?}")));
            }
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
