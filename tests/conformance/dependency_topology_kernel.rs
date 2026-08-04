use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

use serde::Serialize;

use super::{
    case_kernel::{
        self, ActualInterruptionEvidence, AuthoritativeCaseReceipt, CaseDriver,
        CaseId as KernelCaseId, CaseKey, CaseMetadata, CaseRegistration, CaseRegistry,
        CleanupObservation, ComparisonFailureKind, CoverageAudit, CoverageClaim,
        CoverageIncomplete, CoverageObligation, CoverageRejectionKind, CoverageRequirement,
        CoverageSubmission, DeclarativeProgram, DriverBindingDraft, DriverExecution,
        DriverExecutionCapabilities, ExceptionalCapability, ExecutedOperationTrace,
        ExecutionExpectation, ExecutionFailureKind, ExecutionPermit, ExpectationBinding,
        ExpectationContext, ExpectationPreparationError, ExpectationProvider,
        FixtureExecutionCapabilities, FixtureFacts, FixtureResource, FreshDurableReadback,
        FreshPublicReadback, IndependentOracleState, KernelError, MinimumTier,
        MintedReceiptEvidenceView, MutationKind, NormalizedDurableState, NormalizedPublicPreState,
        NormalizedPublicReadback, OracleClosure, Platform, PreparationInputs, PreparedExpectation,
        PublicReadbackRequest, RawDriverResult, RegistryError, ReproductionSelector, ResourceOwner,
        ScenarioId, SemanticDefinition, ValidatedDriverBinding,
    },
    dependency_replanning_program::{
        DependencyMutation, DependencyMutationKind, DependencyReplanningPrograms,
        DependencyRequestShape, ProgramCatalogError, TaskReference,
    },
    dependency_topology_legacy_characterization::{
        LegacyCharacterization, LegacyInterruptionCharacterization,
        execute_fresh_legacy_characterization,
    },
    dependency_topology_model::{
        CaseFamily as ProductCaseFamily, ExpectedResult, ProductProgramDefinition,
    },
    dependency_topology_product_catalog::{
        C05ProductCatalog, KernelProductCase, KernelProductCatalog, ProductCatalogError,
    },
    dependency_topology_runner::{
        IndependentC05Expectation, IndependentExpectationSemantics, InvalidExpectationFixture,
        InvalidTopologyKernelDriverEvidence, PreparedInvalidTopologyKernelExpectation,
        PreparedReplanningKernelExpectation, PreparedRes03KernelExpectation,
        PreparedTopologyKernelExpectation, ReplanningExecutionMode, ReplanningKernelDriverEvidence,
        Res03KernelDriverEvidence, Res03PrivateControl, TopologyExecutionError,
        TopologyKernelDriverEvidence, execute_invalid_topology_for_kernel,
        execute_replanning_for_kernel, execute_res03_for_kernel, execute_topology_for_kernel,
        prepare_invalid_topology_kernel_expectation, prepare_replanning_kernel_expectation,
        prepare_res03_kernel_expectation, prepare_topology_kernel_expectation,
    },
};

pub(super) struct TopologyKernelRun {
    receipts: Vec<AuthoritativeCaseReceipt>,
}

impl TopologyKernelRun {
    pub(super) fn receipts(&self) -> &[AuthoritativeCaseReceipt] {
        &self.receipts
    }
}

pub(super) struct InvalidTopologyKernelRun {
    receipts: Vec<AuthoritativeCaseReceipt>,
}

pub(super) struct ReplanningKernelRun {
    receipts: Vec<AuthoritativeCaseReceipt>,
}

impl ReplanningKernelRun {
    pub(super) fn receipts(&self) -> &[AuthoritativeCaseReceipt] {
        &self.receipts
    }
}

pub(super) struct Res03KernelRun {
    receipts: Vec<AuthoritativeCaseReceipt>,
    interruption: Res03KernelDriverEvidence,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct C05KernelEquivalence {
    compared_cases: usize,
    characterization_cases: usize,
    admitted_kernel_receipts: usize,
}

impl C05KernelEquivalence {
    pub(super) const fn compared_cases(&self) -> usize {
        self.compared_cases
    }

    pub(super) const fn characterization_cases(&self) -> usize {
        self.characterization_cases
    }

    pub(super) const fn admitted_kernel_receipts(&self) -> usize {
        self.admitted_kernel_receipts
    }
}

#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct LegacyClaimBoundaryProbe {
    characterization_claims: usize,
    rejection_kinds: Vec<CoverageRejectionKind>,
    retained_diagnostic_claims: usize,
    rejected_claim_receipts: usize,
    unexecuted_after_legacy_claims: usize,
    credited_kernel_receipts: usize,
    authoritative_report: Vec<u8>,
}

#[cfg(test)]
impl LegacyClaimBoundaryProbe {
    pub(super) const fn characterization_claims(&self) -> usize {
        self.characterization_claims
    }

    pub(super) fn rejection_kinds(&self) -> &[CoverageRejectionKind] {
        &self.rejection_kinds
    }

    pub(super) const fn retained_diagnostic_claims(&self) -> usize {
        self.retained_diagnostic_claims
    }

    pub(super) const fn rejected_claim_receipts(&self) -> usize {
        self.rejected_claim_receipts
    }

    pub(super) const fn unexecuted_after_legacy_claims(&self) -> usize {
        self.unexecuted_after_legacy_claims
    }

    pub(super) const fn credited_kernel_receipts(&self) -> usize {
        self.credited_kernel_receipts
    }

    pub(super) fn authoritative_report(&self) -> &[u8] {
        &self.authoritative_report
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct C05KernelReportPair {
    canonical: Vec<u8>,
    reordered: Vec<u8>,
}

impl C05KernelReportPair {
    pub(super) fn canonical(&self) -> &[u8] {
        &self.canonical
    }

    pub(super) fn reordered(&self) -> &[u8] {
        &self.reordered
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum C05KernelReportMutationOutcome {
    Rejected,
}

#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PostReceiptInterruptionReportProbe {
    captured: Vec<u8>,
    varied: Vec<u8>,
    omitted: Vec<u8>,
    res03_classification: Box<str>,
    res03_point: Box<str>,
    ordinary_interruption_count: usize,
}

#[cfg(test)]
impl PostReceiptInterruptionReportProbe {
    pub(super) fn captured(&self) -> &[u8] {
        &self.captured
    }

    pub(super) fn varied(&self) -> &[u8] {
        &self.varied
    }

    pub(super) fn omitted(&self) -> &[u8] {
        &self.omitted
    }

    pub(super) fn res03_classification(&self) -> &str {
        &self.res03_classification
    }

    pub(super) fn res03_point(&self) -> &str {
        &self.res03_point
    }

    pub(super) const fn ordinary_interruption_count(&self) -> usize {
        self.ordinary_interruption_count
    }
}

pub(super) fn prove_fresh_legacy_kernel_equivalence()
-> Result<C05KernelEquivalence, TopologyKernelExecutionError> {
    let legacy = execute_fresh_legacy_characterization()
        .map_err(|error| TopologyKernelExecutionError::Runner(format!("{error:?}")))?;
    let kernel = execute_all_product_cases_through_kernel()?;
    if legacy.len() != 28 || kernel.receipts.len() != 28 {
        return Err(TopologyKernelExecutionError::Kernel(format!(
            "fresh equivalence requires 28 legacy and kernel cases, observed {}/{}",
            legacy.len(),
            kernel.receipts.len()
        )));
    }
    for (legacy, receipt) in legacy.iter().zip(&kernel.receipts) {
        let actual = characterize_kernel_receipt(receipt)?;
        compare_characterization_fields(legacy, &actual)?;
    }
    Ok(C05KernelEquivalence {
        compared_cases: legacy.len(),
        characterization_cases: legacy.len(),
        admitted_kernel_receipts: kernel.receipts.len(),
    })
}

#[cfg(test)]
pub(super) fn probe_fresh_legacy_claim_boundary()
-> Result<LegacyClaimBoundaryProbe, TopologyKernelExecutionError> {
    let legacy = execute_fresh_legacy_characterization()
        .map_err(|error| TopologyKernelExecutionError::Runner(format!("{error:?}")))?;
    let suite = register_c05_product_cases()
        .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let requirements = suite.all_product_coverage_requirements()?;
    let mut audit = CoverageAudit::new(&suite.registry, requirements);
    let mut rejection_kinds = Vec::with_capacity(legacy.len());
    let mut retained_diagnostic_claims = 0;
    let mut rejected_claim_receipts = 0;

    for characterization in &legacy {
        let rejection = match audit.admit(CoverageSubmission::Claim(CoverageClaim::new(
            product_key(&characterization.case_id),
            product_obligation_id(&characterization.case_id),
        ))) {
            Err(rejection) => rejection,
            Ok(_) => {
                return Err(TopologyKernelExecutionError::Coverage(
                    "fresh legacy characterization earned kernel credit".into(),
                ));
            }
        };
        rejection_kinds.push(rejection.kind().clone());
        retained_diagnostic_claims += usize::from(rejection.claim().is_some());
        rejected_claim_receipts += usize::from(rejection.into_receipt().is_some());
    }

    let unexecuted_after_legacy_claims = audit
        .finish()
        .expect_err("legacy claims cannot close kernel obligations")
        .unexecuted()
        .len();
    let kernel = execute_all_product_cases_through_kernel()?;
    let mut authoritative_receipts = Vec::with_capacity(kernel.receipts.len());
    for receipt in kernel.receipts {
        let credit = audit
            .admit(CoverageSubmission::Receipt(receipt))
            .map_err(|rejection| {
                TopologyKernelExecutionError::Coverage(format!("{:?}", rejection.kind()))
            })?;
        authoritative_receipts.push(credit.into_receipt().ok_or_else(|| {
            TopologyKernelExecutionError::Coverage(
                "kernel credit did not retain its authoritative receipt".into(),
            )
        })?);
    }
    audit.finish().map_err(|incomplete| {
        TopologyKernelExecutionError::Coverage(format!(
            "kernel receipts left {} product obligations open",
            incomplete.unexecuted().len()
        ))
    })?;
    let authoritative_report = render_c05_kernel_report(authoritative_receipts.iter())?;

    Ok(LegacyClaimBoundaryProbe {
        characterization_claims: legacy.len(),
        rejection_kinds,
        retained_diagnostic_claims,
        rejected_claim_receipts,
        unexecuted_after_legacy_claims,
        credited_kernel_receipts: authoritative_receipts.len(),
        authoritative_report,
    })
}

pub(super) fn render_equal_c05_kernel_reports()
-> Result<C05KernelReportPair, TopologyKernelExecutionError> {
    let kernel = execute_all_product_cases_through_kernel()?;
    let canonical = render_c05_kernel_report(kernel.receipts.iter())?;
    let reordered = render_c05_kernel_report(kernel.receipts.iter().rev())?;
    Ok(C05KernelReportPair {
        canonical,
        reordered,
    })
}

#[cfg(test)]
pub(super) fn probe_post_receipt_interruption_report_authority()
-> Result<PostReceiptInterruptionReportProbe, TopologyKernelExecutionError> {
    let kernel = execute_all_product_cases_through_kernel()?;
    let res03 = kernel
        .receipts
        .iter()
        .find(|receipt| receipt.view().key().case_id().as_str() == "RES-03")
        .ok_or_else(|| TopologyKernelExecutionError::Kernel("RES-03 receipt is absent".into()))?;
    let res03_interruption = res03.view().interruption().ok_or_else(|| {
        TopologyKernelExecutionError::Kernel("RES-03 receipt interruption is absent".into())
    })?;
    let res03_classification = res03_interruption
        .classification()
        .to_owned()
        .into_boxed_str();
    let res03_point = res03_interruption.point().to_owned().into_boxed_str();
    let captured = render_after_untrusted_post_receipt_interruption(
        kernel.receipts.iter(),
        Some((&res03_classification, &res03_point)),
    )?;
    let varied = render_after_untrusted_post_receipt_interruption(
        kernel.receipts.iter(),
        Some(("post-receipt.external.classification", "post_receipt")),
    )?;
    let omitted = render_after_untrusted_post_receipt_interruption(kernel.receipts.iter(), None)?;
    let ordinary_interruption_count = kernel
        .receipts
        .iter()
        .filter(|receipt| receipt.view().key().case_id().as_str() != "RES-03")
        .filter(|receipt| receipt.view().interruption().is_some())
        .count();
    Ok(PostReceiptInterruptionReportProbe {
        captured,
        varied,
        omitted,
        res03_classification,
        res03_point,
        ordinary_interruption_count,
    })
}

#[cfg(test)]
fn render_after_untrusted_post_receipt_interruption<'a>(
    receipts: impl Iterator<Item = &'a AuthoritativeCaseReceipt>,
    _untrusted_interruption: Option<(&str, &str)>,
) -> Result<Vec<u8>, TopologyKernelExecutionError> {
    render_c05_kernel_report(receipts)
}

pub(super) fn probe_mutated_actual_evidence_for_kernel_report()
-> Result<C05KernelReportMutationOutcome, TopologyKernelExecutionError> {
    match execute_topology_with_divergence_for_test(TopologyEvidenceDivergence::RawResult) {
        Err(TopologyKernelExecutionError::RawResultDivergence) => {
            Ok(C05KernelReportMutationOutcome::Rejected)
        }
        Err(other) => Err(TopologyKernelExecutionError::Kernel(format!(
            "actual evidence mutation failed at the wrong boundary: {other:?}"
        ))),
        Ok(()) => Err(TopologyKernelExecutionError::Kernel(
            "mutated actual evidence reached receipt minting and report admission".into(),
        )),
    }
}

struct C05KernelExecution {
    receipts: Vec<AuthoritativeCaseReceipt>,
}

fn execute_all_product_cases_through_kernel()
-> Result<C05KernelExecution, TopologyKernelExecutionError> {
    let topology = execute_topology_through_kernel()?;
    let invalid = execute_invalid_topology_through_kernel()?;
    let replanning = execute_replanning_through_kernel()?;
    let resumption = execute_res03_through_kernel()?;
    let mut receipts = Vec::with_capacity(28);
    receipts.extend(topology.receipts);
    receipts.extend(invalid.receipts);
    receipts.extend(replanning.receipts);
    receipts.extend(resumption.receipts);
    Ok(C05KernelExecution { receipts })
}

fn characterize_kernel_receipt(
    receipt: &AuthoritativeCaseReceipt,
) -> Result<LegacyCharacterization, TopologyKernelExecutionError> {
    let view = receipt.view();
    let raw_result = serde_json::from_str(view.raw_result().as_str()).map_err(|error| {
        TopologyKernelExecutionError::Kernel(format!(
            "{} kernel raw result is not JSON: {error}",
            view.key().case_id().as_str()
        ))
    })?;
    let pre_readback = serde_json::from_str(view.public_pre_state().as_str()).map_err(|error| {
        TopologyKernelExecutionError::Kernel(format!(
            "{} kernel pre-readback is not JSON: {error}",
            view.key().case_id().as_str()
        ))
    })?;
    let post_readback = serde_json::from_str(view.public_readback().normalized().as_str())
        .map_err(|error| {
            TopologyKernelExecutionError::Kernel(format!(
                "{} kernel post-readback is not JSON: {error}",
                view.key().case_id().as_str()
            ))
        })?;
    let interruption = view
        .interruption()
        .map(|evidence| LegacyInterruptionCharacterization {
            classification: evidence.classification().to_owned(),
            point: evidence.point().to_owned(),
        });
    Ok(LegacyCharacterization {
        case_id: view.key().case_id().as_str().to_owned(),
        family: view.family().as_str().to_owned(),
        public_request: view
            .operation_trace()
            .operations()
            .iter()
            .map(|operation| operation.as_ref().to_owned())
            .collect(),
        raw_result,
        pre_readback,
        post_readback,
        required_readback: view.required_readback().as_str().to_owned(),
        interruption,
        cleanup_closed: view.cleanup().closed_resources() == view.registered_resources()
            && view.cleanup().residual_resources().is_empty()
            && !view.cleanup().retained_diagnostic_fixture(),
    })
}

fn compare_characterization_fields(
    legacy: &LegacyCharacterization,
    kernel: &LegacyCharacterization,
) -> Result<(), TopologyKernelExecutionError> {
    let fields = [
        ("case_id", legacy.case_id == kernel.case_id),
        ("family", legacy.family == kernel.family),
        (
            "public_request",
            legacy.public_request == kernel.public_request,
        ),
        ("raw_result", legacy.raw_result == kernel.raw_result),
        ("pre_readback", legacy.pre_readback == kernel.pre_readback),
        (
            "post_readback",
            legacy.post_readback == kernel.post_readback,
        ),
        (
            "required_readback",
            legacy.required_readback == kernel.required_readback,
        ),
        ("interruption", legacy.interruption == kernel.interruption),
        ("cleanup", legacy.cleanup_closed == kernel.cleanup_closed),
    ];
    if let Some((field, _)) = fields.into_iter().find(|(_, equal)| !equal) {
        return Err(TopologyKernelExecutionError::Kernel(format!(
            "fresh legacy/kernel equivalence diverged for {} field {field}",
            legacy.case_id
        )));
    }
    Ok(())
}

#[derive(Serialize)]
struct C05KernelReportInterruption<'a> {
    classification: &'a str,
    point: &'a str,
}

#[derive(Serialize)]
struct C05KernelReportCleanup<'a> {
    closed_resources: Vec<&'a str>,
    residual_resources: Vec<&'a str>,
    retained_diagnostic_fixture: bool,
}

