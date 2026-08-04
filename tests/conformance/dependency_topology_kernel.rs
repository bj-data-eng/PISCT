use std::collections::BTreeSet;

use super::{
    case_kernel::{
        self, CaseDriver, CaseId as KernelCaseId, CaseKey, CaseMetadata, CaseRegistration,
        CaseRegistry, CoverageObligation, DeclarativeProgram, DriverBindingDraft, DriverExecution,
        DriverExecutionCapabilities, ExceptionalCapability, ExecutedOperationTrace,
        ExecutionExpectation, ExecutionPermit, ExpectationBinding, ExpectationContext,
        ExpectationPreparationError, ExpectationProvider, KernelError, MinimumTier, MutationKind,
        NormalizedPublicReadback, OracleClosure, Platform, PreparationInputs, PreparedExpectation,
        PublicReadbackRequest, RawDriverResult, RegistryError, ReproductionSelector, ScenarioId,
        SemanticDefinition, ValidatedDriverBinding,
    },
    dependency_replanning_matrix::{
        CaseFamily as MatrixCaseFamily, DependencyReplanningMatrix, ExpectedResult, MatrixCase,
        MatrixParseError,
    },
    dependency_replanning_program::{DependencyReplanningPrograms, ProgramCatalogError},
};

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
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ProductRegistrationError {
    Matrix(MatrixParseError),
    Program(ProgramCatalogError),
    Registry(RegistryError),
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
}

pub(super) fn register_c05_product_cases()
-> Result<DependencyTopologyKernel, ProductRegistrationError> {
    let matrix = DependencyReplanningMatrix::parse(MATRIX)?;
    let programs = DependencyReplanningPrograms::lower(&matrix)?;
    let scenario_id = ScenarioId::new(SCENARIO_ID).expect("stable scenario ID");
    let known_obligations = product_obligations();
    let mut case_registrations = Vec::new();
    let mut expectation_bindings = Vec::new();
    let mut driver_bindings = Vec::new();
    let mut registrations = Vec::new();
    let mut expectation_keys = BTreeSet::new();
    let mut declarative_program_keys = BTreeSet::new();
    let mut exceptional_driver_keys = BTreeSet::new();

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
        let obligation = product_obligation(row.family());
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
        expectation_bindings.push(ExpectationBinding::new(
            key.clone(),
            Box::new(MatrixExpectationProvider::from(row)),
        ));
        expectation_keys.insert(key.clone());

        let driver = if row.family() == MatrixCaseFamily::Resumption {
            exceptional_driver_keys.insert(key.clone());
            driver_bindings.push(DriverBindingDraft::exceptional(
                key,
                Some(ExceptionalCapability::PrivateInterruption),
                Some(RES03_EXCEPTION_JUSTIFICATION.to_owned()),
                Some(Box::new(Res03InterruptionDriver)),
            ));
            ProductDriverRegistration::Exceptional {
                capability: ExceptionalCapability::PrivateInterruption,
                justification: RES03_EXCEPTION_JUSTIFICATION.into(),
                evidence_authority: DriverEvidenceAuthority::ActualTransportAndReadbackOnly,
            }
        } else {
            let program = programs
                .program(&case_id)
                .expect("validated product row has one legacy declarative program");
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
    })
}

fn product_obligations() -> BTreeSet<CoverageObligation> {
    [
        MatrixCaseFamily::Topology,
        MatrixCaseFamily::InvalidTopology,
        MatrixCaseFamily::Replanning,
        MatrixCaseFamily::Resumption,
    ]
    .into_iter()
    .map(product_obligation)
    .collect()
}

fn product_obligation(family: MatrixCaseFamily) -> CoverageObligation {
    let value = match family {
        MatrixCaseFamily::Topology => "c05-topology",
        MatrixCaseFamily::InvalidTopology => "c05-invalid-topology",
        MatrixCaseFamily::Replanning => "c05-replanning",
        MatrixCaseFamily::Resumption => "c05-resumption",
        MatrixCaseFamily::Coverage => panic!("coordination rows have no product obligation"),
    };
    CoverageObligation::new(value).expect("stable product obligation")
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
}

impl From<&MatrixCase> for MatrixExpectationProvider {
    fn from(row: &MatrixCase) -> Self {
        Self {
            case_id: row.id().as_str().into(),
            expected_result: row.expected_result(),
            required_readback: row.required_readback().into(),
        }
    }
}

impl case_kernel::sealed::ExpectationProvider for MatrixExpectationProvider {}

impl ExpectationProvider for MatrixExpectationProvider {
    fn prepare(
        &mut self,
        context: ExpectationContext<'_>,
    ) -> Result<PreparedExpectation, ExpectationPreparationError> {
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

struct Res03InterruptionDriver;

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
        DriverExecution::new(
            ExecutedOperationTrace::new(&["coordinator_publish"]),
            RawDriverResult::new("retryable_backend_failure"),
            PublicReadbackRequest::new("no candidate review action lifecycle or cursor residue"),
        )
    }
}
