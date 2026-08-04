use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

use super::{
    case_kernel::{
        self, AuthoritativeCaseReceipt, CaseDriver, CaseId as KernelCaseId, CaseKey, CaseMetadata,
        CaseRegistration, CaseRegistry, CleanupObservation, ComparisonFailureKind, CoverageAudit,
        CoverageClaim, CoverageIncomplete, CoverageObligation, CoverageRejectionKind,
        CoverageRequirement, CoverageSubmission, DeclarativeProgram, DriverBindingDraft,
        DriverExecution, DriverExecutionCapabilities, ExceptionalCapability,
        ExecutedOperationTrace, ExecutionExpectation, ExecutionFailureKind, ExecutionPermit,
        ExpectationBinding, ExpectationContext, ExpectationPreparationError, ExpectationProvider,
        FixtureExecutionCapabilities, FixtureFacts, FixtureResource, FreshDurableReadback,
        FreshPublicReadback, IndependentOracleState, KernelError, MinimumTier, MutationKind,
        NormalizedDurableState, NormalizedPublicPreState, NormalizedPublicReadback, OracleClosure,
        Platform, PreparationInputs, PreparedExpectation, PublicReadbackRequest, RawDriverResult,
        RegistryError, ReproductionSelector, ResourceOwner, ScenarioId, SemanticDefinition,
        ValidatedDriverBinding,
    },
    dependency_replanning_matrix::{
        CaseFamily as MatrixCaseFamily, DependencyReplanningMatrix, ExpectedResult, MatrixCase,
        MatrixParseError,
    },
    dependency_replanning_program::{DependencyReplanningPrograms, ProgramCatalogError},
    dependency_topology_runner::{
        InvalidTopologyKernelDriverEvidence, PreparedInvalidTopologyKernelExpectation,
        PreparedReplanningKernelExpectation, PreparedRes03KernelExpectation,
        PreparedTopologyKernelExpectation, ReplanningKernelDriverEvidence,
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum TopologyKernelExecutionError {
    PreparationRequired,
    RawResultDivergence,
    PublicReadbackDivergence,
    OperationTraceDivergence,
    Registration(String),
    Runner(String),
    Kernel(String),
    Cleanup(String),
    Coverage(String),
}

pub(super) fn execute_replanning_through_kernel()
-> Result<ReplanningKernelRun, TopologyKernelExecutionError> {
    let matrix = DependencyReplanningMatrix::parse(MATRIX)
        .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let programs = DependencyReplanningPrograms::lower(&matrix)
        .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let mut suite = register_c05_product_cases()
        .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let requirements = suite.replanning_coverage_requirements()?;
    let mut audit = CoverageAudit::new(&suite.registry, requirements);
    let mut receipts = Vec::new();
    for case in matrix
        .cases()
        .iter()
        .filter(|case| case.family() == MatrixCaseFamily::Replanning)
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
    let matrix = DependencyReplanningMatrix::parse(MATRIX)
        .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let programs = DependencyReplanningPrograms::lower(&matrix)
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
    let matrix = DependencyReplanningMatrix::parse(MATRIX)
        .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let programs = DependencyReplanningPrograms::lower(&matrix)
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
    let matrix = DependencyReplanningMatrix::parse(MATRIX)
        .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let programs = DependencyReplanningPrograms::lower(&matrix)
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
    let matrix = DependencyReplanningMatrix::parse(MATRIX)
        .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let programs = DependencyReplanningPrograms::lower(&matrix)
        .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let mut suite = register_c05_product_cases()
        .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let requirements = suite.invalid_topology_coverage_requirements()?;
    let mut audit = CoverageAudit::new(&suite.registry, requirements);
    let mut receipts = Vec::new();
    for case in matrix
        .cases()
        .iter()
        .filter(|case| case.family() == MatrixCaseFamily::InvalidTopology)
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
    let matrix = DependencyReplanningMatrix::parse(MATRIX)
        .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let programs = DependencyReplanningPrograms::lower(&matrix)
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
    let matrix = DependencyReplanningMatrix::parse(MATRIX)
        .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let programs = DependencyReplanningPrograms::lower(&matrix)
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
    let matrix = DependencyReplanningMatrix::parse(MATRIX)
        .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let programs = DependencyReplanningPrograms::lower(&matrix)
        .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let mut suite = register_c05_product_cases()
        .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let requirements = suite.topology_coverage_requirements()?;
    let mut audit = CoverageAudit::new(&suite.registry, requirements);
    let mut receipts = Vec::new();
    for case in matrix
        .cases()
        .iter()
        .filter(|case| case.family() == MatrixCaseFamily::Topology)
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
    let matrix = DependencyReplanningMatrix::parse(MATRIX)
        .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let programs = DependencyReplanningPrograms::lower(&matrix)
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
            case.clone(),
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
    let matrix = DependencyReplanningMatrix::parse(MATRIX)
        .map_err(|error| TopologyKernelExecutionError::Registration(format!("{error:?}")))?;
    let programs = DependencyReplanningPrograms::lower(&matrix)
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

pub(super) const SCENARIO_ID: &str = "replanning-dependency-topology";
pub(super) const RES03_EXCEPTION_JUSTIFICATION: &str =
    "force a private before-commit interruption and capture its failure artifact";

const MATRIX: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/plans/cycles/p04-server-owned-hierarchy-c05-topology-replanning-matrix.tsv"
));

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
    expected_result: ExpectedResult,
    driver: ProductDriverRegistration,
}

