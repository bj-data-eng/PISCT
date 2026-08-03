use std::collections::{BTreeMap, BTreeSet};

use super::{
    dependency_replanning_matrix::{
        CaseFamily, DependencyReplanningMatrix, ExpectedResult, P04_C05_T01_REVIEWED_MATRIX_SHA256,
    },
    dependency_replanning_program::{
        DependencyReplanningPrograms, ReviewLifecycleState, TaskLifecycleState,
    },
    dependency_replanning_receipt::{
        AuthoritativeTestReceipt, FixtureAssignmentField, FixtureAssignmentOwner,
        FixtureReadbackPhase, FixtureRuntimeProvenance, FixtureVolatileSlot, NormalizedActionState,
        NormalizedAssignmentState, NormalizedPublicReadback, NormalizedPublicState,
        NormalizedStage, PublicResultClass,
    },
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
    "sha256:ded8a7e98216edb7941de6bf2000e628ad1340ea7b6b44008a83f0ff73018ba9";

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
    meta_proof: Option<MetaCoverageProof>,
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
    pre_readback: NormalizedPublicReadback,
    post_readback: NormalizedPublicReadback,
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
    raw_git_evidence_mutation_rejected: bool,
    raw_digest_mutation_rejected: bool,
    pre_receipt_git_evidence_mutation_rejected: bool,
    pre_receipt_digest_mutation_rejected: bool,
    fixture_provenance_mismatches_rejected: bool,
    raw_meta_reconstruction_rejected: bool,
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

    pub(super) const fn non_fixture_evidence_mutations_rejected(&self) -> bool {
        self.raw_git_evidence_mutation_rejected && self.raw_digest_mutation_rejected
    }

    pub(super) const fn raw_git_evidence_mutation_rejected(&self) -> bool {
        self.raw_git_evidence_mutation_rejected
    }

    pub(super) const fn raw_digest_mutation_rejected(&self) -> bool {
        self.raw_digest_mutation_rejected
    }

    pub(super) const fn pre_receipt_git_evidence_mutation_rejected(&self) -> bool {
        self.pre_receipt_git_evidence_mutation_rejected
    }

    pub(super) const fn pre_receipt_digest_mutation_rejected(&self) -> bool {
        self.pre_receipt_digest_mutation_rejected
    }

    pub(super) const fn fixture_provenance_mismatches_rejected(&self) -> bool {
        self.fixture_provenance_mismatches_rejected
    }

    pub(super) const fn raw_meta_reconstruction_rejected(&self) -> bool {
        self.raw_meta_reconstruction_rejected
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

    let raw_receipt_probe = receipts
        .first()
        .cloned()
        .ok_or_else(|| rejected("reviewed coverage omitted raw operational evidence"))?;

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
    prove_non_fixture_evidence_mutations_reject(
        &matrix,
        &programs,
        &entries,
        &operational.receipt_proofs,
        &raw_receipt_probe,
    )?;
    prove_fixture_provenance_mismatches_reject(&programs, &raw_receipt_probe)?;
    prove_raw_meta_reconstruction_rejects(
        &matrix,
        &programs,
        &entries,
        &operational.receipt_proofs,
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
        raw_git_evidence_mutation_rejected: true,
        raw_digest_mutation_rejected: true,
        pre_receipt_git_evidence_mutation_rejected: true,
        pre_receipt_digest_mutation_rejected: true,
        fixture_provenance_mismatches_rejected: true,
        raw_meta_reconstruction_rejected: true,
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
    fn from_cov01(proof: Cov01Proof) -> Self {
        let evidence_link = proof.evidence_link();
        Self {
            case_id: "COV-01".to_owned(),
            owner: "T07",
            family: "coverage",
            result: "success",
            evidence_class: EvidenceClass::DerivedMetaReceipt,
            evidence_link,
            receipt_closure: "derived-after-28-operational-receipts",
            readback_closure: "source-authority-closed",
            cleanup_closure: "zero-residue",
            meta_proof: Some(MetaCoverageProof::Cov01(proof)),
        }
    }

    fn from_cov02(proof: Cov02Proof) -> Self {
        let evidence_link = proof.evidence_link();
        Self {
            case_id: "COV-02".to_owned(),
            owner: "T07",
            family: "coverage",
            result: "success",
            evidence_class: EvidenceClass::DerivedMetaReceipt,
            evidence_link,
            receipt_closure: "derived-after-28-operational-receipts",
            readback_closure: "source-authority-closed",
            cleanup_closure: "zero-residue",
            meta_proof: Some(MetaCoverageProof::Cov02(proof)),
        }
    }

    fn from_cov03(proof: Cov03Proof) -> Self {
        let evidence_link = proof.evidence_link();
        Self {
            case_id: "COV-03".to_owned(),
            owner: "T07",
            family: "coverage",
            result: "success",
            evidence_class: EvidenceClass::DerivedMetaReceipt,
            evidence_link,
            receipt_closure: "derived-after-28-operational-receipts",
            readback_closure: "source-authority-closed",
            cleanup_closure: "zero-residue",
            meta_proof: Some(MetaCoverageProof::Cov03(proof)),
        }
    }

    fn from_cov04(proof: Cov04Proof) -> Self {
        let evidence_link = proof.evidence_link();
        Self {
            case_id: "COV-04".to_owned(),
            owner: "T07",
            family: "coverage",
            result: "success",
            evidence_class: EvidenceClass::DerivedMetaReceipt,
            evidence_link,
            receipt_closure: "derived-after-28-operational-receipts",
            readback_closure: "source-authority-closed",
            cleanup_closure: "zero-residue",
            meta_proof: Some(MetaCoverageProof::Cov04(proof)),
        }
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

#[derive(Debug, Clone, PartialEq, Eq)]
enum MetaCoverageProof {
    Cov01(Cov01Proof),
    Cov02(Cov02Proof),
    Cov03(Cov03Proof),
    Cov04(Cov04Proof),
}

mod derived_proofs {
    use super::*;

    #[derive(Debug, Clone, PartialEq, Eq)]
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

        pub(super) fn evidence_link(&self) -> String {
            format!("meta:COV-01#authority={}", self.authority_digest)
        }

        pub(super) fn binds_authority_digest(&self, digest: &str) -> bool {
            self.authority_digest == digest
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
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

        pub(super) fn evidence_link(&self) -> String {
            format!("meta:COV-02#staged-report={}", self.staged_report_digest)
        }

        pub(super) fn binds_staged_report_digest(&self, digest: &str) -> bool {
            self.staged_report_digest == digest
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(super) struct Cov03Proof {
        tier_authority: &'static str,
    }

    impl Cov03Proof {
        pub(super) fn derive() -> Result<Self, C05CoverageError> {
            super::super::scenarios::validate_c05_overlay_contract()
                .map_err(|error| rejected(format!("C05 tier authority: {error}")))?;
            Ok(Self {
                tier_authority: "comprehensive-overlay+mandatory-fast-authority",
            })
        }

        pub(super) fn evidence_link(&self) -> String {
            format!("meta:COV-03#{}", self.tier_authority)
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(super) struct Cov04Proof {
        handoff_authority: &'static str,
    }

    impl Cov04Proof {
        pub(super) fn derive() -> Result<Self, C05CoverageError> {
            validate_c06_handoff_sources()?;
            Ok(Self {
                handoff_authority: "frozen-c06-inputs+no-premature-plan",
            })
        }

        pub(super) fn evidence_link(&self) -> String {
            format!("meta:COV-04#{}", self.handoff_authority)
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
        || receipt.fixture_provenance().fixture_identity().program_id() != receipt.program_id()
        || receipt
            .fixture_provenance()
            .fixture_identity()
            .fixture_definition()
            != receipt.program_token().fixture_definition()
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
            meta_proof: None,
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
            program_token_fixture: receipt
                .program_token()
                .fixture_definition()
                .as_str()
                .to_owned(),
            result_class: public_result_material(receipt.result().class),
            result_operations: receipt
                .result()
                .operations
                .iter()
                .map(|operation| operation.tool().to_owned())
                .collect(),
            result_operation_names: receipt.result().operation_names.clone(),
            result_target: canonical_fixture_value(
                receipt.fixture_provenance(),
                FixtureVolatileSlot::ResultTarget,
                &receipt.result().target,
                "<fixture-target>",
            ),
            pre_readback: canonical_fixture_readback(
                receipt.pre_readback(),
                FixtureReadbackPhase::Pre,
                receipt.fixture_provenance(),
            ),
            post_readback: canonical_fixture_readback(
                receipt.post_readback(),
                FixtureReadbackPhase::Post,
                receipt.fixture_provenance(),
            ),
            required_readback: receipt.required_readback().to_owned(),
            cleanup_owner: canonical_fixture_value(
                receipt.fixture_provenance(),
                FixtureVolatileSlot::CleanupOwner,
                &receipt.cleanup().owner,
                "<fixture-cleanup-owner>",
            ),
            cleanup_workspace: canonical_fixture_value(
                receipt.fixture_provenance(),
                FixtureVolatileSlot::CleanupWorkspace,
                &receipt.cleanup().workspace,
                "<fixture-workspace>",
            ),
            cleanup_spawned_processes: receipt.cleanup().spawned_processes,
            cleanup_database_residue: receipt.cleanup().database_residue,
            evidence_link: String::new(),
        };
        proof.evidence_link = proof.recomputed_link();
        proof
    }

    fn recomputed_link(&self) -> String {
        let material = serde_json::to_vec(&serde_json::json!({
            "receipt_semantic": "v2",
            "case": self.case_id,
            "program_id": self.program_id,
            "program_token_id": self.program_token_id,
            "program_token_fixture": self.program_token_fixture,
            "result_class": self.result_class,
            "result_operations": self.result_operations,
            "result_operation_names": self.result_operation_names,
            "result_target": self.result_target,
            "pre_readback": canonical_readback_value(&self.pre_readback),
            "post_readback": canonical_readback_value(&self.post_readback),
            "required_readback": self.required_readback,
            "cleanup_owner": self.cleanup_owner,
            "cleanup_workspace": self.cleanup_workspace,
            "cleanup_spawned_processes": self.cleanup_spawned_processes,
            "cleanup_database_residue": self.cleanup_database_residue,
        }))
        .expect("canonical receipt material contains no fallible JSON values");
        format!("receipt-semantic:{}", super::sha256::digest_hex(&material))
    }
}

fn canonical_fixture_value(
    boundary: &FixtureRuntimeProvenance,
    slot: FixtureVolatileSlot,
    value: &str,
    canonical: &str,
) -> String {
    if boundary.proves(&slot, value) {
        canonical.to_owned()
    } else {
        value.to_owned()
    }
}

fn canonical_fixture_readback(
    readback: &NormalizedPublicReadback,
    phase: FixtureReadbackPhase,
    boundary: &FixtureRuntimeProvenance,
) -> NormalizedPublicReadback {
    let mut canonical = readback.clone();
    canonical.owner.client = canonical_fixture_value(
        boundary,
        FixtureVolatileSlot::OwnerClient(phase),
        &canonical.owner.client,
        "<fixture-client>",
    );
    canonical.owner.workspace = canonical_fixture_value(
        boundary,
        FixtureVolatileSlot::OwnerWorkspace(phase),
        &canonical.owner.workspace,
        "<fixture-workspace>",
    );
    canonical.owner.target = canonical_fixture_value(
        boundary,
        FixtureVolatileSlot::OwnerTarget(phase),
        &canonical.owner.target,
        "<fixture-target>",
    );
    canonical.state.workspace = canonical_fixture_value(
        boundary,
        FixtureVolatileSlot::StateWorkspace(phase),
        &canonical.state.workspace,
        "<fixture-workspace>",
    );
    canonical.state.target = canonical_fixture_value(
        boundary,
        FixtureVolatileSlot::StateTarget(phase),
        &canonical.state.target,
        "<fixture-target>",
    );
    canonical.state.git_evidence.repository_head = canonical_fixture_value(
        boundary,
        FixtureVolatileSlot::GitRepositoryHead(phase),
        &canonical.state.git_evidence.repository_head,
        "<fixture-repository-head>",
    );
    canonical.state.git_evidence.status_digest = canonical_fixture_value(
        boundary,
        FixtureVolatileSlot::GitStatusDigest(phase),
        &canonical.state.git_evidence.status_digest,
        "<fixture-git-status-digest>",
    );
    for (index, commit) in canonical.state.git_evidence.commits.iter_mut().enumerate() {
        *commit = canonical_fixture_value(
            boundary,
            FixtureVolatileSlot::GitCommit(phase, index),
            commit,
            &format!("<fixture-git-commit-{index}>"),
        );
    }
    for (index, span) in canonical.state.git_evidence.spans.iter_mut().enumerate() {
        *span = canonical_fixture_value(
            boundary,
            FixtureVolatileSlot::GitSpan(phase, index),
            span,
            &format!("<fixture-git-span-{index}>"),
        );
    }
    for (task, assignment) in &mut canonical.state.assignments {
        canonicalize_fixture_assignment(
            assignment,
            phase,
            FixtureAssignmentOwner::Task(*task),
            &format!("task-{}", task.task_number()),
            boundary,
        );
    }
    canonical.state.planning.accepted_snapshot_id =
        canonical.state.planning.accepted_snapshot_id.map(|value| {
            canonical_fixture_value(
                boundary,
                FixtureVolatileSlot::AcceptedSnapshotId(phase),
                &value,
                "<fixture-accepted-snapshot-id>",
            )
        });
    canonical.state.planning.candidate_snapshot_id =
        canonical.state.planning.candidate_snapshot_id.map(|value| {
            canonical_fixture_value(
                boundary,
                FixtureVolatileSlot::CandidateSnapshotId(phase),
                &value,
                "<fixture-candidate-snapshot-id>",
            )
        });
    if let Some(assignment) = &mut canonical.state.planning.author_assignment {
        canonicalize_fixture_assignment(
            assignment,
            phase,
            FixtureAssignmentOwner::PlanningAuthor,
            "planning-author",
            boundary,
        );
    }
    if let Some(assignment) = &mut canonical.state.planning.review_assignment {
        canonicalize_fixture_assignment(
            assignment,
            phase,
            FixtureAssignmentOwner::PlanningReview,
            "planning-review",
            boundary,
        );
    }
    for (task, digest) in &mut canonical.state.evidence_digests {
        *digest = canonical_fixture_value(
            boundary,
            FixtureVolatileSlot::EvidenceDigest(phase, *task),
            digest,
            &format!("<fixture-task-{}-evidence-digest>", task.task_number()),
        );
    }
    canonical
}

fn canonicalize_fixture_assignment(
    assignment: &mut NormalizedAssignmentState,
    phase: FixtureReadbackPhase,
    owner: FixtureAssignmentOwner,
    role: &str,
    boundary: &FixtureRuntimeProvenance,
) {
    assignment.assignment = assignment.assignment.take().map(|value| {
        canonical_fixture_value(
            boundary,
            FixtureVolatileSlot::Assignment(phase, owner, FixtureAssignmentField::Assignment),
            &value,
            &format!("<fixture-{role}-assignment>"),
        )
    });
    assignment.context_key = canonical_fixture_value(
        boundary,
        FixtureVolatileSlot::Assignment(phase, owner, FixtureAssignmentField::ContextKey),
        &assignment.context_key,
        &format!("<fixture-{role}-context-key>"),
    );
    assignment.context_digest = assignment.context_digest.take().map(|value| {
        canonical_fixture_value(
            boundary,
            FixtureVolatileSlot::Assignment(phase, owner, FixtureAssignmentField::ContextDigest),
            &value,
            &format!("<fixture-{role}-context-digest>"),
        )
    });
    assignment.reservation_owner = assignment.reservation_owner.take().map(|value| {
        canonical_fixture_value(
            boundary,
            FixtureVolatileSlot::Assignment(phase, owner, FixtureAssignmentField::ReservationOwner),
            &value,
            &format!("<fixture-{role}-reservation-owner>"),
        )
    });
    assignment.persisted_gate_digest = assignment.persisted_gate_digest.take().map(|value| {
        canonical_fixture_value(
            boundary,
            FixtureVolatileSlot::Assignment(
                phase,
                owner,
                FixtureAssignmentField::PersistedGateDigest,
            ),
            &value,
            &format!("<fixture-{role}-persisted-gate-digest>"),
        )
    });
}

fn canonical_readback_value(readback: &NormalizedPublicReadback) -> serde_json::Value {
    let state = &readback.state;
    let task_ref = |task: super::dependency_replanning_matrix::TaskIdentity| {
        serde_json::json!({
            "number": task.task_number(),
            "path": state.task_paths.get(&task),
        })
    };
    let task_paths = state
        .task_paths
        .iter()
        .map(|(task, path)| serde_json::json!({"task": task_ref(*task), "path": path}))
        .collect::<Vec<_>>();
    let task_lifecycle = state
        .task_lifecycle
        .iter()
        .map(|(task, lifecycle)| {
            serde_json::json!({
                "task": task_ref(*task),
                "state": task_lifecycle_material(*lifecycle),
            })
        })
        .collect::<Vec<_>>();
    let immediate_review_lifecycle = state
        .immediate_review_lifecycle
        .iter()
        .map(|(task, lifecycle)| {
            serde_json::json!({
                "task": task_ref(*task),
                "state": review_lifecycle_material(*lifecycle),
            })
        })
        .collect::<Vec<_>>();
    let dependencies = state
        .dependencies
        .iter()
        .map(|edge| {
            serde_json::json!({
                "target": task_ref(edge.target()),
                "prerequisite": task_ref(edge.prerequisite()),
            })
        })
        .collect::<Vec<_>>();
    let eligible = state
        .eligible
        .iter()
        .map(|task| task_ref(*task))
        .collect::<Vec<_>>();
    let assignments = state
        .assignments
        .iter()
        .map(|(task, assignment)| {
            serde_json::json!({
                "task": task_ref(*task),
                "assignment": assignment_value(assignment),
            })
        })
        .collect::<Vec<_>>();
    let reservations = state
        .reservations
        .iter()
        .map(|task| task_ref(*task))
        .collect::<Vec<_>>();
    let evidence_digests = state
        .evidence_digests
        .iter()
        .map(|(task, digest)| serde_json::json!({"task": task_ref(*task), "digest": digest}))
        .collect::<Vec<_>>();
    let findings = state
        .findings
        .iter()
        .map(|finding| {
            serde_json::json!({
                "finding_id": finding.finding_id,
                "path": finding.path,
                "kind": finding.kind,
                "severity": finding.severity,
                "summary": finding.summary,
                "disposition": finding.disposition,
            })
        })
        .collect::<Vec<_>>();
    serde_json::json!({
        "owner": {
            "client": readback.owner.client,
            "workspace": readback.owner.workspace,
            "target": readback.owner.target,
        },
        "state": {
            "registered": state.registered,
            "workspace": state.workspace,
            "project_paths": state.project_paths,
            "target": state.target,
            "allocation_cursor": state.allocation_cursor,
            "lifecycle_revision": state.lifecycle_revision,
            "stage": stage_material(state.stage),
            "task_paths": task_paths,
            "task_lifecycle": task_lifecycle,
            "immediate_review_lifecycle": immediate_review_lifecycle,
            "dependencies": dependencies,
            "eligible": eligible,
            "assignments": assignments,
            "planning": {
                "accepted_snapshot_id": state.planning.accepted_snapshot_id,
                "accepted_snapshot": state.planning.accepted_snapshot,
                "candidate_snapshot_id": state.planning.candidate_snapshot_id,
                "candidate_snapshot": state.planning.candidate_snapshot,
                "basis_digest": state.planning.basis_digest,
                "interrupted_stage": state.planning.interrupted_stage.map(stage_material),
                "author_assignment": state.planning.author_assignment.as_ref().map(assignment_value),
                "review_assignment": state.planning.review_assignment.as_ref().map(assignment_value),
            },
            "reservations": reservations,
            "evidence_digests": evidence_digests,
            "reconciliation": {
                "preserved": task_set_value(state, &state.reconciliation.preserved),
                "invalidated": task_set_value(state, &state.reconciliation.invalidated),
                "released": task_set_value(state, &state.reconciliation.released),
                "evidence_invalidated": task_set_value(state, &state.reconciliation.evidence_invalidated),
                "added": task_set_value(state, &state.reconciliation.added),
                "removed": task_set_value(state, &state.reconciliation.removed),
                "reseeded": task_set_value(state, &state.reconciliation.reseeded),
            },
            "findings": findings,
            "git_evidence": {
                "repository_head": state.git_evidence.repository_head,
                "status_digest": state.git_evidence.status_digest,
                "commits": state.git_evidence.commits,
                "spans": state.git_evidence.spans,
            },
            "generated_operation": state.generated_operation.as_ref().map(git_operation_value),
            "publication": state.publication.as_ref().map(git_operation_value),
        },
    })
}

fn assignment_value(assignment: &NormalizedAssignmentState) -> serde_json::Value {
    serde_json::json!({
        "assignment": assignment.assignment,
        "generation": assignment.generation,
        "context_key": assignment.context_key,
        "context_digest": assignment.context_digest,
        "role": assignment.role,
        "action": assignment.action,
        "stage": stage_material(assignment.stage),
        "state": action_state_material(assignment.state),
        "dependencies": assignment.dependencies,
        "reservation_owner": assignment.reservation_owner,
        "persisted_gate_digest": assignment.persisted_gate_digest,
    })
}

fn task_set_value(
    state: &NormalizedPublicState,
    tasks: &BTreeSet<super::dependency_replanning_matrix::TaskIdentity>,
) -> Vec<serde_json::Value> {
    tasks
        .iter()
        .map(|task| {
            serde_json::json!({
                "number": task.task_number(),
                "path": state.task_paths.get(task),
            })
        })
        .collect()
}

fn git_operation_value(
    operation: &super::dependency_replanning_receipt::NormalizedGitOperationState,
) -> serde_json::Value {
    serde_json::json!({
        "kind": operation.kind,
        "state": operation.state,
        "recovery": operation.recovery,
        "prepared_digest": operation.prepared_digest,
        "expected_head": operation.expected_head,
        "resulting_commit": operation.resulting_commit,
        "snapshot_digest": operation.snapshot_digest,
        "target": operation.target,
        "failure": operation.failure,
        "attestation_state": operation.attestation_state,
    })
}

const fn stage_material(stage: NormalizedStage) -> &'static str {
    match stage {
        NormalizedStage::Planning => "planning",
        NormalizedStage::Implementation => "implementation",
        NormalizedStage::ImmediateReview => "immediate_review",
        NormalizedStage::ReplanningReview => "replanning_review",
        NormalizedStage::Interrupted => "interrupted",
        NormalizedStage::Complete => "complete",
    }
}

const fn action_state_material(state: NormalizedActionState) -> &'static str {
    match state {
        NormalizedActionState::Pending => "pending",
        NormalizedActionState::CheckedOut => "checked_out",
        NormalizedActionState::Completed => "completed",
        NormalizedActionState::Accepted => "accepted",
        NormalizedActionState::Returned => "returned",
        NormalizedActionState::Invalidated => "invalidated",
    }
}

const fn task_lifecycle_material(state: TaskLifecycleState) -> &'static str {
    match state {
        TaskLifecycleState::Pending => "pending",
        TaskLifecycleState::CheckedOut => "checked_out",
        TaskLifecycleState::Completed => "completed",
        TaskLifecycleState::Accepted => "accepted",
        TaskLifecycleState::Returned => "returned",
        TaskLifecycleState::Invalidated => "invalidated",
    }
}

const fn review_lifecycle_material(state: ReviewLifecycleState) -> &'static str {
    match state {
        ReviewLifecycleState::NotStarted => "not_started",
        ReviewLifecycleState::Pending => "pending",
        ReviewLifecycleState::CheckedOut => "checked_out",
        ReviewLifecycleState::Completed => "completed",
        ReviewLifecycleState::Accepted => "accepted",
        ReviewLifecycleState::Invalidated => "invalidated",
    }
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
            let expected_link = validate_meta_proof(matrix, entries, entry)?;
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
                || entry.meta_proof.is_some()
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

fn validate_meta_proof(
    matrix: &DependencyReplanningMatrix,
    entries: &[CoverageEntry],
    entry: &CoverageEntry,
) -> Result<String, C05CoverageError> {
    match (entry.case_id.as_str(), entry.meta_proof.as_ref()) {
        ("COV-01", Some(MetaCoverageProof::Cov01(proof))) => {
            let expected_digest = cov01_authority_digest(entries);
            if !proof.binds_authority_digest(&expected_digest) {
                return Err(rejected(
                    "COV-01 proof no longer binds operational authority",
                ));
            }
            Ok(proof.evidence_link())
        }
        ("COV-02", Some(MetaCoverageProof::Cov02(proof))) => {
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
            let expected_digest =
                super::sha256::digest_hex(render_report_rows(&non_cov02, &order)?.as_bytes());
            if !proof.binds_staged_report_digest(&expected_digest) {
                return Err(rejected(
                    "COV-02 proof did not follow the stable completed report",
                ));
            }
            Ok(proof.evidence_link())
        }
        ("COV-03", Some(MetaCoverageProof::Cov03(proof))) => Ok(proof.evidence_link()),
        ("COV-04", Some(MetaCoverageProof::Cov04(proof))) => Ok(proof.evidence_link()),
        (case_id, None) => Err(rejected(format!(
            "meta row {case_id} was reconstructed without its typed proof"
        ))),
        (case_id, Some(_)) => Err(rejected(format!(
            "meta row {case_id} retained the wrong typed proof"
        ))),
    }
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
            |proof: &mut ReceiptEvidenceProof| {
                proof
                    .pre_readback
                    .state
                    .planning
                    .basis_digest
                    .push_str("-mutated")
            },
        ),
        (
            "observed-post-readback-mutation",
            |proof: &mut ReceiptEvidenceProof| {
                proof
                    .post_readback
                    .state
                    .planning
                    .basis_digest
                    .push_str("-mutated")
            },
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

fn prove_non_fixture_evidence_mutations_reject(
    matrix: &DependencyReplanningMatrix,
    programs: &DependencyReplanningPrograms,
    entries: &[CoverageEntry],
    receipt_proofs: &BTreeMap<String, ReceiptEvidenceProof>,
    raw_receipt: &AuthoritativeTestReceipt,
) -> Result<(), C05CoverageError> {
    let case_id = raw_receipt.case_id();
    let program = programs
        .program(case_id)
        .ok_or_else(|| rejected(format!("pre-receipt probe lacks program {case_id}")))?;
    let original_link = ReceiptEvidenceProof::from_receipt(raw_receipt).evidence_link;

    let raw_git_mutation = raw_receipt
        .reconstruct_with_pre_readback_repository_head_before_receipt_for_test(
            program,
            "0123456789abcdef0123456789abcdef01234567",
        )
        .map_err(|error| rejected(format!("pre-receipt Git probe: {error:?}")))?;
    let mutated_git_proof = ReceiptEvidenceProof::from_receipt(&raw_git_mutation);
    let mut git_mutation = receipt_proofs.clone();
    git_mutation.insert(case_id.to_owned(), mutated_git_proof.clone());
    if mutated_git_proof.evidence_link == original_link
        || validate_entries(matrix, programs, entries, &git_mutation).is_ok()
    {
        return Err(rejected(
            "pre-receipt Git evidence corruption did not change the receipt link and fail credit",
        ));
    }

    let raw_digest_mutation = raw_receipt
        .reconstruct_with_pre_readback_status_digest_before_receipt_for_test(
            program,
            "sha256:ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff",
        )
        .map_err(|error| rejected(format!("pre-receipt digest probe: {error:?}")))?;
    let mutated_digest_proof = ReceiptEvidenceProof::from_receipt(&raw_digest_mutation);
    let mut digest_mutation = receipt_proofs.clone();
    digest_mutation.insert(case_id.to_owned(), mutated_digest_proof.clone());
    if mutated_digest_proof.evidence_link == original_link
        || validate_entries(matrix, programs, entries, &digest_mutation).is_ok()
    {
        return Err(rejected(
            "pre-receipt digest corruption did not change the receipt link and fail credit",
        ));
    }
    Ok(())
}

fn prove_fixture_provenance_mismatches_reject(
    programs: &DependencyReplanningPrograms,
    receipt: &AuthoritativeTestReceipt,
) -> Result<(), C05CoverageError> {
    let program = programs.program(receipt.case_id()).ok_or_else(|| {
        rejected(format!(
            "provenance probe lacks program {}",
            receipt.case_id()
        ))
    })?;
    let other_program = programs
        .program("TOP-02")
        .filter(|candidate| candidate.id() != program.id())
        .or_else(|| {
            programs
                .program("TOP-01")
                .filter(|candidate| candidate.id() != program.id())
        })
        .ok_or_else(|| rejected("provenance probe lacks a distinct program identity"))?;
    if !receipt.fixture_provenance_mismatch_probes_fail_for_test(program, other_program) {
        return Err(rejected(
            "missing, stale, or tampered fixture provenance did not fail receipt construction",
        ));
    }
    Ok(())
}

fn prove_raw_meta_reconstruction_rejects(
    matrix: &DependencyReplanningMatrix,
    programs: &DependencyReplanningPrograms,
    entries: &[CoverageEntry],
    receipt_proofs: &BTreeMap<String, ReceiptEvidenceProof>,
) -> Result<(), C05CoverageError> {
    let mut raw_reconstruction = entries.to_vec();
    let cov01 = raw_reconstruction
        .iter_mut()
        .find(|entry| entry.case_id == "COV-01")
        .ok_or_else(|| rejected("reviewed coverage omitted COV-01"))?;
    cov01.meta_proof = None;
    let error = validate_entries(matrix, programs, &raw_reconstruction, receipt_proofs)
        .expect_err("raw meta reconstruction must not receive coverage credit");
    if !error
        .to_string()
        .contains("reconstructed without its typed proof")
    {
        return Err(rejected(format!(
            "raw meta reconstruction rejected for the wrong reason: {error}"
        )));
    }
    Ok(())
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
    let cycle_plan = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/plans/cycles/p04-server-owned-hierarchy-c05-replanning-and-dependency-topology.md"
    ));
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
    let computed_matrix_digest = super::sha256::digest_hex(MATRIX);
    let computed_matrix_digest = computed_matrix_digest
        .strip_prefix("sha256:")
        .ok_or_else(|| rejected("C05 matrix digest omitted the sha256 tag"))?;
    super::generated_lifecycle_coverage_tests::validate_current_p04_c05_planning_authority(
        planning,
        cycle_plan,
        computed_matrix_digest,
    )
    .map_err(|error| rejected(format!("C05 planning closeout authority: {error:?}")))?;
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