#[derive(Serialize)]
struct C05KernelReportRow<'a> {
    case_key: String,
    family: &'a str,
    result_class: String,
    operations: Vec<&'a str>,
    pre_readback: &'a str,
    post_readback: &'a str,
    required_readback: &'a str,
    interruption: Option<C05KernelReportInterruption<'a>>,
    binding: &'static str,
    cleanup: C05KernelReportCleanup<'a>,
}

fn render_c05_kernel_report<'a>(
    receipts: impl Iterator<Item = &'a AuthoritativeCaseReceipt>,
) -> Result<Vec<u8>, TopologyKernelExecutionError> {
    let mut receipts = receipts.collect::<Vec<_>>();
    if receipts.len() != 28 {
        return Err(TopologyKernelExecutionError::Kernel(format!(
            "successor report requires 28 authoritative receipts, observed {}",
            receipts.len()
        )));
    }
    receipts.sort_by_key(|receipt| report_order(&receipt.view()));
    let mut unique = BTreeSet::new();
    let mut report = b"c05_kernel_report=v1\n".to_vec();
    for receipt in receipts {
        let view = receipt.view();
        let case_id = view.key().case_id().as_str();
        if view.key().scenario_id().as_str() != SCENARIO_ID
            || report_order(&view).is_none()
            || !unique.insert(case_id)
        {
            return Err(TopologyKernelExecutionError::Kernel(format!(
                "non-unique or non-product receipt reached the report: {case_id}"
            )));
        }
        let row = report_row(view)?;
        report.extend(
            serde_json::to_vec(&row)
                .map_err(|error| TopologyKernelExecutionError::Kernel(error.to_string()))?,
        );
        report.push(b'\n');
    }
    Ok(report)
}

fn report_row<'a>(
    view: case_kernel::MintedReceiptEvidenceView<'a>,
) -> Result<C05KernelReportRow<'a>, TopologyKernelExecutionError> {
    let case_id = view.key().case_id().as_str();
    let raw: serde_json::Value = serde_json::from_str(view.raw_result().as_str())
        .map_err(|error| TopologyKernelExecutionError::Kernel(error.to_string()))?;
    let raw_operations = raw
        .get("operations")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| {
            TopologyKernelExecutionError::Kernel(format!(
                "{case_id} RawDriverResult has no operations array"
            ))
        })?;
    let operations = view
        .operation_trace()
        .operations()
        .iter()
        .map(|operation| operation.as_ref())
        .collect::<Vec<_>>();
    if raw_operations.len() != operations.len()
        || raw_operations
            .iter()
            .zip(&operations)
            .any(|(raw, receipt)| raw.as_str() != Some(receipt))
    {
        return Err(TopologyKernelExecutionError::OperationTraceDivergence);
    }
    let result_class = raw
        .pointer("/class/kind")
        .and_then(serde_json::Value::as_str)
        .filter(|class| {
            matches!(
                *class,
                "success"
                    | "coordination_rejected"
                    | "stale_generation"
                    | "retryable_backend_failure"
            )
        })
        .ok_or_else(|| {
            TopologyKernelExecutionError::Kernel(format!(
                "{case_id} RawDriverResult has no closed result class"
            ))
        })?
        .to_owned();
    if view.public_readback().request() != view.driver_readback_request() {
        return Err(TopologyKernelExecutionError::PublicReadbackDivergence);
    }
    let (binding, interruption) = match view.binding() {
        case_kernel::DriverBindingEvidence::Declarative if view.interruption().is_none() => {
            ("declarative", None)
        }
        case_kernel::DriverBindingEvidence::Exceptional(
            ExceptionalCapability::PrivateInterruption,
        ) => {
            let evidence = view.interruption().ok_or_else(|| {
                TopologyKernelExecutionError::Kernel(
                    "RES-03 receipt lacks compared interruption evidence".into(),
                )
            })?;
            (
                "private-interruption",
                Some(C05KernelReportInterruption {
                    classification: evidence.classification(),
                    point: evidence.point(),
                }),
            )
        }
        _ => {
            return Err(TopologyKernelExecutionError::Kernel(format!(
                "{case_id} has a report-ineligible driver binding"
            )));
        }
    };
    if view.cleanup().closed_resources() != view.registered_resources()
        || !view.cleanup().residual_resources().is_empty()
        || view.cleanup().retained_diagnostic_fixture()
    {
        return Err(TopologyKernelExecutionError::Cleanup(format!(
            "{case_id} is not cleanup-closed"
        )));
    }
    Ok(C05KernelReportRow {
        case_key: format!("{SCENARIO_ID}/{case_id}"),
        family: view.family().as_str(),
        result_class,
        operations,
        pre_readback: view.public_pre_state().as_str(),
        post_readback: view.public_readback().normalized().as_str(),
        required_readback: view.required_readback().as_str(),
        interruption,
        binding,
        cleanup: C05KernelReportCleanup {
            closed_resources: view
                .cleanup()
                .closed_resources()
                .iter()
                .map(FixtureResource::as_str)
                .collect(),
            residual_resources: view
                .cleanup()
                .residual_resources()
                .iter()
                .map(FixtureResource::as_str)
                .collect(),
            retained_diagnostic_fixture: view.cleanup().retained_diagnostic_fixture(),
        },
    })
}

fn report_order(view: &MintedReceiptEvidenceView<'_>) -> Option<(u8, u8)> {
    let (_, number) = view.key().case_id().as_str().split_once('-')?;
    let number = number.parse::<u8>().ok()?;
    let group = match (view.family().as_str(), number) {
        ("topology", 1..=10) => 0,
        ("invalid-topology", 1..=14) => 1,
        ("replanning", 1..=3) => 2,
        ("resumption", 3) => 3,
        _ => return None,
    };
    Some((group, number))
}

impl Res03KernelRun {
    pub(super) fn receipts(&self) -> &[AuthoritativeCaseReceipt] {
        &self.receipts
    }

    pub(super) const fn interruption(&self) -> &Res03KernelDriverEvidence {
        &self.interruption
    }
}

#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct UnpreparedRes03Evidence {
    pub(super) failure: TopologyKernelExecutionError,
    pub(super) driver_entered: bool,
    pub(super) receipt_minted: bool,
    pub(super) coverage_admission_rejection: Option<CoverageRejectionKind>,
}

#[cfg(test)]
pub(super) struct PartialBatchMutationKernelEvidence {
    failure: Option<TopologyKernelExecutionError>,
    genuine_driver: InvalidTopologyKernelDriverEvidence,
    mutated_driver: InvalidTopologyKernelDriverEvidence,
    mutation_provenance: PartialBatchMutationProvenance,
    receipt_minted: bool,
    coverage_admission_rejection: Option<CoverageRejectionKind>,
    coverage_incomplete: CoverageIncomplete,
}

#[cfg(test)]
impl PartialBatchMutationKernelEvidence {
    pub(super) fn failure(&self) -> Option<&TopologyKernelExecutionError> {
        self.failure.as_ref()
    }

    pub(super) const fn genuine_driver(&self) -> &InvalidTopologyKernelDriverEvidence {
        &self.genuine_driver
    }

    pub(super) const fn mutated_driver(&self) -> &InvalidTopologyKernelDriverEvidence {
        &self.mutated_driver
    }

    pub(super) const fn mutation_provenance(&self) -> PartialBatchMutationProvenance {
        self.mutation_provenance
    }

    pub(super) const fn receipt_minted(&self) -> bool {
        self.receipt_minted
    }

    pub(super) const fn coverage_admission_rejection(&self) -> Option<&CoverageRejectionKind> {
        self.coverage_admission_rejection.as_ref()
    }

    pub(super) const fn coverage_incomplete(&self) -> &CoverageIncomplete {
        &self.coverage_incomplete
    }
}

impl InvalidTopologyKernelRun {
    pub(super) fn receipts(&self) -> &[AuthoritativeCaseReceipt] {
        &self.receipts
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum InvalidTopologyEvidenceDivergence {
    RawResult,
    Edge,
    Generation,
    Cursor,
    PostState,
    MissingNoEffectReadback,
    PartialBatch(PartialBatchMutationHalf),
}

#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PartialBatchMutationHalf {
    ValidDocument,
    ValidDependency,
}

#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PartialBatchMutationBoundary {
    CaseDriverCapturedNormalizedEvidence,
}

#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct PartialBatchMutationProvenance {
    boundary: PartialBatchMutationBoundary,
    half: PartialBatchMutationHalf,
}

#[cfg(test)]
impl PartialBatchMutationProvenance {
    pub(super) const fn new(half: PartialBatchMutationHalf) -> Self {
        Self {
            boundary: PartialBatchMutationBoundary::CaseDriverCapturedNormalizedEvidence,
            half,
        }
    }

    pub(super) const fn boundary(self) -> PartialBatchMutationBoundary {
        self.boundary
    }

    pub(super) const fn half(self) -> PartialBatchMutationHalf {
        self.half
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TopologyEvidenceDivergence {
    RawResult,
    PublicReadback,
    MissingOperation,
    ExtraOperation,
    ReorderedOperations,
}

#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ReplanningReadbackDivergence {
    PublicPre,
    PublicPost,
}

#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Res03ReadbackDivergence {
    PublicPre,
    PublicPost,
    DurablePost,
    MissingInterruption,
    InterruptionClassification,
    InterruptionPoint,
}

#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ReadbackDivergenceKernelEvidence {
    failure: Option<TopologyKernelExecutionError>,
    receipt_minted: bool,
    coverage_admission_rejection: Option<CoverageRejectionKind>,
}

#[cfg(test)]
impl ReadbackDivergenceKernelEvidence {
    pub(super) fn failure(&self) -> Option<&TopologyKernelExecutionError> {
        self.failure.as_ref()
    }

    pub(super) const fn receipt_minted(&self) -> bool {
        self.receipt_minted
    }

    pub(super) const fn coverage_admission_rejection(&self) -> Option<&CoverageRejectionKind> {
        self.coverage_admission_rejection.as_ref()
    }
}

#[cfg(test)]
pub(super) struct DivergentProgramOracleProbe {
    selected_raw_result: Box<str>,
    selected_public_readback: Box<str>,
    reselected_raw_result: Box<str>,
    reselected_public_readback: Box<str>,
    failure: Option<TopologyKernelExecutionError>,
    receipt_minted: bool,
    coverage_admission_rejection: Option<CoverageRejectionKind>,
}