impl ProductRegistration {
    pub(super) fn case_id(&self) -> &str {
        &self.case_id
    }

    pub(super) fn expected_result(&self) -> ExpectedResult {
        self.expected_result
    }

    pub(super) fn driver(&self) -> &ProductDriverRegistration {
        &self.driver
    }
}

pub(super) struct DependencyTopologyKernel {
    registry: CaseRegistry,
    registrations: Vec<ProductRegistration>,
    expectation_keys: BTreeSet<CaseKey>,
    declarative_program_keys: BTreeSet<CaseKey>,
    exceptional_driver_keys: BTreeSet<CaseKey>,
    topology_expectations: BTreeMap<CaseKey, PreparedTopologyKernelExpectation>,
    invalid_topology_expectations: BTreeMap<CaseKey, PreparedInvalidTopologyKernelExpectation>,
    replanning_expectations: BTreeMap<CaseKey, PreparedReplanningKernelExpectation>,
    res03_expectation: Option<PreparedRes03KernelExpectation>,
    res03_capture: Rc<RefCell<Res03TransportCapture>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ProductRegistrationError {
    Matrix(MatrixParseError),
    Program(ProgramCatalogError),
    Registry(RegistryError),
    Topology(TopologyExecutionError),
}

impl From<MatrixParseError> for ProductRegistrationError {
    fn from(value: MatrixParseError) -> Self {
        Self::Matrix(value)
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

    pub(super) fn expectation_keys(&self) -> &BTreeSet<CaseKey> {
        &self.expectation_keys
    }

    pub(super) fn declarative_program_keys(&self) -> &BTreeSet<CaseKey> {
        &self.declarative_program_keys
    }

    pub(super) fn exceptional_driver_keys(&self) -> &BTreeSet<CaseKey> {
        &self.exceptional_driver_keys
    }

    pub(super) fn try_admit_execution(&self, key: &CaseKey) -> Result<(), KernelError> {
        self.registry.try_admit_execution(key).map(|_| ())
    }

    pub(super) fn prepare(
        &mut self,
        key: &CaseKey,
        inputs: PreparationInputs,
    ) -> Result<(), KernelError> {
        self.registry.prepare(key, inputs).map(|_| ())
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
                    product_family(MatrixCaseFamily::Topology),
                    RawDriverResult::new(expectation.raw_result()),
                    operation,
                    NormalizedPublicPreState::new(expectation.public_pre_readback()),
                    NormalizedPublicReadback::new(expectation.public_post_readback()),
                    PublicReadbackRequest::new(expectation.readback_request()),
                ))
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
                    product_family(MatrixCaseFamily::InvalidTopology),
                    RawDriverResult::new(expectation.raw_result()),
                    operation,
                    NormalizedPublicPreState::new(expectation.public_pre_readback()),
                    NormalizedPublicReadback::new(expectation.public_post_readback()),
                    PublicReadbackRequest::new(expectation.readback_request()),
                ))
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
                    product_family(MatrixCaseFamily::Replanning),
                    RawDriverResult::new(expectation.raw_result()),
                    operation,
                    NormalizedPublicPreState::new(expectation.public_pre_readback()),
                    NormalizedPublicReadback::new(expectation.public_post_readback()),
                    PublicReadbackRequest::new(expectation.readback_request()),
                ))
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
        Ok(vec![CoverageRequirement::new(
            product_obligation_id("RES-03"),
            product_family(MatrixCaseFamily::Resumption),
            RawDriverResult::new(expectation.raw_result()),
            operation,
            NormalizedPublicPreState::new(expectation.public_pre_readback()),
            NormalizedPublicReadback::new(expectation.public_post_readback()),
            PublicReadbackRequest::new(expectation.readback_request()),
        )])
    }

    fn execute_replanning_case(
        &mut self,
        case: &MatrixCase,
        program: &super::dependency_replanning_program::ValidatedPublicProgram,
    ) -> Result<AuthoritativeCaseReceipt, TopologyKernelExecutionError> {
        self.execute_replanning_case_with_options(case, program, None)
    }

    fn execute_replanning_case_with_options(
        &mut self,
        case: &MatrixCase,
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
                case.clone(),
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
            ComparisonFailureKind::RawResultMismatch => {
                TopologyKernelExecutionError::RawResultDivergence
            }
            ComparisonFailureKind::PublicReadbackMismatch => {
                TopologyKernelExecutionError::PublicReadbackDivergence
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
        case: &MatrixCase,
        program: &super::dependency_replanning_program::ValidatedPublicProgram,
    ) -> Result<(AuthoritativeCaseReceipt, Res03KernelDriverEvidence), TopologyKernelExecutionError>
    {
        self.execute_res03_case_with_divergence(case, program)
    }

    fn execute_res03_case_with_divergence(
        &mut self,
        _case: &MatrixCase,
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
        if evidence.interruption_classification() != "lifecycle.planning_snapshot_proposed"
            || evidence.interruption_point() != "before_commit"
            || evidence.failure_code() != "backend_error"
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
                "RES-03 interruption divergence: expected pre={} post={} request={}; actual pre={} post={} request={} classification={} point={} failure={}/{}/{} durable_pre={} durable_post={} retry_deltas={}/{} retry_public={} cleanup={:?}",
                expectation.public_pre_readback(),
                expectation.public_post_readback(),
                expectation.readback_request(),
                evidence.public_pre_readback(),
                evidence.public_post_readback(),
                evidence.readback_request(),
                evidence.interruption_classification(),
                evidence.interruption_point(),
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
            ComparisonFailureKind::RawResultMismatch => {
                TopologyKernelExecutionError::RawResultDivergence
            }
            ComparisonFailureKind::PublicReadbackMismatch => {
                TopologyKernelExecutionError::PublicReadbackDivergence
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
        case: &MatrixCase,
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
                case.clone(),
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
            ComparisonFailureKind::RawResultMismatch => {
                TopologyKernelExecutionError::RawResultDivergence
            }
            ComparisonFailureKind::PublicReadbackMismatch => {
                TopologyKernelExecutionError::PublicReadbackDivergence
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
        case: &MatrixCase,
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
                case.clone(),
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
            ComparisonFailureKind::RawResultMismatch => {
                TopologyKernelExecutionError::RawResultDivergence
            }
            ComparisonFailureKind::PublicReadbackMismatch => {
                TopologyKernelExecutionError::PublicReadbackDivergence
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
    let matrix = DependencyReplanningMatrix::parse(MATRIX)?;
    let programs = DependencyReplanningPrograms::lower(&matrix)?;
    let scenario_id = ScenarioId::new(SCENARIO_ID).expect("stable scenario ID");
    let known_obligations = product_obligations(&matrix);
    let mut case_registrations = Vec::new();
    let mut expectation_bindings = Vec::new();
    let mut driver_bindings = Vec::new();
    let mut registrations = Vec::new();
    let mut expectation_keys = BTreeSet::new();
    let mut declarative_program_keys = BTreeSet::new();
    let mut exceptional_driver_keys = BTreeSet::new();
    let mut topology_expectations = BTreeMap::new();
    let mut invalid_topology_expectations = BTreeMap::new();
    let mut replanning_expectations = BTreeMap::new();
    let mut res03_expectation = None;
    let res03_capture = Rc::new(RefCell::new(Res03TransportCapture::default()));

    for row in matrix
        .cases()
        .iter()
        .filter(|row| row.family() != MatrixCaseFamily::Coverage)
    {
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
            .expect("validated product row has one legacy declarative program");
        let topology_expectation = (row.family() == MatrixCaseFamily::Topology)
            .then(|| prepare_topology_kernel_expectation(row, program))
            .transpose()?;
        let invalid_topology_expectation = (row.family() == MatrixCaseFamily::InvalidTopology)
            .then(|| prepare_invalid_topology_kernel_expectation(row, program))
            .transpose()?;
        let replanning_expectation = (row.family() == MatrixCaseFamily::Replanning)
            .then(|| prepare_replanning_kernel_expectation(row, program))
            .transpose()?;
        let row_res03_expectation = (row.family() == MatrixCaseFamily::Resumption)
            .then(|| prepare_res03_kernel_expectation(row, program))
            .transpose()?;
        expectation_bindings.push(ExpectationBinding::new(
            key.clone(),
            Box::new(MatrixExpectationProvider::new(
                row,
                topology_expectation.clone(),
                invalid_topology_expectation.clone(),
                replanning_expectation.clone(),
                row_res03_expectation.clone(),
            )),
        ));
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
        expectation_keys.insert(key.clone());

        let driver = if row.family() == MatrixCaseFamily::Resumption {
            exceptional_driver_keys.insert(key.clone());
            driver_bindings.push(DriverBindingDraft::exceptional(
                key,
                Some(ExceptionalCapability::PrivateInterruption),
                Some(RES03_EXCEPTION_JUSTIFICATION.to_owned()),
                Some(Box::new(Res03InterruptionDriver::new(
                    res03_capture.clone(),
                    Res03PrivateControl::new(program.token(), program.required_readback()),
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
            declarative_program_keys.insert(key.clone());
            driver_bindings.push(DriverBindingDraft::ordinary(
                key,
                DeclarativeProgram::new(&operations),
            ));
            ProductDriverRegistration::Declarative
        };
        registrations.push(ProductRegistration {
            case_id: case_id.into(),
            expected_result: row.expected_result(),
            driver,
        });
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
        expectation_keys,
        declarative_program_keys,
        exceptional_driver_keys,
        topology_expectations,
        invalid_topology_expectations,
        replanning_expectations,
        res03_expectation,
        res03_capture,
    })
}

fn product_obligations(matrix: &DependencyReplanningMatrix) -> BTreeSet<CoverageObligation> {
    matrix
        .cases()
        .iter()
        .filter(|row| row.family() != MatrixCaseFamily::Coverage)
        .map(product_obligation)
        .collect()
}

fn product_obligation(row: &MatrixCase) -> CoverageObligation {
    match row.family() {
        MatrixCaseFamily::Topology => product_obligation_id(&row.id().as_str()),
        MatrixCaseFamily::InvalidTopology => product_obligation_id(&row.id().as_str()),
        MatrixCaseFamily::Replanning | MatrixCaseFamily::Resumption => {
            product_obligation_id(&row.id().as_str())
        }
        MatrixCaseFamily::Coverage => panic!("coordination rows have no product obligation"),
    }
}

fn product_obligation_id(case_id: &str) -> CoverageObligation {
    CoverageObligation::new(&format!("c05-{}", case_id.to_ascii_lowercase()))
        .expect("stable product obligation")
}

fn product_family(family: MatrixCaseFamily) -> case_kernel::CaseFamily {
    let value = match family {
        MatrixCaseFamily::Topology => "topology",
        MatrixCaseFamily::InvalidTopology => "invalid-topology",
        MatrixCaseFamily::Replanning => "replanning",
        MatrixCaseFamily::Resumption => "resumption",
        MatrixCaseFamily::Coverage => panic!("coordination rows have no product family"),
    };
    case_kernel::CaseFamily::new(value).expect("stable product family")
}

fn semantic_definition(row: &MatrixCase) -> SemanticDefinition {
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

struct MatrixExpectationProvider {
    case_id: Box<str>,
    expected_result: ExpectedResult,
    required_readback: Box<str>,
    topology: Option<PreparedTopologyKernelExpectation>,
    invalid_topology: Option<PreparedInvalidTopologyKernelExpectation>,
    replanning: Option<PreparedReplanningKernelExpectation>,
    res03: Option<PreparedRes03KernelExpectation>,
}

impl MatrixExpectationProvider {
    fn new(
        row: &MatrixCase,
        topology: Option<PreparedTopologyKernelExpectation>,
        invalid_topology: Option<PreparedInvalidTopologyKernelExpectation>,
        replanning: Option<PreparedReplanningKernelExpectation>,
        res03: Option<PreparedRes03KernelExpectation>,
    ) -> Self {
        Self {
            case_id: row.id().as_str().into(),
            expected_result: row.expected_result(),
            required_readback: row.required_readback().into(),
            topology,
            invalid_topology,
            replanning,
            res03,
        }
    }
}

impl case_kernel::sealed::ExpectationProvider for MatrixExpectationProvider {}

impl ExpectationProvider for MatrixExpectationProvider {
    fn prepare(
        &mut self,
        context: ExpectationContext<'_>,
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
                ),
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
                ),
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
            );
            if self.res03.is_some() {
                execution_expectation = execution_expectation.requiring_durable_no_effect();
            }
            return Ok(PreparedExpectation::for_execution(
                "independent replanning or interruption expectation",
                execution_expectation,
            ));
        }
        let result_class = expected_result_class(self.expected_result);
        let evidence = format!(
            "matrix:{}:{}:{}:{}",
            self.case_id,
            result_class,
            context.public_pre_state().as_str(),
            self.required_readback,
        );
        Ok(PreparedExpectation::for_execution(
            &evidence,
            ExecutionExpectation::new(
                MutationKind::Ordinary,
                RawDriverResult::new(result_class),
                PublicReadbackRequest::new(&self.required_readback),
                NormalizedPublicReadback::new(&self.required_readback),
                0,
                OracleClosure::NoEffect,
            ),
        ))
    }
}

#[derive(Default)]
struct TopologyTransportCapture {
    transport_entered: bool,
    outcome: Option<Result<TopologyKernelDriverEvidence, TopologyExecutionError>>,
}

struct TopologyTransportDriver {
    case: MatrixCase,
    program: super::dependency_replanning_program::ValidatedPublicProgram,
    divergence: Option<TopologyEvidenceDivergence>,
    capture: Rc<RefCell<TopologyTransportCapture>>,
}

impl TopologyTransportDriver {
    fn new(
        case: MatrixCase,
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
                PublicReadbackRequest::new(self.program.required_readback()),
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
    case: MatrixCase,
    program: super::dependency_replanning_program::ValidatedPublicProgram,
    divergence: Option<InvalidTopologyEvidenceDivergence>,
    capture: Rc<RefCell<InvalidTopologyTransportCapture>>,
}

#[derive(Default)]
struct ReplanningTransportCapture {
    outcome: Option<Result<ReplanningKernelDriverEvidence, TopologyExecutionError>>,
}

struct ReplanningTransportDriver {
    case: MatrixCase,
    program: super::dependency_replanning_program::ValidatedPublicProgram,
    divergence: Option<ReplanningReadbackDivergence>,
    capture: Rc<RefCell<ReplanningTransportCapture>>,
}

impl ReplanningTransportDriver {
    fn new(
        case: MatrixCase,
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
                PublicReadbackRequest::new(self.program.required_readback()),
            ),
        };
        self.capture.borrow_mut().outcome = Some(outcome);
        execution
    }
}

impl InvalidTopologyTransportDriver {
    fn new(
        case: MatrixCase,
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
                PublicReadbackRequest::new(self.program.required_readback()),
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

fn expected_result_class(result: ExpectedResult) -> &'static str {
    match result {
        ExpectedResult::Success => "success",
        ExpectedResult::CoordinationRejected => "coordination_rejected",
        ExpectedResult::StaleGeneration => "stale_generation",
        ExpectedResult::RetryableBackendFailure => "retryable_backend_failure",
        ExpectedResult::AuthorizationDenied => {
            panic!("authorization denial is outside the validated C05 matrix")
        }
    }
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
                .with_durable_readback(FreshDurableReadback::new(
                    NormalizedDurableState::new(evidence.durable_pre_state()),
                    NormalizedDurableState::new(evidence.durable_post_state()),
                ))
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