#[cfg(test)]
impl DivergentProgramOracleProbe {
    pub(super) fn selected_raw_result(&self) -> &str {
        &self.selected_raw_result
    }

    pub(super) fn selected_public_readback(&self) -> &str {
        &self.selected_public_readback
    }

    pub(super) fn reselected_raw_result(&self) -> &str {
        &self.reselected_raw_result
    }

    pub(super) fn reselected_public_readback(&self) -> &str {
        &self.reselected_public_readback
    }

    pub(super) fn failure(&self) -> Option<&TopologyKernelExecutionError> {
        self.failure.as_ref()
    }

    pub(super) const fn receipt_minted(&self) -> bool {
        self.receipt_minted
    }

    pub(super) const fn coverage_admission_rejection(&self) -> Option<&CoverageRejectionKind> {
        self.coverage_admission_rejection.as_ref()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum TopologyKernelExecutionError {
    PreparationRequired,
    RawResultDivergence,
    PublicReadbackDivergence,
    InterruptionDivergence,
    OperationTraceDivergence,
    Registration(String),
    Runner(String),
    Kernel(String),
    Cleanup(String),
    Coverage(String),
}

pub(super) fn execute_replanning_through_kernel()
-> Result<ReplanningKernelRun, TopologyKernelExecutionError> {
    let catalog = C05ProductCatalog::load()
        .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let matrix = catalog.kernel_view();
    let programs =
        DependencyReplanningPrograms::lower(matrix.cases().iter().map(KernelProductCase::program))
            .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let mut suite = register_c05_product_cases()
        .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let requirements = suite.replanning_coverage_requirements()?;
    let mut audit = CoverageAudit::new(&suite.registry, requirements);
    let mut receipts = Vec::new();
    for case in matrix
        .cases()
        .iter()
        .filter(|case| case.family() == ProductCaseFamily::Replanning)
    {
        let case_id = case.id().as_str();
        let program = programs.program(&case_id).ok_or_else(|| {
            TopologyKernelExecutionError::Registration(format!(
                "missing replanning program {case_id}"
            ))
        })?;
        let receipt = suite.execute_replanning_case(case, program)?;
        let credit = audit
            .admit(CoverageSubmission::Receipt(receipt))
            .map_err(|rejection| {
                TopologyKernelExecutionError::Coverage(format!("{:?}", rejection.kind()))
            })?;
        receipts.push(credit.into_receipt().ok_or_else(|| {
            TopologyKernelExecutionError::Coverage(
                "kernel credit did not retain its replanning receipt".into(),
            )
        })?);
    }
    Ok(ReplanningKernelRun { receipts })
}

#[cfg(test)]
pub(super) fn execute_replanning_with_actual_readback_divergence_for_test(
    divergence: ReplanningReadbackDivergence,
) -> Result<ReadbackDivergenceKernelEvidence, TopologyKernelExecutionError> {
    let catalog = C05ProductCatalog::load()
        .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let matrix = catalog.kernel_view();
    let programs =
        DependencyReplanningPrograms::lower(matrix.cases().iter().map(KernelProductCase::program))
            .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let case = matrix
        .cases()
        .iter()
        .find(|case| case.id().as_str() == "RPL-01")
        .ok_or_else(|| TopologyKernelExecutionError::Registration("RPL-01 is absent".into()))?;
    let program = programs.program("RPL-01").ok_or_else(|| {
        TopologyKernelExecutionError::Registration("RPL-01 program is absent".into())
    })?;
    let mut suite = register_c05_product_cases()
        .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let requirements = suite.replanning_coverage_requirements()?;
    let mut audit = CoverageAudit::new(&suite.registry, requirements);
    let result = suite.execute_replanning_case_with_options(case, program, Some(divergence));
    let receipt_minted = result.is_ok();
    let failure = result.as_ref().err().cloned();
    let coverage_admission_rejection = match result {
        Ok(receipt) => audit
            .admit(CoverageSubmission::Receipt(receipt))
            .err()
            .map(|rejection| rejection.kind().clone()),
        Err(_) => audit
            .admit(CoverageSubmission::Claim(CoverageClaim::new(
                product_key("RPL-01"),
                product_obligation_id("RPL-01"),
            )))
            .err()
            .map(|rejection| rejection.kind().clone()),
    };
    Ok(ReadbackDivergenceKernelEvidence {
        failure,
        receipt_minted,
        coverage_admission_rejection,
    })
}

pub(super) fn execute_res03_through_kernel() -> Result<Res03KernelRun, TopologyKernelExecutionError>
{
    let catalog = C05ProductCatalog::load()
        .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let matrix = catalog.kernel_view();
    let programs =
        DependencyReplanningPrograms::lower(matrix.cases().iter().map(KernelProductCase::program))
            .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let case = matrix
        .cases()
        .iter()
        .find(|case| case.id().as_str() == "RES-03")
        .ok_or_else(|| TopologyKernelExecutionError::Registration("RES-03 is absent".into()))?;
    let program = programs.program("RES-03").ok_or_else(|| {
        TopologyKernelExecutionError::Registration("RES-03 program is absent".into())
    })?;
    let mut suite = register_c05_product_cases()
        .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let requirements = suite.res03_coverage_requirements()?;
    let mut audit = CoverageAudit::new(&suite.registry, requirements);
    let (receipt, interruption) = suite.execute_res03_case(case, program)?;
    let credit = audit
        .admit(CoverageSubmission::Receipt(receipt))
        .map_err(|rejection| {
            TopologyKernelExecutionError::Coverage(format!("{:?}", rejection.kind()))
        })?;
    let receipt = credit.into_receipt().ok_or_else(|| {
        TopologyKernelExecutionError::Coverage(
            "kernel credit did not retain the RES-03 receipt".into(),
        )
    })?;
    Ok(Res03KernelRun {
        receipts: vec![receipt],
        interruption,
    })
}

#[cfg(test)]
pub(super) fn execute_res03_with_actual_readback_divergence_for_test(
    divergence: Res03ReadbackDivergence,
) -> Result<ReadbackDivergenceKernelEvidence, TopologyKernelExecutionError> {
    let catalog = C05ProductCatalog::load()
        .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let matrix = catalog.kernel_view();
    let programs =
        DependencyReplanningPrograms::lower(matrix.cases().iter().map(KernelProductCase::program))
            .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let case = matrix
        .cases()
        .iter()
        .find(|case| case.id().as_str() == "RES-03")
        .ok_or_else(|| TopologyKernelExecutionError::Registration("RES-03 is absent".into()))?;
    let program = programs.program("RES-03").ok_or_else(|| {
        TopologyKernelExecutionError::Registration("RES-03 program is absent".into())
    })?;
    let mut suite = register_c05_product_cases()
        .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    suite.res03_capture.borrow_mut().divergence = Some(divergence);
    let requirements = suite.res03_coverage_requirements()?;
    let mut audit = CoverageAudit::new(&suite.registry, requirements);
    let result = suite
        .execute_res03_case_with_divergence(case, program)
        .map(|(receipt, _)| receipt);
    let receipt_minted = result.is_ok();
    let failure = result.as_ref().err().cloned();
    let coverage_admission_rejection = match result {
        Ok(receipt) => audit
            .admit(CoverageSubmission::Receipt(receipt))
            .err()
            .map(|rejection| rejection.kind().clone()),
        Err(_) => audit
            .admit(CoverageSubmission::Claim(CoverageClaim::new(
                product_key("RES-03"),
                product_obligation_id("RES-03"),
            )))
            .err()
            .map(|rejection| rejection.kind().clone()),
    };
    Ok(ReadbackDivergenceKernelEvidence {
        failure,
        receipt_minted,
        coverage_admission_rejection,
    })
}

#[cfg(test)]
pub(super) fn execute_res03_without_prepared_intent_for_test()
-> Result<UnpreparedRes03Evidence, TopologyKernelExecutionError> {
    let mut suite = register_c05_product_cases()
        .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let key = product_key("RES-03");
    let failure = match suite.registry.try_execute(
        &key,
        FixtureExecutionCapabilities::new(ResourceOwner::new("unprepared-res03"), None),
    ) {
        Err(failure) => failure,
        Ok(_) => {
            return Err(TopologyKernelExecutionError::Kernel(
                "unprepared RES-03 entered private control".into(),
            ));
        }
    };
    let failure = match failure.kind() {
        ExecutionFailureKind::PreparationRequired => {
            TopologyKernelExecutionError::PreparationRequired
        }
        other => TopologyKernelExecutionError::Kernel(format!("{other:?}")),
    };
    let requirements = suite.res03_coverage_requirements()?;
    let mut audit = CoverageAudit::new(&suite.registry, requirements);
    let coverage_admission_rejection = audit
        .admit(CoverageSubmission::Claim(CoverageClaim::new(
            key,
            product_obligation_id("RES-03"),
        )))
        .err()
        .map(|rejection| rejection.kind().clone());
    let driver_entered = suite.res03_capture.borrow().entered;
    Ok(UnpreparedRes03Evidence {
        failure,
        driver_entered,
        receipt_minted: false,
        coverage_admission_rejection,
    })
}

pub(super) fn execute_invalid_topology_through_kernel()
-> Result<InvalidTopologyKernelRun, TopologyKernelExecutionError> {
    let catalog = C05ProductCatalog::load()
        .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let matrix = catalog.kernel_view();
    let programs =
        DependencyReplanningPrograms::lower(matrix.cases().iter().map(KernelProductCase::program))
            .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let mut suite = register_c05_product_cases()
        .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let requirements = suite.invalid_topology_coverage_requirements()?;
    let mut audit = CoverageAudit::new(&suite.registry, requirements);
    let mut receipts = Vec::new();
    for case in matrix
        .cases()
        .iter()
        .filter(|case| case.family() == ProductCaseFamily::InvalidTopology)
    {
        let case_id = case.id().as_str();
        let program = programs.program(&case_id).ok_or_else(|| {
            TopologyKernelExecutionError::Registration(format!(
                "missing invalid topology program {case_id}"
            ))
        })?;
        let receipt = suite.execute_invalid_topology_case(case, program, None, None)?;
        let credit = audit
            .admit(CoverageSubmission::Receipt(receipt))
            .map_err(|rejection| {
                TopologyKernelExecutionError::Coverage(format!("{:?}", rejection.kind()))
            })?;
        receipts.push(credit.into_receipt().ok_or_else(|| {
            TopologyKernelExecutionError::Coverage(
                "kernel credit did not retain its authoritative receipt".into(),
            )
        })?);
    }
    Ok(InvalidTopologyKernelRun { receipts })
}

#[cfg(test)]
pub(super) fn execute_invalid_topology_with_divergence_for_test(
    divergence: InvalidTopologyEvidenceDivergence,
) -> Result<(), TopologyKernelExecutionError> {
    let catalog = C05ProductCatalog::load()
        .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let matrix = catalog.kernel_view();
    let programs =
        DependencyReplanningPrograms::lower(matrix.cases().iter().map(KernelProductCase::program))
            .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let case_id = match divergence {
        InvalidTopologyEvidenceDivergence::PartialBatch(
            PartialBatchMutationHalf::ValidDocument,
        ) => "NEG-13",
        InvalidTopologyEvidenceDivergence::PartialBatch(
            PartialBatchMutationHalf::ValidDependency,
        ) => "NEG-14",
        _ => "NEG-04",
    };
    let case = matrix
        .cases()
        .iter()
        .find(|case| case.id().as_str() == case_id)
        .ok_or_else(|| {
            TopologyKernelExecutionError::Registration(format!("{case_id} is absent"))
        })?;
    let program = programs.program(case_id).ok_or_else(|| {
        TopologyKernelExecutionError::Registration(format!("{case_id} program is absent"))
    })?;
    let mut suite = register_c05_product_cases()
        .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    suite
        .execute_invalid_topology_case(case, program, Some(divergence), None)
        .map(|_| ())
}

#[cfg(test)]
pub(super) fn execute_partial_batch_evidence_mutation_for_test()
-> Result<PartialBatchMutationKernelEvidence, TopologyKernelExecutionError> {
    execute_partial_batch_half_evidence_mutation_for_test(PartialBatchMutationHalf::ValidDocument)
}

#[cfg(test)]
pub(super) fn execute_partial_batch_half_evidence_mutation_for_test(
    half: PartialBatchMutationHalf,
) -> Result<PartialBatchMutationKernelEvidence, TopologyKernelExecutionError> {
    let catalog = C05ProductCatalog::load()
        .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let matrix = catalog.kernel_view();
    let programs =
        DependencyReplanningPrograms::lower(matrix.cases().iter().map(KernelProductCase::program))
            .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let case_id = match half {
        PartialBatchMutationHalf::ValidDocument => "NEG-13",
        PartialBatchMutationHalf::ValidDependency => "NEG-14",
    };
    let case = matrix
        .cases()
        .iter()
        .find(|case| case.id().as_str() == case_id)
        .ok_or_else(|| {
            TopologyKernelExecutionError::Registration(format!("{case_id} is absent"))
        })?;
    let program = programs.program(case_id).ok_or_else(|| {
        TopologyKernelExecutionError::Registration(format!("{case_id} program is absent"))
    })?;
    let mut suite = register_c05_product_cases()
        .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let requirements = suite.invalid_topology_coverage_requirements()?;
    let mut audit = CoverageAudit::new(&suite.registry, requirements);
    let driver_capture = Rc::new(RefCell::new(InvalidTopologyEvidenceProbe::default()));
    let outcome = suite.execute_invalid_topology_case(
        case,
        program,
        Some(InvalidTopologyEvidenceDivergence::PartialBatch(half)),
        Some(driver_capture.clone()),
    );
    let mut driver_capture = driver_capture.borrow_mut();
    let genuine_driver = driver_capture.genuine.take().ok_or_else(|| {
        TopologyKernelExecutionError::Runner(
            "partial batch probe captured no genuine evidence".into(),
        )
    })?;
    let mutated_driver = driver_capture.mutated.take().ok_or_else(|| {
        TopologyKernelExecutionError::Runner(
            "partial batch probe captured no mutated evidence".into(),
        )
    })?;
    let (failure, receipt_minted, coverage_admission_rejection) = match outcome {
        Ok(receipt) => {
            let rejection = audit
                .admit(CoverageSubmission::Receipt(receipt))
                .err()
                .map(|rejection| rejection.kind().clone());
            (None, true, rejection)
        }
        Err(failure) => {
            let rejection = match audit.admit(CoverageSubmission::Claim(CoverageClaim::new(
                product_key(case_id),
                product_obligation_id(case_id),
            ))) {
                Err(rejection) => rejection.kind().clone(),
                Ok(_) => {
                    return Err(TopologyKernelExecutionError::Coverage(
                        "a non-receipt coverage claim was admitted".into(),
                    ));
                }
            };
            (Some(failure), false, Some(rejection))
        }
    };
    let coverage_incomplete = audit.finish().expect_err(
        "one partial invalid-topology execution cannot complete the product coverage audit",
    );
    Ok(PartialBatchMutationKernelEvidence {
        failure,
        genuine_driver,
        mutated_driver,
        mutation_provenance: PartialBatchMutationProvenance::new(half),
        receipt_minted,
        coverage_admission_rejection,
        coverage_incomplete,
    })
}

pub(super) fn execute_topology_through_kernel()
-> Result<TopologyKernelRun, TopologyKernelExecutionError> {
    let catalog = C05ProductCatalog::load()
        .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let matrix = catalog.kernel_view();
    let programs =
        DependencyReplanningPrograms::lower(matrix.cases().iter().map(KernelProductCase::program))
            .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let mut suite = register_c05_product_cases()
        .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let requirements = suite.topology_coverage_requirements()?;
    let mut audit = CoverageAudit::new(&suite.registry, requirements);
    let mut receipts = Vec::new();
    for case in matrix
        .cases()
        .iter()
        .filter(|case| case.family() == ProductCaseFamily::Topology)
    {
        let program = programs.program(&case.id().as_str()).ok_or_else(|| {
            TopologyKernelExecutionError::Registration(format!(
                "missing topology program {}",
                case.id().as_str()
            ))
        })?;
        let receipt = suite.execute_topology_case(case, program, None)?;
        let credit = audit
            .admit(CoverageSubmission::Receipt(receipt))
            .map_err(|rejection| {
                TopologyKernelExecutionError::Coverage(format!("{:?}", rejection.kind()))
            })?;
        receipts.push(credit.into_receipt().ok_or_else(|| {
            TopologyKernelExecutionError::Coverage(
                "kernel credit did not retain its authoritative receipt".into(),
            )
        })?);
    }
    Ok(TopologyKernelRun { receipts })
}

#[cfg(test)]
pub(super) fn execute_topology_before_preparation_for_test()
-> Result<UnpreparedTopologyEvidence, TopologyKernelExecutionError> {
    let catalog = C05ProductCatalog::load()
        .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let matrix = catalog.kernel_view();
    let programs =
        DependencyReplanningPrograms::lower(matrix.cases().iter().map(KernelProductCase::program))
            .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let case = matrix
        .cases()
        .iter()
        .find(|case| case.id().as_str() == "TOP-01")
        .ok_or_else(|| TopologyKernelExecutionError::Registration("TOP-01 is absent".into()))?;
    let program = programs.program("TOP-01").ok_or_else(|| {
        TopologyKernelExecutionError::Registration("TOP-01 program is absent".into())
    })?;
    let mut suite = register_c05_product_cases()
        .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let key = product_key("TOP-01");
    let capture = Rc::new(RefCell::new(TopologyTransportCapture::default()));
    let fixture = FixtureExecutionCapabilities::with_declarative_driver(
        ResourceOwner::new("unprepared-topology"),
        None,
        Box::new(TopologyTransportDriver::new(
            case.program().clone(),
            program.clone(),
            None,
            capture.clone(),
        )),
    );
    let failure = match suite.registry.try_execute(&key, fixture) {
        Err(failure) => failure,
        Ok(_) => {
            return Err(TopologyKernelExecutionError::Kernel(
                "an unprepared topology case entered transport".into(),
            ));
        }
    };
    match failure.kind() {
        ExecutionFailureKind::PreparationRequired => Ok(()),
        other => Err(TopologyKernelExecutionError::Kernel(format!("{other:?}"))),
    }?;
    let capture = capture.borrow();
    Ok(UnpreparedTopologyEvidence {
        failure: TopologyKernelExecutionError::PreparationRequired,
        transport_entered: capture.transport_entered,
        public_operations: capture
            .outcome
            .as_ref()
            .and_then(|outcome| outcome.as_ref().ok())
            .map(|evidence| evidence.operation_trace().to_vec())
            .unwrap_or_default(),
    })
}

#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct UnpreparedTopologyEvidence {
    pub(super) failure: TopologyKernelExecutionError,
    pub(super) transport_entered: bool,
    pub(super) public_operations: Vec<String>,
}

#[cfg(test)]
pub(super) fn execute_topology_with_divergence_for_test(
    divergence: TopologyEvidenceDivergence,
) -> Result<(), TopologyKernelExecutionError> {
    let catalog = C05ProductCatalog::load()
        .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let matrix = catalog.kernel_view();
    let programs =
        DependencyReplanningPrograms::lower(matrix.cases().iter().map(KernelProductCase::program))
            .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let case = matrix
        .cases()
        .iter()
        .find(|case| case.id().as_str() == "TOP-01")
        .ok_or_else(|| TopologyKernelExecutionError::Registration("TOP-01 is absent".into()))?;
    let program = programs.program("TOP-01").ok_or_else(|| {
        TopologyKernelExecutionError::Registration("TOP-01 program is absent".into())
    })?;
    let mut suite = register_c05_product_cases()
        .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    suite
        .execute_topology_case(case, program, Some(divergence))
        .map(|_| ())
}

#[cfg(test)]
pub(super) fn probe_divergent_program_after_expectation_selection_for_test()
-> Result<DivergentProgramOracleProbe, TopologyKernelExecutionError> {
    let catalog = C05ProductCatalog::load()
        .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let matrix = catalog.kernel_view();
    let programs =
        DependencyReplanningPrograms::lower(matrix.cases().iter().map(KernelProductCase::program))
            .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let independent_expectations = independent_expectation_records(matrix)
        .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let case = matrix
        .cases()
        .iter()
        .find(|case| case.id().as_str() == "TOP-01")
        .ok_or_else(|| TopologyKernelExecutionError::Registration("TOP-01 is absent".into()))?;
    let selected_program = programs.program("TOP-01").ok_or_else(|| {
        TopologyKernelExecutionError::Registration("TOP-01 program is absent".into())
    })?;
    let divergent_source = programs.program("TOP-02").ok_or_else(|| {
        TopologyKernelExecutionError::Registration("TOP-02 program is absent".into())
    })?;
    let divergent_program = selected_program.with_execution_from_for_test(divergent_source);
    let mut suite = register_c05_product_cases()
        .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let key = product_key("TOP-01");
    let selected = suite
        .topology_expectations
        .get(&key)
        .cloned()
        .ok_or_else(|| {
            TopologyKernelExecutionError::Registration("TOP-01 expectation is absent".into())
        })?;
    let independent_expectation = independent_expectations.get(&case.id()).ok_or_else(|| {
        TopologyKernelExecutionError::Registration(
            "TOP-01 independent expectation is absent".into(),
        )
    })?;
    let reselected =
        prepare_topology_kernel_expectation(case.expectation(), independent_expectation)
            .map_err(|error| TopologyKernelExecutionError::Runner(format!("{error:?}")))?;
    let requirements = suite.topology_coverage_requirements()?;
    let mut audit = CoverageAudit::new(&suite.registry, requirements);
    let result = suite.execute_topology_case(case, &divergent_program, None);
    let receipt_minted = result.is_ok();
    let failure = result.as_ref().err().cloned();
    let coverage_admission_rejection = match result {
        Ok(receipt) => audit
            .admit(CoverageSubmission::Receipt(receipt))
            .err()
            .map(|rejection| rejection.kind().clone()),
        Err(_) => audit
            .admit(CoverageSubmission::Claim(CoverageClaim::new(
                key,
                product_obligation_id("TOP-01"),
            )))
            .err()
            .map(|rejection| rejection.kind().clone()),
    };
    Ok(DivergentProgramOracleProbe {
        selected_raw_result: selected.raw_result().into(),
        selected_public_readback: selected.public_post_readback().into(),
        reselected_raw_result: reselected.raw_result().into(),
        reselected_public_readback: reselected.public_post_readback().into(),
        failure,
        receipt_minted,
        coverage_admission_rejection,
    })
}

pub(super) const SCENARIO_ID: &str = "replanning-dependency-topology";
pub(super) const P04_C07_C05_KERNEL_REPORT_SHA256: &str =
    "sha256:e3ab2ec013174d6b4d7dd3f35dd936c977c76d318b6452ce737b7f02498a038f";
pub(super) const RES03_EXCEPTION_JUSTIFICATION: &str =
    "force a private before-commit interruption and capture its failure artifact";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DriverEvidenceAuthority {
    ActualTransportAndReadbackOnly,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ProductDriverRegistration {
    Declarative,
    Exceptional {
        capability: ExceptionalCapability,
        justification: Box<str>,
        evidence_authority: DriverEvidenceAuthority,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ProductRegistration {
    case_id: Box<str>,
    driver: ProductDriverRegistration,
    registered_cleanup_resources: BTreeSet<FixtureResource>,
}

impl ProductRegistration {
    pub(super) fn case_id(&self) -> &str {
        &self.case_id
    }

    pub(super) fn driver(&self) -> &ProductDriverRegistration {
        &self.driver
    }

    pub(super) fn registered_cleanup_resources(&self) -> &BTreeSet<FixtureResource> {
        &self.registered_cleanup_resources
    }
}

pub(super) struct DependencyTopologyKernel {
    registry: CaseRegistry,
    registrations: Vec<ProductRegistration>,
    topology_expectations: BTreeMap<CaseKey, PreparedTopologyKernelExpectation>,
    invalid_topology_expectations: BTreeMap<CaseKey, PreparedInvalidTopologyKernelExpectation>,
    replanning_expectations: BTreeMap<CaseKey, PreparedReplanningKernelExpectation>,
    res03_expectation: Option<PreparedRes03KernelExpectation>,
    res03_capture: Rc<RefCell<Res03TransportCapture>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ProductRegistrationError {
    Catalog(ProductCatalogError),
    Program(ProgramCatalogError),
    Registry(RegistryError),
    Topology(TopologyExecutionError),
}

#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProductBindingFault {
    DuplicateExpectation,
    MissingDriver,
}

#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ProductBindingBoundaryProbe {
    duplicate_error: ProductRegistrationError,
    missing_error: ProductRegistrationError,
}

#[cfg(test)]
impl ProductBindingBoundaryProbe {
    pub(super) const fn duplicate_error(&self) -> &ProductRegistrationError {
        &self.duplicate_error
    }

    pub(super) const fn missing_error(&self) -> &ProductRegistrationError {
        &self.missing_error
    }
}

impl From<ProductCatalogError> for ProductRegistrationError {
    fn from(value: ProductCatalogError) -> Self {
        Self::Catalog(value)
    }
}

impl From<ProgramCatalogError> for ProductRegistrationError {
    fn from(value: ProgramCatalogError) -> Self {
        Self::Program(value)
    }
}

impl From<RegistryError> for ProductRegistrationError {
    fn from(value: RegistryError) -> Self {
        Self::Registry(value)
    }
}

impl From<TopologyExecutionError> for ProductRegistrationError {
    fn from(value: TopologyExecutionError) -> Self {
        Self::Topology(value)
    }
}

impl DependencyTopologyKernel {
    pub(super) fn product_registrations(&self) -> &[ProductRegistration] {
        &self.registrations
    }

    pub(super) fn registration(&self, case_id: &str) -> Option<&ProductRegistration> {
        self.registrations
            .iter()
            .find(|registration| registration.case_id() == case_id)
    }

    pub(super) fn try_admit_execution(&self, key: &CaseKey) -> Result<(), KernelError> {
        self.registry.try_admit_execution(key).map(|_| ())
    }

    pub(super) fn reject_non_receipt_credit(&self, key: CaseKey) -> CoverageRejectionKind {
        let mut audit = CoverageAudit::new(&self.registry, Vec::new());
        match audit.admit(CoverageSubmission::Claim(CoverageClaim::new(
            key,
            CoverageObligation::new("coordination-row")
                .expect("stable non-product obligation label"),
        ))) {
            Err(rejection) => rejection.kind().clone(),
            Ok(_) => panic!("a claim without a kernel receipt earned credit"),
        }
    }

    fn topology_coverage_requirements(
        &self,
    ) -> Result<Vec<CoverageRequirement>, TopologyKernelExecutionError> {
        self.topology_expectations
            .iter()
            .map(|(key, expectation)| {
                let operation = expectation.operation_trace().first().ok_or_else(|| {
                    TopologyKernelExecutionError::Coverage(format!(
                        "{} has no executed public operation requirement",
                        key.case_id().as_str()
                    ))
                })?;
                Ok(CoverageRequirement::new(
                    product_obligation_id(key.case_id().as_str()),
                    product_family(ProductCaseFamily::Topology),
                    RawDriverResult::new(expectation.raw_result()),
                    operation,
                    NormalizedPublicPreState::new(expectation.public_pre_readback()),
                    NormalizedPublicReadback::new(expectation.public_post_readback()),
                    PublicReadbackRequest::new(expectation.readback_request()),
                )
                .with_required_readback(expectation.required_readback()))
            })
            .collect()
    }

    fn invalid_topology_coverage_requirements(
        &self,
    ) -> Result<Vec<CoverageRequirement>, TopologyKernelExecutionError> {
        self.invalid_topology_expectations
            .iter()
            .map(|(key, expectation)| {
                let operation = expectation.operation_trace().first().ok_or_else(|| {
                    TopologyKernelExecutionError::Coverage(format!(
                        "{} has no executed public operation requirement",
                        key.case_id().as_str()
                    ))
                })?;
                Ok(CoverageRequirement::new(
                    product_obligation_id(key.case_id().as_str()),
                    product_family(ProductCaseFamily::InvalidTopology),
                    RawDriverResult::new(expectation.raw_result()),
                    operation,
                    NormalizedPublicPreState::new(expectation.public_pre_readback()),
                    NormalizedPublicReadback::new(expectation.public_post_readback()),
                    PublicReadbackRequest::new(expectation.readback_request()),
                )
                .with_required_readback(expectation.required_readback()))
            })
            .collect()
    }

    fn replanning_coverage_requirements(
        &self,
    ) -> Result<Vec<CoverageRequirement>, TopologyKernelExecutionError> {
        self.replanning_expectations
            .iter()
            .map(|(key, expectation)| {
                let operation = expectation.operation_trace().first().ok_or_else(|| {
                    TopologyKernelExecutionError::Coverage(format!(
                        "{} has no replanning operation requirement",
                        key.case_id().as_str()
                    ))
                })?;
                Ok(CoverageRequirement::new(
                    product_obligation_id(key.case_id().as_str()),
                    product_family(ProductCaseFamily::Replanning),
                    RawDriverResult::new(expectation.raw_result()),
                    operation,
                    NormalizedPublicPreState::new(expectation.public_pre_readback()),
                    NormalizedPublicReadback::new(expectation.public_post_readback()),
                    PublicReadbackRequest::new(expectation.readback_request()),
                )
                .with_required_readback(expectation.required_readback()))
            })
            .collect()
    }

    fn res03_coverage_requirements(
        &self,
    ) -> Result<Vec<CoverageRequirement>, TopologyKernelExecutionError> {
        let expectation = self.res03_expectation.as_ref().ok_or_else(|| {
            TopologyKernelExecutionError::Coverage("RES-03 expectation is absent".into())
        })?;
        let operation = expectation.operation_trace().first().ok_or_else(|| {
            TopologyKernelExecutionError::Coverage(
                "RES-03 has no interruption operation requirement".into(),
            )
        })?;
        Ok(vec![
            CoverageRequirement::new(
                product_obligation_id("RES-03"),
                product_family(ProductCaseFamily::Resumption),
                RawDriverResult::new(expectation.raw_result()),
                operation,
                NormalizedPublicPreState::new(expectation.public_pre_readback()),
                NormalizedPublicReadback::new(expectation.public_post_readback()),
                PublicReadbackRequest::new(expectation.readback_request()),
            )
            .with_required_readback(expectation.required_readback()),
        ])
    }

    fn all_product_coverage_requirements(
        &self,
    ) -> Result<Vec<CoverageRequirement>, TopologyKernelExecutionError> {
        let mut requirements = self.topology_coverage_requirements()?;
        requirements.extend(self.invalid_topology_coverage_requirements()?);
        requirements.extend(self.replanning_coverage_requirements()?);
        requirements.extend(self.res03_coverage_requirements()?);
        Ok(requirements)
    }

    fn execute_replanning_case(
        &mut self,
        case: &KernelProductCase,
        program: &super::dependency_replanning_program::ValidatedPublicProgram,
    ) -> Result<AuthoritativeCaseReceipt, TopologyKernelExecutionError> {
        self.execute_replanning_case_with_options(case, program, None)
    }

    fn execute_replanning_case_with_options(
        &mut self,
        case: &KernelProductCase,
        program: &super::dependency_replanning_program::ValidatedPublicProgram,
        divergence: Option<ReplanningReadbackDivergence>,
    ) -> Result<AuthoritativeCaseReceipt, TopologyKernelExecutionError> {
        let key = product_key(&case.id().as_str());
        let expectation = self
            .replanning_expectations
            .get(&key)
            .cloned()
            .ok_or_else(|| {
                TopologyKernelExecutionError::Registration(format!(
                    "{} has no prepared replanning intent",
                    case.id().as_str()
                ))
            })?;
        let prepared = self
            .registry
            .prepare(
                &key,
                PreparationInputs::new(
                    FixtureFacts::new("real isolated stdio replanning fixture"),
                    NormalizedPublicPreState::new(expectation.public_pre_readback()),
                    IndependentOracleState::new(expectation.public_post_readback()),
                ),
            )
            .map_err(|error| TopologyKernelExecutionError::Kernel(format!("{error:?}")))?;
        let resources = BTreeSet::from([
            FixtureResource::new("stdio-runtime"),
            FixtureResource::new("turso-database"),
        ]);
        let capture = Rc::new(RefCell::new(ReplanningTransportCapture::default()));
        let fixture = FixtureExecutionCapabilities::with_declarative_driver(
            ResourceOwner::new("replanning-stdio-fixture"),
            None,
            Box::new(ReplanningTransportDriver::new(
                case.program().clone(),
                program.clone(),
                divergence,
                capture.clone(),
            )),
        )
        .with_resources(resources.clone());
        let executed = prepared
            .admit_execution()
            .execute_for_key(&key, fixture)
            .map_err(|failure| {
                TopologyKernelExecutionError::Kernel(format!("{:?}", failure.kind()))
            })?;
        let evidence = capture
            .borrow_mut()
            .outcome
            .take()
            .ok_or_else(|| {
                TopologyKernelExecutionError::Runner(
                    "admitted replanning driver returned no transport evidence".into(),
                )
            })?
            .map_err(|error| TopologyKernelExecutionError::Runner(format!("{error:?}")))?;
        if evidence.operation_trace() != expectation.operation_trace() {
            return Err(TopologyKernelExecutionError::OperationTraceDivergence);
        }
        if evidence.raw_result() != expectation.raw_result() {
            return Err(TopologyKernelExecutionError::RawResultDivergence);
        }
        let compared = executed.compare().map_err(|failure| match failure.kind() {
            ComparisonFailureKind::RawResult => TopologyKernelExecutionError::RawResultDivergence,
            ComparisonFailureKind::PublicReadback => {
                TopologyKernelExecutionError::PublicReadbackDivergence
            }
            ComparisonFailureKind::Interruption => {
                TopologyKernelExecutionError::InterruptionDivergence
            }
        })?;
        let cleanup = evidence.cleanup();
        let closed = cleanup.spawned_processes == 0 && cleanup.database_residue == 0;
        compared
            .begin_cleanup()
            .close(CleanupObservation::new(
                if closed {
                    resources.clone()
                } else {
                    Default::default()
                },
                if !closed {
                    resources
                } else {
                    Default::default()
                },
                false,
            ))
            .map_err(|failure| {
                TopologyKernelExecutionError::Cleanup(format!("{:?}", failure.kind()))
            })
            .map(|closed| closed.mint_receipt())
    }

    fn execute_res03_case(
        &mut self,
        case: &KernelProductCase,
        program: &super::dependency_replanning_program::ValidatedPublicProgram,
    ) -> Result<(AuthoritativeCaseReceipt, Res03KernelDriverEvidence), TopologyKernelExecutionError>
    {
        self.execute_res03_case_with_divergence(case, program)
    }

    fn execute_res03_case_with_divergence(
        &mut self,
        _case: &KernelProductCase,
        _program: &super::dependency_replanning_program::ValidatedPublicProgram,
    ) -> Result<(AuthoritativeCaseReceipt, Res03KernelDriverEvidence), TopologyKernelExecutionError>
    {
        let key = product_key("RES-03");
        let expectation = self.res03_expectation.clone().ok_or_else(|| {
            TopologyKernelExecutionError::Registration(
                "RES-03 has no prepared interruption intent".into(),
            )
        })?;
        let prepared = self
            .registry
            .prepare(
                &key,
                PreparationInputs::new(
                    FixtureFacts::new("isolated RES-03 private interruption fixture"),
                    NormalizedPublicPreState::new(expectation.public_pre_readback()),
                    IndependentOracleState::new(expectation.public_post_readback()),
                ),
            )
            .map_err(|error| TopologyKernelExecutionError::Kernel(format!("{error:?}")))?;
        let resources = BTreeSet::from([
            FixtureResource::new("private-process"),
            FixtureResource::new("process-reaper"),
            FixtureResource::new("fixture-root"),
            FixtureResource::new("turso-database"),
        ]);
        let fixture = FixtureExecutionCapabilities::new(
            ResourceOwner::new("res03-private-interruption-fixture"),
            None,
        )
        .with_resources(resources.clone());
        let executed = prepared
            .admit_execution()
            .execute_for_key(&key, fixture)
            .map_err(|failure| {
                TopologyKernelExecutionError::Kernel(format!("{:?}", failure.kind()))
            })?;
        let evidence = self
            .res03_capture
            .borrow_mut()
            .outcome
            .take()
            .ok_or_else(|| {
                TopologyKernelExecutionError::Runner(
                    "private interruption driver returned no actual evidence".into(),
                )
            })?
            .map_err(|error| TopologyKernelExecutionError::Runner(format!("{error:?}")))?;
        if evidence.operation_trace() != expectation.operation_trace() {
            return Err(TopologyKernelExecutionError::OperationTraceDivergence);
        }
        if evidence.raw_result() != expectation.raw_result() {
            return Err(TopologyKernelExecutionError::RawResultDivergence);
        }
        if evidence.failure_code() != "backend_error"
            || !evidence.failure_retryable()
            || evidence.failure_interruption() != "before_commit"
            || evidence.retry_planning_event_delta() != 1
            || evidence.retry_role_event_delta() != 1
            || evidence
                .retry_public_readback()
                .pointer("/scope/lifecycle_stage")
                .and_then(serde_json::Value::as_str)
                != Some("planning_review")
            || evidence
                .retry_public_readback()
                .pointer("/scope/planning/candidate")
                .is_none_or(serde_json::Value::is_null)
        {
            return Err(TopologyKernelExecutionError::Runner(format!(
                "RES-03 artifact divergence: expected pre={} post={} request={}; actual pre={} post={} request={} failure={}/{}/{} durable_pre={} durable_post={} retry_deltas={}/{} retry_public={} cleanup={:?}",
                expectation.public_pre_readback(),
                expectation.public_post_readback(),
                expectation.readback_request(),
                evidence.public_pre_readback(),
                evidence.public_post_readback(),
                evidence.readback_request(),
                evidence.failure_code(),
                evidence.failure_retryable(),
                evidence.failure_interruption(),
                evidence.durable_pre_state(),
                evidence.durable_post_state(),
                evidence.retry_planning_event_delta(),
                evidence.retry_role_event_delta(),
                evidence.retry_public_readback(),
                evidence.cleanup(),
            )));
        }
        let compared = executed.compare().map_err(|failure| match failure.kind() {
            ComparisonFailureKind::RawResult => TopologyKernelExecutionError::RawResultDivergence,
            ComparisonFailureKind::PublicReadback => {
                TopologyKernelExecutionError::PublicReadbackDivergence
            }
            ComparisonFailureKind::Interruption => {
                TopologyKernelExecutionError::InterruptionDivergence
            }
        })?;
        let cleanup = evidence.cleanup();
        let closed =
            cleanup.live_processes == 0 && !cleanup.pending_reaper && !cleanup.retained_fixture;
        let receipt = compared
            .begin_cleanup()
            .close(CleanupObservation::new(
                if closed {
                    resources.clone()
                } else {
                    Default::default()
                },
                if !closed {
                    resources
                } else {
                    Default::default()
                },
                cleanup.retained_fixture,
            ))
            .map_err(|failure| {
                TopologyKernelExecutionError::Cleanup(format!("{:?}", failure.kind()))
            })?
            .mint_receipt();
        Ok((receipt, evidence))
    }

    fn execute_topology_case(
        &mut self,
        case: &KernelProductCase,
        program: &super::dependency_replanning_program::ValidatedPublicProgram,
        divergence: Option<TopologyEvidenceDivergence>,
    ) -> Result<AuthoritativeCaseReceipt, TopologyKernelExecutionError> {
        let key = product_key(&case.id().as_str());
        let expectation = self.topology_expectations.get(&key).ok_or_else(|| {
            TopologyKernelExecutionError::Registration(format!(
                "{} has no prepared topology intent",
                case.id().as_str()
            ))
        })?;
        let prepared = self
            .registry
            .prepare(
                &key,
                PreparationInputs::new(
                    FixtureFacts::new("real isolated stdio topology fixture"),
                    NormalizedPublicPreState::new(expectation.public_pre_readback()),
                    IndependentOracleState::new(expectation.public_post_readback()),
                ),
            )
            .map_err(|error| TopologyKernelExecutionError::Kernel(format!("{error:?}")))?;

        let resources = BTreeSet::from([
            FixtureResource::new("stdio-runtime"),
            FixtureResource::new("turso-database"),
        ]);
        let capture = Rc::new(RefCell::new(TopologyTransportCapture::default()));
        let fixture = FixtureExecutionCapabilities::with_declarative_driver(
            ResourceOwner::new("topology-stdio-fixture"),
            None,
            Box::new(TopologyTransportDriver::new(
                case.program().clone(),
                program.clone(),
                divergence,
                capture.clone(),
            )),
        )
        .with_resources(resources.clone());
        let executed = prepared
            .admit_execution()
            .execute_for_key(&key, fixture)
            .map_err(|failure| {
                TopologyKernelExecutionError::Kernel(format!("{:?}", failure.kind()))
            })?;
        let evidence = capture
            .borrow_mut()
            .outcome
            .take()
            .ok_or_else(|| {
                TopologyKernelExecutionError::Runner(
                    "admitted topology driver returned no transport evidence".into(),
                )
            })?
            .map_err(|error| TopologyKernelExecutionError::Runner(format!("{error:?}")))?;
        if evidence.operation_trace() != expectation.operation_trace() {
            return Err(TopologyKernelExecutionError::OperationTraceDivergence);
        }
        if evidence.raw_result() != expectation.raw_result() {
            return Err(TopologyKernelExecutionError::RawResultDivergence);
        }
        if evidence.public_pre_readback() != expectation.public_pre_readback()
            || evidence.public_post_readback() != expectation.public_post_readback()
        {
            return Err(TopologyKernelExecutionError::PublicReadbackDivergence);
        }
        let compared = executed.compare().map_err(|failure| match failure.kind() {
            ComparisonFailureKind::RawResult => TopologyKernelExecutionError::RawResultDivergence,
            ComparisonFailureKind::PublicReadback => {
                TopologyKernelExecutionError::PublicReadbackDivergence
            }
            ComparisonFailureKind::Interruption => {
                TopologyKernelExecutionError::InterruptionDivergence
            }
        })?;
        let cleanup = evidence.cleanup();
        let (closed_resources, residual_resources) =
            if cleanup.spawned_processes == 0 && cleanup.database_residue == 0 {
                (resources, BTreeSet::new())
            } else {
                let mut residual = BTreeSet::new();
                if cleanup.spawned_processes != 0 {
                    residual.insert(FixtureResource::new("stdio-runtime"));
                }
                if cleanup.database_residue != 0 {
                    residual.insert(FixtureResource::new("turso-database"));
                }
                (BTreeSet::new(), residual)
            };
        compared
            .begin_cleanup()
            .close(CleanupObservation::new(
                closed_resources,
                residual_resources,
                false,
            ))
            .map_err(|failure| {
                TopologyKernelExecutionError::Cleanup(format!("{:?}", failure.kind()))
            })
            .map(|closed| closed.mint_receipt())
    }

    fn execute_invalid_topology_case(
        &mut self,
        case: &KernelProductCase,
        program: &super::dependency_replanning_program::ValidatedPublicProgram,
        divergence: Option<InvalidTopologyEvidenceDivergence>,
        evidence_probe: Option<Rc<RefCell<InvalidTopologyEvidenceProbe>>>,
    ) -> Result<AuthoritativeCaseReceipt, TopologyKernelExecutionError> {
        let key = product_key(&case.id().as_str());
        let expectation = self
            .invalid_topology_expectations
            .get(&key)
            .ok_or_else(|| {
                TopologyKernelExecutionError::Registration(format!(
                    "{} has no prepared invalid topology intent",
                    case.id().as_str()
                ))
            })?;
        let prepared = self
            .registry
            .prepare(
                &key,
                PreparationInputs::new(
                    FixtureFacts::new("real isolated stdio invalid topology fixture"),
                    NormalizedPublicPreState::new(expectation.public_pre_readback()),
                    IndependentOracleState::new(expectation.public_post_readback()),
                ),
            )
            .map_err(|error| TopologyKernelExecutionError::Kernel(format!("{error:?}")))?;

        let resources = BTreeSet::from([
            FixtureResource::new("stdio-runtime"),
            FixtureResource::new("turso-database"),
        ]);
        let capture = Rc::new(RefCell::new(InvalidTopologyTransportCapture::default()));
        let fixture = FixtureExecutionCapabilities::with_declarative_driver(
            ResourceOwner::new("invalid-topology-stdio-fixture"),
            None,
            Box::new(InvalidTopologyTransportDriver::new(
                case.program().clone(),
                program.clone(),
                divergence,
                capture.clone(),
            )),
        )
        .with_resources(resources.clone());
        let executed = prepared
            .admit_execution()
            .execute_for_key(&key, fixture)
            .map_err(|failure| {
                TopologyKernelExecutionError::Kernel(format!("{:?}", failure.kind()))
            })?;
        let mut capture = capture.borrow_mut();
        let genuine_evidence = capture.genuine.take().ok_or_else(|| {
            TopologyKernelExecutionError::Runner(
                "admitted invalid topology driver retained no genuine transport evidence".into(),
            )
        })?;
        let evidence = capture
            .outcome
            .take()
            .ok_or_else(|| {
                TopologyKernelExecutionError::Runner(
                    "admitted invalid topology driver returned no transport evidence".into(),
                )
            })?
            .map_err(|error| TopologyKernelExecutionError::Runner(format!("{error:?}")))?;
        if let Some(probe) = evidence_probe {
            let mut probe = probe.borrow_mut();
            probe.genuine = Some(genuine_evidence);
            probe.mutated = Some(evidence.clone());
        }
        if evidence.operation_trace() != expectation.operation_trace() {
            return Err(TopologyKernelExecutionError::OperationTraceDivergence);
        }
        if evidence.raw_result() != expectation.raw_result() {
            return Err(TopologyKernelExecutionError::RawResultDivergence);
        }
        if evidence.public_pre_readback() != expectation.public_pre_readback()
            || evidence.public_post_readback() != expectation.public_post_readback()
        {
            return Err(TopologyKernelExecutionError::PublicReadbackDivergence);
        }
        let compared = executed.compare().map_err(|failure| match failure.kind() {
            ComparisonFailureKind::RawResult => TopologyKernelExecutionError::RawResultDivergence,
            ComparisonFailureKind::PublicReadback => {
                TopologyKernelExecutionError::PublicReadbackDivergence
            }
            ComparisonFailureKind::Interruption => {
                TopologyKernelExecutionError::InterruptionDivergence
            }
        })?;
        let cleanup = evidence.cleanup();
        let (closed_resources, residual_resources) =
            if cleanup.spawned_processes == 0 && cleanup.database_residue == 0 {
                (resources, BTreeSet::new())
            } else {
                let mut residual = BTreeSet::new();
                if cleanup.spawned_processes != 0 {
                    residual.insert(FixtureResource::new("stdio-runtime"));
                }
                if cleanup.database_residue != 0 {
                    residual.insert(FixtureResource::new("turso-database"));
                }
                (BTreeSet::new(), residual)
            };
        compared
            .begin_cleanup()
            .close(CleanupObservation::new(
                closed_resources,
                residual_resources,
                false,
            ))
            .map_err(|failure| {
                TopologyKernelExecutionError::Cleanup(format!("{:?}", failure.kind()))
            })
            .map(|closed| closed.mint_receipt())
    }
}

pub(super) fn register_c05_product_cases()
-> Result<DependencyTopologyKernel, ProductRegistrationError> {
    let catalog = C05ProductCatalog::load()?;
    register_c05_product_cases_from_catalog(catalog.kernel_view(), None)
}

fn register_c05_product_cases_from_catalog(
    catalog: KernelProductCatalog<'_>,
    binding_fault: Option<ProductBindingFault>,
) -> Result<DependencyTopologyKernel, ProductRegistrationError> {
    let programs = DependencyReplanningPrograms::lower(
        catalog.cases().iter().map(KernelProductCase::program),
    )?;
    let independent_expectations = independent_expectation_records(catalog)?;
    let scenario_id = ScenarioId::new(SCENARIO_ID).expect("stable scenario ID");
    let known_obligations = product_obligations(catalog);
    let mut case_registrations = Vec::new();
    let mut expectation_bindings = Vec::new();
    let mut driver_bindings = Vec::new();
    let mut registrations = Vec::new();
    let mut topology_expectations = BTreeMap::new();
    let mut invalid_topology_expectations = BTreeMap::new();
    let mut replanning_expectations = BTreeMap::new();
    let mut res03_expectation = None;
    let res03_capture = Rc::new(RefCell::new(Res03TransportCapture::default()));

    for row in catalog.cases() {
        let case_id = row.id().as_str();
        let key = CaseKey::new(
            scenario_id.clone(),
            KernelCaseId::new(&case_id).expect("validated matrix case ID"),
        );
        let family = product_family(row.family());
        let obligation = product_obligation(row);
        let metadata = CaseMetadata::new(
            MinimumTier::Comprehensive,
            Platform::All,
            family,
            ReproductionSelector::new(&format!(
                "SURGEIST_CONFORMANCE_SCENARIO={SCENARIO_ID} cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture # {case_id}"
            ))
            .expect("stable product reproduction selector"),
            BTreeSet::from([obligation]),
        )
        .expect("product registration has one known obligation");
        case_registrations.push(CaseRegistration::new(
            key.clone(),
            semantic_definition(row),
            metadata,
        ));
        let program = programs
            .program(&case_id)
            .expect("validated product row has one declarative program");
        let independent_expectation = independent_expectations.get(&row.id()).ok_or_else(|| {
            ProductRegistrationError::Topology(TopologyExecutionError::Oracle(format!(
                "missing independent expectation {case_id}"
            )))
        })?;
        let topology_expectation = (row.family() == ProductCaseFamily::Topology)
            .then(|| {
                prepare_topology_kernel_expectation(row.expectation(), independent_expectation)
            })
            .transpose()?;
        let invalid_topology_expectation = (row.family() == ProductCaseFamily::InvalidTopology)
            .then(|| {
                prepare_invalid_topology_kernel_expectation(
                    row.expectation(),
                    independent_expectation,
                )
            })
            .transpose()?;
        let replanning_expectation = (row.family() == ProductCaseFamily::Replanning)
            .then(|| {
                prepare_replanning_kernel_expectation(row.expectation(), independent_expectation)
            })
            .transpose()?;
        let row_res03_expectation = (row.family() == ProductCaseFamily::Resumption)
            .then(|| prepare_res03_kernel_expectation(row.expectation(), independent_expectation))
            .transpose()?;
        expectation_bindings.push(ExpectationBinding::new(
            key.clone(),
            Box::new(IndependentProductExpectationProvider::new(
                topology_expectation.clone(),
                invalid_topology_expectation.clone(),
                replanning_expectation.clone(),
                row_res03_expectation.clone(),
            )),
        ));
        if binding_fault == Some(ProductBindingFault::DuplicateExpectation) && case_id == "TOP-01" {
            expectation_bindings.push(ExpectationBinding::new(
                key.clone(),
                Box::new(IndependentProductExpectationProvider::new(
                    topology_expectation.clone(),
                    invalid_topology_expectation.clone(),
                    replanning_expectation.clone(),
                    row_res03_expectation.clone(),
                )),
            ));
        }
        if let Some(expectation) = topology_expectation {
            topology_expectations.insert(key.clone(), expectation);
        }
        if let Some(expectation) = invalid_topology_expectation {
            invalid_topology_expectations.insert(key.clone(), expectation);
        }
        if let Some(expectation) = replanning_expectation {
            replanning_expectations.insert(key.clone(), expectation);
        }
        if let Some(expectation) = row_res03_expectation {
            res03_expectation = Some(expectation);
        }
        let driver = if row.family() == ProductCaseFamily::Resumption {
            driver_bindings.push(DriverBindingDraft::exceptional(
                key,
                Some(ExceptionalCapability::PrivateInterruption),
                Some(RES03_EXCEPTION_JUSTIFICATION.to_owned()),
                Some(Box::new(Res03InterruptionDriver::new(
                    res03_capture.clone(),
                    Res03PrivateControl::new(program.token(), program.readback_operation().tool()),
                ))),
            ));
            ProductDriverRegistration::Exceptional {
                capability: ExceptionalCapability::PrivateInterruption,
                justification: RES03_EXCEPTION_JUSTIFICATION.into(),
                evidence_authority: DriverEvidenceAuthority::ActualTransportAndReadbackOnly,
            }
        } else {
            let operations = program
                .operations()
                .map(|operation| operation.tool())
                .collect::<Vec<_>>();
            driver_bindings.push(DriverBindingDraft::ordinary(
                key,
                DeclarativeProgram::new(&operations),
            ));
            ProductDriverRegistration::Declarative
        };
        registrations.push(ProductRegistration {
            case_id: case_id.into(),
            registered_cleanup_resources: match &driver {
                ProductDriverRegistration::Declarative => BTreeSet::from([
                    FixtureResource::new("stdio-runtime"),
                    FixtureResource::new("turso-database"),
                ]),
                ProductDriverRegistration::Exceptional {
                    capability: ExceptionalCapability::PrivateInterruption,
                    ..
                } => BTreeSet::from([
                    FixtureResource::new("private-process"),
                    FixtureResource::new("process-reaper"),
                    FixtureResource::new("fixture-root"),
                    FixtureResource::new("turso-database"),
                ]),
                ProductDriverRegistration::Exceptional { capability, .. } => {
                    unreachable!("unsupported C05 exceptional capability: {capability:?}")
                }
            },
            driver,
        });
    }

    if binding_fault == Some(ProductBindingFault::MissingDriver) {
        driver_bindings.pop();
    }

    let registry = CaseRegistry::validate(
        known_obligations,
        case_registrations,
        expectation_bindings,
        driver_bindings,
    )?;
    Ok(DependencyTopologyKernel {
        registry,
        registrations,
        topology_expectations,
        invalid_topology_expectations,
        replanning_expectations,
        res03_expectation,
        res03_capture,
    })
}

#[cfg(test)]
pub(super) fn probe_duplicate_and_missing_product_bindings_before_transport()
-> Result<ProductBindingBoundaryProbe, ProductRegistrationError> {
    let duplicate_catalog = C05ProductCatalog::load()?;
    let duplicate_error = register_c05_product_cases_from_catalog(
        duplicate_catalog.kernel_view(),
        Some(ProductBindingFault::DuplicateExpectation),
    )
    .err()
    .expect("duplicate expectation binding must be rejected");
    let missing_catalog = C05ProductCatalog::load()?;
    let missing_error = register_c05_product_cases_from_catalog(
        missing_catalog.kernel_view(),
        Some(ProductBindingFault::MissingDriver),
    )
    .err()
    .expect("missing driver binding must be rejected");
    Ok(ProductBindingBoundaryProbe {
        duplicate_error,
        missing_error,
    })
}

fn independent_expectation_records(
    catalog: KernelProductCatalog<'_>,
) -> Result<
    BTreeMap<super::dependency_topology_model::CaseId, IndependentC05Expectation>,
    ProductRegistrationError,
> {
    use DependencyMutationKind::{Add, Remove};
    use DependencyRequestShape as Shape;
    use ExpectedResult::{CoordinationRejected, RetryableBackendFailure, StaleGeneration, Success};
    use IndependentExpectationSemantics::{InvalidTopology, Replanning, Resumption, Topology};
    use InvalidExpectationFixture::{AcceptedTasks, CandidateReview, Pending};
    use ReplanningExecutionMode::{PublishCandidate, RejectFrozenMutations, RejectNestedCandidate};
    use TaskReference::{Cycle, ForeignOne, Four, One, Three, Two, Unknown};

    let mutation = |kind, target, prerequisite| DependencyMutation {
        kind,
        target,
        prerequisite,
    };
    let typed = vec![
        (
            "TOP-01",
            Success,
            Topology {
                preseed_blocking_edge: false,
                edit_batches: vec![],
                accepted_count: 0,
            },
        ),
        (
            "TOP-02",
            Success,
            Topology {
                preseed_blocking_edge: false,
                edit_batches: vec![vec![mutation(Add, Two, One)]],
                accepted_count: 1,
            },
        ),
        (
            "TOP-03",
            Success,
            Topology {
                preseed_blocking_edge: false,
                edit_batches: vec![vec![mutation(Add, Two, One), mutation(Add, Three, Two)]],
                accepted_count: 2,
            },
        ),
        (
            "TOP-04",
            Success,
            Topology {
                preseed_blocking_edge: false,
                edit_batches: vec![vec![mutation(Add, Three, Two), mutation(Add, Three, One)]],
                accepted_count: 2,
            },
        ),
        (
            "TOP-05",
            Success,
            Topology {
                preseed_blocking_edge: false,
                edit_batches: vec![vec![mutation(Add, Two, One), mutation(Add, Three, One)]],
                accepted_count: 1,
            },
        ),
        (
            "TOP-06",
            Success,
            Topology {
                preseed_blocking_edge: false,
                edit_batches: vec![vec![mutation(Add, Two, One), mutation(Add, Four, Three)]],
                accepted_count: 1,
            },
        ),
        (
            "TOP-07",
            Success,
            Topology {
                preseed_blocking_edge: true,
                edit_batches: vec![vec![mutation(Remove, Two, One)]],
                accepted_count: 0,
            },
        ),
        (
            "TOP-08",
            Success,
            Topology {
                preseed_blocking_edge: false,
                edit_batches: vec![
                    vec![mutation(Add, Two, One)],
                    vec![mutation(Remove, Two, One)],
                ],
                accepted_count: 0,
            },
        ),
        (
            "TOP-09",
            Success,
            Topology {
                preseed_blocking_edge: false,
                edit_batches: vec![vec![
                    mutation(Add, Four, Three),
                    mutation(Add, Four, One),
                    mutation(Add, Four, Two),
                ]],
                accepted_count: 1,
            },
        ),
        (
            "TOP-10",
            Success,
            Topology {
                preseed_blocking_edge: false,
                edit_batches: vec![],
                accepted_count: 0,
            },
        ),
        (
            "NEG-01",
            Success,
            InvalidTopology {
                shape: Shape::DuplicateAdd,
                seed_edits: vec![],
                edits: vec![mutation(Add, Two, One), mutation(Add, Two, One)],
                fixture: Pending,
            },
        ),
        (
            "NEG-02",
            Success,
            InvalidTopology {
                shape: Shape::RepeatedAdd,
                seed_edits: vec![mutation(Add, Two, One)],
                edits: vec![mutation(Add, Two, One)],
                fixture: Pending,
            },
        ),
        (
            "NEG-03",
            Success,
            InvalidTopology {
                shape: Shape::AbsentRemove,
                seed_edits: vec![],
                edits: vec![mutation(Remove, Two, One)],
                fixture: Pending,
            },
        ),
        (
            "NEG-04",
            CoordinationRejected,
            InvalidTopology {
                shape: Shape::SelfEdge,
                seed_edits: vec![],
                edits: vec![mutation(Add, One, One)],
                fixture: Pending,
            },
        ),
        (
            "NEG-05",
            CoordinationRejected,
            InvalidTopology {
                shape: Shape::TwoNodeCycle,
                seed_edits: vec![mutation(Add, One, Two)],
                edits: vec![mutation(Add, Two, One)],
                fixture: Pending,
            },
        ),
        (
            "NEG-06",
            CoordinationRejected,
            InvalidTopology {
                shape: Shape::LongCycle,
                seed_edits: vec![mutation(Add, One, Two), mutation(Add, Two, Three)],
                edits: vec![mutation(Add, Three, One)],
                fixture: Pending,
            },
        ),
        (
            "NEG-07",
            CoordinationRejected,
            InvalidTopology {
                shape: Shape::UnknownTask,
                seed_edits: vec![],
                edits: vec![mutation(Add, Two, Unknown)],
                fixture: Pending,
            },
        ),
        (
            "NEG-08",
            CoordinationRejected,
            InvalidTopology {
                shape: Shape::NonTask,
                seed_edits: vec![],
                edits: vec![mutation(Add, Two, Cycle)],
                fixture: Pending,
            },
        ),
        (
            "NEG-09",
            CoordinationRejected,
            InvalidTopology {
                shape: Shape::CrossProject,
                seed_edits: vec![],
                edits: vec![mutation(Add, Two, ForeignOne)],
                fixture: Pending,
            },
        ),
        (
            "NEG-10",
            StaleGeneration,
            InvalidTopology {
                shape: Shape::StaleGeneration,
                seed_edits: vec![],
                edits: vec![mutation(Add, Two, One)],
                fixture: Pending,
            },
        ),
        (
            "NEG-11",
            CoordinationRejected,
            InvalidTopology {
                shape: Shape::IneligibleTarget,
                seed_edits: vec![],
                edits: vec![mutation(Add, Two, One)],
                fixture: AcceptedTasks,
            },
        ),
        (
            "NEG-12",
            CoordinationRejected,
            InvalidTopology {
                shape: Shape::CandidateFrozen,
                seed_edits: vec![],
                edits: vec![mutation(Add, Two, One)],
                fixture: CandidateReview,
            },
        ),
        (
            "NEG-13",
            CoordinationRejected,
            InvalidTopology {
                shape: Shape::ValidDocumentWithInvalidDependency,
                seed_edits: vec![],
                edits: vec![mutation(Add, One, One)],
                fixture: Pending,
            },
        ),
        (
            "NEG-14",
            CoordinationRejected,
            InvalidTopology {
                shape: Shape::InvalidDocumentWithValidDependency,
                seed_edits: vec![],
                edits: vec![mutation(Add, Two, One)],
                fixture: Pending,
            },
        ),
        ("RPL-01", Success, Replanning(PublishCandidate)),
        (
            "RPL-02",
            CoordinationRejected,
            Replanning(RejectFrozenMutations),
        ),
        (
            "RPL-03",
            CoordinationRejected,
            Replanning(RejectNestedCandidate),
        ),
        ("RES-03", RetryableBackendFailure, Resumption),
    ];
    let mut records = BTreeMap::new();
    for (id, expected_result, semantics) in typed {
        let case_id =
            super::dependency_topology_model::CaseId::parse(id).expect("typed expectation key");
        let row = catalog.case(&case_id.as_str()).ok_or_else(|| {
            ProductRegistrationError::Topology(TopologyExecutionError::Oracle(format!(
                "product definition {id} is absent"
            )))
        })?;
        if records
            .insert(
                case_id,
                IndependentC05Expectation::new(
                    case_id,
                    expected_result,
                    row.required_readback(),
                    semantics,
                ),
            )
            .is_some()
        {
            return Err(ProductRegistrationError::Topology(
                TopologyExecutionError::Oracle(format!("duplicate independent expectation {id}")),
            ));
        }
    }
    if records.len() != 28 {
        return Err(ProductRegistrationError::Topology(
            TopologyExecutionError::Oracle(format!(
                "expected 28 independent expectations, observed {}",
                records.len()
            )),
        ));
    }
    Ok(records)
}

fn product_obligations(catalog: KernelProductCatalog<'_>) -> BTreeSet<CoverageObligation> {
    catalog.cases().iter().map(product_obligation).collect()
}

fn product_obligation(row: &KernelProductCase) -> CoverageObligation {
    match row.family() {
        ProductCaseFamily::Topology => product_obligation_id(&row.id().as_str()),
        ProductCaseFamily::InvalidTopology => product_obligation_id(&row.id().as_str()),
        ProductCaseFamily::Replanning | ProductCaseFamily::Resumption => {
            product_obligation_id(&row.id().as_str())
        }
    }
}

fn product_obligation_id(case_id: &str) -> CoverageObligation {
    CoverageObligation::new(&format!("c05-{}", case_id.to_ascii_lowercase()))
        .expect("stable product obligation")
}

fn product_family(family: ProductCaseFamily) -> case_kernel::CaseFamily {
    let value = match family {
        ProductCaseFamily::Topology => "topology",
        ProductCaseFamily::InvalidTopology => "invalid-topology",
        ProductCaseFamily::Replanning => "replanning",
        ProductCaseFamily::Resumption => "resumption",
    };
    case_kernel::CaseFamily::new(value).expect("stable product family")
}

fn semantic_definition(row: &KernelProductCase) -> SemanticDefinition {
    SemanticDefinition::new(&format!(
        "{}\t{}\t{}\t{}\t{}\t{:?}",
        row.id().as_str(),
        row.graph_or_transition(),
        row.request(),
        row.precondition(),
        row.required_readback(),
        row.expected_result(),
    ))
}

struct IndependentProductExpectationProvider {
    topology: Option<PreparedTopologyKernelExpectation>,
    invalid_topology: Option<PreparedInvalidTopologyKernelExpectation>,
    replanning: Option<PreparedReplanningKernelExpectation>,
    res03: Option<PreparedRes03KernelExpectation>,
}

impl IndependentProductExpectationProvider {
    fn new(
        topology: Option<PreparedTopologyKernelExpectation>,
        invalid_topology: Option<PreparedInvalidTopologyKernelExpectation>,
        replanning: Option<PreparedReplanningKernelExpectation>,
        res03: Option<PreparedRes03KernelExpectation>,
    ) -> Self {
        Self {
            topology,
            invalid_topology,
            replanning,
            res03,
        }
    }
}

impl case_kernel::sealed::ExpectationProvider for IndependentProductExpectationProvider {}

impl ExpectationProvider for IndependentProductExpectationProvider {
    fn prepare(
        &mut self,
        _context: ExpectationContext<'_>,
    ) -> Result<PreparedExpectation, ExpectationPreparationError> {
        if let Some(expectation) = &self.topology {
            return Ok(PreparedExpectation::for_execution(
                "independent topology program expectation",
                ExecutionExpectation::new(
                    MutationKind::Ordinary,
                    RawDriverResult::new(expectation.raw_result()),
                    PublicReadbackRequest::new(expectation.readback_request()),
                    NormalizedPublicReadback::new(expectation.public_post_readback()),
                    0,
                    OracleClosure::Successor(IndependentOracleState::new(
                        expectation.public_post_readback(),
                    )),
                )
                .with_required_readback(expectation.required_readback()),
            ));
        }
        if let Some(expectation) = &self.invalid_topology {
            return Ok(PreparedExpectation::for_execution(
                "independent invalid topology program expectation",
                ExecutionExpectation::new(
                    MutationKind::Ordinary,
                    RawDriverResult::new(expectation.raw_result()),
                    PublicReadbackRequest::new(expectation.readback_request()),
                    NormalizedPublicReadback::new(expectation.public_post_readback()),
                    0,
                    if expectation.public_pre_readback() == expectation.public_post_readback() {
                        OracleClosure::NoEffect
                    } else {
                        OracleClosure::Successor(IndependentOracleState::new(
                            expectation.public_post_readback(),
                        ))
                    },
                )
                .with_required_readback(expectation.required_readback()),
            ));
        }
        if let Some(expectation) = self.replanning.as_ref().or(self.res03.as_ref()) {
            let no_effect = expectation.public_pre_readback() == expectation.public_post_readback();
            let mut execution_expectation = ExecutionExpectation::new(
                MutationKind::Ordinary,
                RawDriverResult::new(expectation.raw_result()),
                PublicReadbackRequest::new(expectation.readback_request()),
                NormalizedPublicReadback::new(expectation.public_post_readback()),
                0,
                if no_effect {
                    OracleClosure::NoEffect
                } else {
                    OracleClosure::Successor(IndependentOracleState::new(
                        expectation.public_post_readback(),
                    ))
                },
            )
            .with_required_readback(expectation.required_readback());
            if self.res03.is_some() {
                execution_expectation = execution_expectation
                    .requiring_durable_no_effect()
                    .requiring_interruption(
                        "lifecycle.planning_snapshot_proposed",
                        "before_commit",
                    );
            }
            return Ok(PreparedExpectation::for_execution(
                "independent replanning or interruption expectation",
                execution_expectation,
            ));
        }
        Err(ExpectationPreparationError::IndependentOracleUnavailable)
    }
}

#[derive(Default)]
struct TopologyTransportCapture {
    transport_entered: bool,
    outcome: Option<Result<TopologyKernelDriverEvidence, TopologyExecutionError>>,
}

struct TopologyTransportDriver {
    case: ProductProgramDefinition,
    program: super::dependency_replanning_program::ValidatedPublicProgram,
    divergence: Option<TopologyEvidenceDivergence>,
    capture: Rc<RefCell<TopologyTransportCapture>>,
}

impl TopologyTransportDriver {
    fn new(
        case: ProductProgramDefinition,
        program: super::dependency_replanning_program::ValidatedPublicProgram,
        divergence: Option<TopologyEvidenceDivergence>,
        capture: Rc<RefCell<TopologyTransportCapture>>,
    ) -> Self {
        Self {
            case,
            program,
            divergence,
            capture,
        }
    }
}

impl case_kernel::sealed::CaseDriver for TopologyTransportDriver {}

impl CaseDriver for TopologyTransportDriver {
    fn execute(
        &mut self,
        permit: ExecutionPermit,
        binding: ValidatedDriverBinding<'_>,
        _capabilities: &mut DriverExecutionCapabilities,
    ) -> DriverExecution {
        debug_assert_eq!(permit.key(), binding.key());
        debug_assert!(binding.program().is_some());
        self.capture.borrow_mut().transport_entered = true;
        let outcome =
            execute_topology_for_kernel(&self.case, &self.program).and_then(|mut evidence| {
                apply_divergence(&mut evidence, self.divergence)?;
                Ok(evidence)
            });
        let execution = match &outcome {
            Ok(evidence) => {
                let operations = evidence
                    .operation_trace()
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>();
                DriverExecution::new(
                    ExecutedOperationTrace::new(&operations),
                    RawDriverResult::new(evidence.raw_result()),
                    PublicReadbackRequest::new(evidence.readback_request()),
                )
                .with_public_observation(
                    NormalizedPublicPreState::new(evidence.public_pre_readback()),
                    FreshPublicReadback::new(
                        PublicReadbackRequest::new(evidence.readback_request()),
                        1,
                        NormalizedPublicReadback::new(evidence.public_post_readback()),
                    ),
                )
            }
            Err(_) => DriverExecution::new(
                ExecutedOperationTrace::new(&[]),
                RawDriverResult::new("topology_transport_failed"),
                PublicReadbackRequest::new(self.program.readback_operation().tool()),
            ),
        };
        self.capture.borrow_mut().outcome = Some(outcome);
        execution
    }
}

#[derive(Default)]
struct InvalidTopologyTransportCapture {
    genuine: Option<InvalidTopologyKernelDriverEvidence>,
    outcome: Option<Result<InvalidTopologyKernelDriverEvidence, TopologyExecutionError>>,
}

#[cfg(test)]
#[derive(Default)]
struct InvalidTopologyEvidenceProbe {
    genuine: Option<InvalidTopologyKernelDriverEvidence>,
    mutated: Option<InvalidTopologyKernelDriverEvidence>,
}

struct InvalidTopologyTransportDriver {
    case: ProductProgramDefinition,
    program: super::dependency_replanning_program::ValidatedPublicProgram,
    divergence: Option<InvalidTopologyEvidenceDivergence>,
    capture: Rc<RefCell<InvalidTopologyTransportCapture>>,
}

#[derive(Default)]
struct ReplanningTransportCapture {
    outcome: Option<Result<ReplanningKernelDriverEvidence, TopologyExecutionError>>,
}

struct ReplanningTransportDriver {
    case: ProductProgramDefinition,
    program: super::dependency_replanning_program::ValidatedPublicProgram,
    divergence: Option<ReplanningReadbackDivergence>,
    capture: Rc<RefCell<ReplanningTransportCapture>>,
}

impl ReplanningTransportDriver {
    fn new(
        case: ProductProgramDefinition,
        program: super::dependency_replanning_program::ValidatedPublicProgram,
        divergence: Option<ReplanningReadbackDivergence>,
        capture: Rc<RefCell<ReplanningTransportCapture>>,
    ) -> Self {
        Self {
            case,
            program,
            divergence,
            capture,
        }
    }
}

impl case_kernel::sealed::CaseDriver for ReplanningTransportDriver {}

impl CaseDriver for ReplanningTransportDriver {
    fn execute(
        &mut self,
        permit: ExecutionPermit,
        binding: ValidatedDriverBinding<'_>,
        _capabilities: &mut DriverExecutionCapabilities,
    ) -> DriverExecution {
        debug_assert_eq!(permit.key(), binding.key());
        debug_assert!(binding.program().is_some());
        let outcome =
            execute_replanning_for_kernel(&self.case, &self.program).and_then(|mut evidence| {
                match self.divergence {
                    Some(ReplanningReadbackDivergence::PublicPre) => {
                        evidence.diverge_public_pre_readback_for_test()?;
                    }
                    Some(ReplanningReadbackDivergence::PublicPost) => {
                        evidence.diverge_public_post_readback_for_test()?;
                    }
                    None => {}
                }
                Ok(evidence)
            });
        let execution = match &outcome {
            Ok(evidence) => {
                let operations = evidence
                    .operation_trace()
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>();
                DriverExecution::new(
                    ExecutedOperationTrace::new(&operations),
                    RawDriverResult::new(evidence.raw_result()),
                    PublicReadbackRequest::new(evidence.readback_request()),
                )
                .with_public_observation(
                    NormalizedPublicPreState::new(evidence.public_pre_readback()),
                    FreshPublicReadback::new(
                        PublicReadbackRequest::new(evidence.readback_request()),
                        1,
                        NormalizedPublicReadback::new(evidence.public_post_readback()),
                    ),
                )
            }
            Err(_) => DriverExecution::new(
                ExecutedOperationTrace::new(&[]),
                RawDriverResult::new("replanning_transport_failed"),
                PublicReadbackRequest::new(self.program.readback_operation().tool()),
            ),
        };
        self.capture.borrow_mut().outcome = Some(outcome);
        execution
    }
}

impl InvalidTopologyTransportDriver {
    fn new(
        case: ProductProgramDefinition,
        program: super::dependency_replanning_program::ValidatedPublicProgram,
        divergence: Option<InvalidTopologyEvidenceDivergence>,
        capture: Rc<RefCell<InvalidTopologyTransportCapture>>,
    ) -> Self {
        Self {
            case,
            program,
            divergence,
            capture,
        }
    }
}

impl case_kernel::sealed::CaseDriver for InvalidTopologyTransportDriver {}

impl CaseDriver for InvalidTopologyTransportDriver {
    fn execute(
        &mut self,
        permit: ExecutionPermit,
        binding: ValidatedDriverBinding<'_>,
        _capabilities: &mut DriverExecutionCapabilities,
    ) -> DriverExecution {
        debug_assert_eq!(permit.key(), binding.key());
        debug_assert!(binding.program().is_some());
        let outcome = execute_invalid_topology_for_kernel(&self.case, &self.program).and_then(
            |mut evidence| {
                self.capture.borrow_mut().genuine = Some(evidence.clone());
                apply_invalid_topology_divergence(&mut evidence, self.divergence)?;
                Ok(evidence)
            },
        );
        let execution = match &outcome {
            Ok(evidence) => {
                let operations = evidence
                    .operation_trace()
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>();
                DriverExecution::new(
                    ExecutedOperationTrace::new(&operations),
                    RawDriverResult::new(evidence.raw_result()),
                    PublicReadbackRequest::new(evidence.readback_request()),
                )
                .with_public_observation(
                    NormalizedPublicPreState::new(evidence.public_pre_readback()),
                    FreshPublicReadback::new(
                        PublicReadbackRequest::new(evidence.readback_request()),
                        1,
                        NormalizedPublicReadback::new(evidence.public_post_readback()),
                    ),
                )
            }
            Err(_) => DriverExecution::new(
                ExecutedOperationTrace::new(&[]),
                RawDriverResult::new("invalid_topology_transport_failed"),
                PublicReadbackRequest::new(self.program.readback_operation().tool()),
            ),
        };
        self.capture.borrow_mut().outcome = Some(outcome);
        execution
    }
}

fn apply_invalid_topology_divergence(
    evidence: &mut InvalidTopologyKernelDriverEvidence,
    divergence: Option<InvalidTopologyEvidenceDivergence>,
) -> Result<(), TopologyExecutionError> {
    match divergence {
        Some(InvalidTopologyEvidenceDivergence::RawResult) => {
            evidence.diverge_raw_target_for_test();
        }
        Some(InvalidTopologyEvidenceDivergence::Edge) => {
            evidence.diverge_edge_for_test()?;
        }
        Some(InvalidTopologyEvidenceDivergence::Generation) => {
            evidence.diverge_generation_for_test()?;
        }
        Some(InvalidTopologyEvidenceDivergence::Cursor) => {
            evidence.diverge_cursor_for_test()?;
        }
        Some(InvalidTopologyEvidenceDivergence::PostState) => {
            evidence.diverge_post_state_for_test()?;
        }
        Some(InvalidTopologyEvidenceDivergence::MissingNoEffectReadback) => {
            evidence.omit_no_effect_readback_for_test();
        }
        Some(InvalidTopologyEvidenceDivergence::PartialBatch(
            PartialBatchMutationHalf::ValidDocument,
        )) => {
            evidence.apply_valid_document_half_for_test()?;
        }
        Some(InvalidTopologyEvidenceDivergence::PartialBatch(
            PartialBatchMutationHalf::ValidDependency,
        )) => {
            evidence.apply_valid_dependency_half_for_test()?;
        }
        None => {}
    }
    Ok(())
}

fn apply_divergence(
    evidence: &mut TopologyKernelDriverEvidence,
    divergence: Option<TopologyEvidenceDivergence>,
) -> Result<(), TopologyExecutionError> {
    match divergence {
        Some(TopologyEvidenceDivergence::RawResult) => {
            evidence.diverge_raw_target_for_test();
        }
        Some(TopologyEvidenceDivergence::PublicReadback) => {
            evidence.diverge_public_readback_target_for_test();
        }
        Some(TopologyEvidenceDivergence::MissingOperation) => {
            evidence.remove_operation_for_test()?;
        }
        Some(TopologyEvidenceDivergence::ExtraOperation) => {
            evidence.add_operation_for_test()?;
        }
        Some(TopologyEvidenceDivergence::ReorderedOperations) => {
            evidence.reorder_operations_for_test()?;
        }
        None => {}
    }
    Ok(())
}

fn product_key(case_id: &str) -> CaseKey {
    CaseKey::new(
        ScenarioId::new(SCENARIO_ID).expect("stable scenario ID"),
        KernelCaseId::new(case_id).expect("validated matrix case ID"),
    )
}

#[derive(Default)]
struct Res03TransportCapture {
    entered: bool,
    divergence: Option<Res03ReadbackDivergence>,
    outcome: Option<Result<Res03KernelDriverEvidence, TopologyExecutionError>>,
}

struct Res03InterruptionDriver {
    capture: Rc<RefCell<Res03TransportCapture>>,
    control: Res03PrivateControl,
}

impl Res03InterruptionDriver {
    fn new(capture: Rc<RefCell<Res03TransportCapture>>, control: Res03PrivateControl) -> Self {
        Self { capture, control }
    }
}

impl case_kernel::sealed::CaseDriver for Res03InterruptionDriver {}

impl CaseDriver for Res03InterruptionDriver {
    fn execute(
        &mut self,
        permit: ExecutionPermit,
        binding: ValidatedDriverBinding<'_>,
        _capabilities: &mut DriverExecutionCapabilities,
    ) -> DriverExecution {
        debug_assert_eq!(permit.key(), binding.key());
        debug_assert_eq!(
            binding.capability(),
            Some(ExceptionalCapability::PrivateInterruption)
        );
        self.capture.borrow_mut().entered = true;
        let divergence = self.capture.borrow().divergence;
        let outcome = execute_res03_for_kernel(&self.control).and_then(|mut evidence| {
            match divergence {
                Some(Res03ReadbackDivergence::PublicPre) => {
                    evidence.diverge_public_pre_readback_for_test()?;
                }
                Some(Res03ReadbackDivergence::PublicPost) => {
                    evidence.diverge_public_post_readback_for_test()?;
                }
                Some(Res03ReadbackDivergence::DurablePost) => {
                    evidence.diverge_durable_post_readback_for_test()?;
                }
                Some(
                    Res03ReadbackDivergence::MissingInterruption
                    | Res03ReadbackDivergence::InterruptionClassification
                    | Res03ReadbackDivergence::InterruptionPoint,
                ) => {}
                None => {}
            }
            Ok(evidence)
        });
        let execution = match &outcome {
            Ok(evidence) => {
                let operations = evidence
                    .operation_trace()
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>();
                let mut execution = DriverExecution::new(
                    ExecutedOperationTrace::new(&operations),
                    RawDriverResult::new(evidence.raw_result()),
                    PublicReadbackRequest::new(evidence.readback_request()),
                )
                .with_public_observation(
                    NormalizedPublicPreState::new(evidence.public_pre_readback()),
                    FreshPublicReadback::new(
                        PublicReadbackRequest::new(evidence.readback_request()),
                        1,
                        NormalizedPublicReadback::new(evidence.public_post_readback()),
                    ),
                )
                .with_durable_readback(FreshDurableReadback::new(
                    NormalizedDurableState::new(evidence.durable_pre_state()),
                    NormalizedDurableState::new(evidence.durable_post_state()),
                ));
                let interruption = match divergence {
                    Some(Res03ReadbackDivergence::MissingInterruption) => None,
                    Some(Res03ReadbackDivergence::InterruptionClassification) => {
                        Some(ActualInterruptionEvidence::new(
                            "mutated.interruption.classification",
                            evidence.interruption_point(),
                        ))
                    }
                    Some(Res03ReadbackDivergence::InterruptionPoint) => {
                        Some(ActualInterruptionEvidence::new(
                            evidence.interruption_classification(),
                            "mutated_interruption_point",
                        ))
                    }
                    _ => Some(ActualInterruptionEvidence::new(
                        evidence.interruption_classification(),
                        evidence.interruption_point(),
                    )),
                };
                if let Some(interruption) = interruption {
                    execution = execution.with_actual_interruption(interruption);
                }
                execution
            }
            Err(_) => DriverExecution::new(
                ExecutedOperationTrace::new(&[]),
                RawDriverResult::new("res03_private_interruption_failed"),
                PublicReadbackRequest::new(
                    "no candidate review action lifecycle or cursor residue",
                ),
            ),
        };
        self.capture.borrow_mut().outcome = Some(outcome);
        execution
    }
}
