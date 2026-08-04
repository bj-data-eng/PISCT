use std::collections::{BTreeMap, BTreeSet};

const MAX_STABLE_ID_BYTES: usize = 64;
const MAX_REPRODUCTION_SELECTOR_BYTES: usize = 512;
const MAX_EXCEPTION_JUSTIFICATION_BYTES: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum IdentityError {
    Empty,
    TooLong,
    InvalidSyntax,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct ScenarioId(Box<str>);

impl ScenarioId {
    pub(super) fn new(value: &str) -> Result<Self, IdentityError> {
        validate_scenario_id(value)?;
        Ok(Self(value.into()))
    }

    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct CaseId(Box<str>);

impl CaseId {
    pub(super) fn new(value: &str) -> Result<Self, IdentityError> {
        validate_case_id(value)?;
        Ok(Self(value.into()))
    }

    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

fn validate_scenario_id(value: &str) -> Result<(), IdentityError> {
    validate_id_length(value)?;
    if value.starts_with('-')
        || value.ends_with('-')
        || value.contains("--")
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    {
        return Err(IdentityError::InvalidSyntax);
    }
    Ok(())
}

fn validate_case_id(value: &str) -> Result<(), IdentityError> {
    validate_id_length(value)?;
    if !value.split('-').all(|segment| {
        !segment.is_empty() && segment.bytes().all(|byte| byte.is_ascii_alphanumeric())
    }) {
        return Err(IdentityError::InvalidSyntax);
    }
    Ok(())
}

fn validate_id_length(value: &str) -> Result<(), IdentityError> {
    if value.is_empty() {
        Err(IdentityError::Empty)
    } else if value.len() > MAX_STABLE_ID_BYTES {
        Err(IdentityError::TooLong)
    } else {
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct CaseKey((ScenarioId, CaseId));

impl CaseKey {
    pub(super) fn new(scenario_id: ScenarioId, case_id: CaseId) -> Self {
        Self((scenario_id, case_id))
    }

    pub(super) fn scenario_id(&self) -> &ScenarioId {
        &self.0.0
    }

    pub(super) fn case_id(&self) -> &CaseId {
        &self.0.1
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MinimumTier {
    Fast,
    Comprehensive,
    Stress,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Platform {
    All,
    Unix,
    Windows,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CaseFamily(Box<str>);

impl CaseFamily {
    pub(super) fn new(value: &str) -> Result<Self, IdentityError> {
        validate_scenario_id(value)?;
        Ok(Self(value.into()))
    }

    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct CoverageObligation(Box<str>);

impl CoverageObligation {
    pub(super) fn new(value: &str) -> Result<Self, IdentityError> {
        validate_scenario_id(value)?;
        Ok(Self(value.into()))
    }

    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ReproductionSelector(Box<str>);

impl ReproductionSelector {
    pub(super) fn new(value: &str) -> Result<Self, MetadataError> {
        if value.trim().is_empty() || value.trim() != value {
            return Err(MetadataError::InvalidReproductionSelector);
        }
        if value.len() > MAX_REPRODUCTION_SELECTOR_BYTES || value.contains(['\r', '\n']) {
            return Err(MetadataError::InvalidReproductionSelector);
        }
        Ok(Self(value.into()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum MetadataError {
    InvalidReproductionSelector,
    MissingCoverageObligation,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CaseMetadata {
    minimum_tier: MinimumTier,
    platform: Platform,
    family: CaseFamily,
    reproduction_selector: ReproductionSelector,
    coverage_obligations: BTreeSet<CoverageObligation>,
}

impl CaseMetadata {
    pub(super) fn new(
        minimum_tier: MinimumTier,
        platform: Platform,
        family: CaseFamily,
        reproduction_selector: ReproductionSelector,
        coverage_obligations: BTreeSet<CoverageObligation>,
    ) -> Result<Self, MetadataError> {
        if coverage_obligations.is_empty() {
            return Err(MetadataError::MissingCoverageObligation);
        }
        Ok(Self {
            minimum_tier,
            platform,
            family,
            reproduction_selector,
            coverage_obligations,
        })
    }

    pub(super) fn minimum_tier(&self) -> MinimumTier {
        self.minimum_tier
    }

    pub(super) fn platform(&self) -> Platform {
        self.platform
    }

    pub(super) fn family(&self) -> &CaseFamily {
        &self.family
    }

    pub(super) fn reproduction_selector(&self) -> &ReproductionSelector {
        &self.reproduction_selector
    }

    pub(super) fn coverage_obligations(&self) -> &BTreeSet<CoverageObligation> {
        &self.coverage_obligations
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SemanticDefinition(Box<str>);

impl SemanticDefinition {
    pub(super) fn new(value: &str) -> Self {
        Self(value.into())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FixtureFacts(Box<str>);

impl FixtureFacts {
    pub(super) fn new(value: &str) -> Self {
        Self(value.into())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NormalizedPublicPreState(Box<str>);

impl NormalizedPublicPreState {
    pub(super) fn new(value: &str) -> Self {
        Self(value.into())
    }

    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct IndependentOracleState(Box<str>);

impl IndependentOracleState {
    pub(super) fn new(value: &str) -> Self {
        Self(value.into())
    }
}

pub(super) struct ExpectationContext<'a> {
    definition: &'a SemanticDefinition,
    fixture_facts: &'a FixtureFacts,
    public_pre_state: &'a NormalizedPublicPreState,
    oracle_state: &'a IndependentOracleState,
}

impl<'a> ExpectationContext<'a> {
    pub(super) fn definition(&self) -> &'a SemanticDefinition {
        self.definition
    }

    pub(super) fn fixture_facts(&self) -> &'a FixtureFacts {
        self.fixture_facts
    }

    pub(super) fn public_pre_state(&self) -> &'a NormalizedPublicPreState {
        self.public_pre_state
    }

    pub(super) fn oracle_state(&self) -> &'a IndependentOracleState {
        self.oracle_state
    }
}

pub(super) struct PreparedExpectation(Box<str>, ExecutionExpectation);

impl PreparedExpectation {
    pub(super) fn seal(value: &str) -> Self {
        Self(
            value.into(),
            ExecutionExpectation::new(
                MutationKind::Ordinary,
                RawDriverResult::new(value),
                PublicReadbackRequest::new("public-status"),
                NormalizedPublicReadback::new(value),
                0,
                OracleClosure::NoEffect,
            ),
        )
    }

    pub(super) fn for_execution(evidence: &str, expectation: ExecutionExpectation) -> Self {
        Self(evidence.into(), expectation)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ExpectationPreparationError {
    IndependentOracleUnavailable,
}

pub(super) mod sealed {
    pub(in crate::conformance) trait ExpectationProvider {}
    pub(in crate::conformance) trait CaseDriver {}
}

pub(super) trait ExpectationProvider: sealed::ExpectationProvider {
    fn prepare(
        &mut self,
        context: ExpectationContext<'_>,
    ) -> Result<PreparedExpectation, ExpectationPreparationError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct DeclarativeProgram(Vec<Box<str>>);

impl DeclarativeProgram {
    pub(super) fn new(operations: &[&str]) -> Option<Self> {
        (!operations.is_empty()).then(|| {
            Self(
                operations
                    .iter()
                    .map(|operation| Box::<str>::from(*operation))
                    .collect(),
            )
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ExceptionalCapability {
    ProcessTopology,
    PrivateInterruption,
    ConcurrentScheduling,
    FailureArtifactExchange,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ExceptionalJustification(Box<str>);

impl ExceptionalJustification {
    fn new(value: &str) -> Result<Self, RegistryError> {
        if value.trim().is_empty()
            || value.trim() != value
            || value.len() > MAX_EXCEPTION_JUSTIFICATION_BYTES
            || value.contains(['\r', '\n'])
        {
            return Err(RegistryError::ExceptionalJustificationRequired);
        }
        Ok(Self(value.into()))
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct ExecutionPermit {
    key: CaseKey,
}

impl ExecutionPermit {
    pub(super) fn key(&self) -> &CaseKey {
        &self.key
    }
}

pub(super) struct ValidatedDriverBinding<'a> {
    key: &'a CaseKey,
    program: Option<&'a DeclarativeProgram>,
    capability: Option<ExceptionalCapability>,
}

impl<'a> ValidatedDriverBinding<'a> {
    pub(super) fn key(&self) -> &'a CaseKey {
        self.key
    }

    pub(super) fn capability(&self) -> Option<ExceptionalCapability> {
        self.capability
    }

    pub(super) fn program(&self) -> Option<&'a DeclarativeProgram> {
        self.program
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RawDriverResult(Box<str>);

impl RawDriverResult {
    pub(super) fn new(value: &str) -> Self {
        Self(value.into())
    }

    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ExecutedOperationTrace(Vec<Box<str>>);

impl ExecutedOperationTrace {
    pub(super) fn new(operations: &[&str]) -> Self {
        Self(
            operations
                .iter()
                .map(|operation| (*operation).into())
                .collect(),
        )
    }

    pub(super) fn operations(&self) -> &[Box<str>] {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PublicReadbackRequest(Box<str>);

impl PublicReadbackRequest {
    pub(super) fn new(value: &str) -> Self {
        Self(value.into())
    }

    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NormalizedPublicReadback(Box<str>);

impl NormalizedPublicReadback {
    pub(super) fn new(value: &str) -> Self {
        Self(value.into())
    }

    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ExpectedInterruptionEvidence {
    classification: Box<str>,
    point: Box<str>,
}

impl ExpectedInterruptionEvidence {
    fn new(classification: &str, point: &str) -> Self {
        Self {
            classification: classification.into(),
            point: point.into(),
        }
    }

    fn matches(&self, actual: &ActualInterruptionEvidence) -> bool {
        self.classification == actual.classification && self.point == actual.point
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ActualInterruptionEvidence {
    classification: Box<str>,
    point: Box<str>,
}

impl ActualInterruptionEvidence {
    pub(super) fn new(classification: &str, point: &str) -> Self {
        Self {
            classification: classification.into(),
            point: point.into(),
        }
    }

    pub(super) fn classification(&self) -> &str {
        &self.classification
    }

    pub(super) fn point(&self) -> &str {
        &self.point
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MutationKind {
    Ordinary,
    Administrative,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum OracleClosure {
    Successor(IndependentOracleState),
    NoEffect,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ExecutionExpectation {
    mutation: MutationKind,
    raw_result: RawDriverResult,
    readback_request: PublicReadbackRequest,
    required_readback: PublicReadbackRequest,
    public_readback: NormalizedPublicReadback,
    public_pre_observation: u64,
    oracle_closure: OracleClosure,
    durable_readback: Option<DurableReadbackExpectation>,
    interruption: Option<ExpectedInterruptionEvidence>,
}

impl ExecutionExpectation {
    pub(super) fn new(
        mutation: MutationKind,
        raw_result: RawDriverResult,
        readback_request: PublicReadbackRequest,
        public_readback: NormalizedPublicReadback,
        public_pre_observation: u64,
        oracle_closure: OracleClosure,
    ) -> Self {
        let required_readback = readback_request.clone();
        Self {
            mutation,
            raw_result,
            readback_request,
            required_readback,
            public_readback,
            public_pre_observation,
            oracle_closure,
            durable_readback: None,
            interruption: None,
        }
    }

    pub(super) fn with_required_readback(mut self, required_readback: &str) -> Self {
        self.required_readback = PublicReadbackRequest::new(required_readback);
        self
    }

    pub(super) fn requiring_durable_no_effect(mut self) -> Self {
        self.durable_readback = Some(DurableReadbackExpectation::NoEffect);
        self
    }

    pub(super) fn requiring_interruption(mut self, classification: &str, point: &str) -> Self {
        self.interruption = Some(ExpectedInterruptionEvidence::new(classification, point));
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FreshPublicReadback {
    request: PublicReadbackRequest,
    observation: u64,
    normalized: NormalizedPublicReadback,
}

impl FreshPublicReadback {
    pub(super) fn new(
        request: PublicReadbackRequest,
        observation: u64,
        normalized: NormalizedPublicReadback,
    ) -> Self {
        Self {
            request,
            observation,
            normalized,
        }
    }

    pub(super) fn request(&self) -> &PublicReadbackRequest {
        &self.request
    }

    pub(super) fn observation(&self) -> u64 {
        self.observation
    }

    pub(super) fn normalized(&self) -> &NormalizedPublicReadback {
        &self.normalized
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NormalizedDurableState(Box<str>);

impl NormalizedDurableState {
    pub(super) fn new(value: &str) -> Self {
        Self(value.into())
    }

    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DurableReadbackExpectation {
    NoEffect,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FreshDurableReadback {
    pre_state: NormalizedDurableState,
    post_state: NormalizedDurableState,
}

impl FreshDurableReadback {
    pub(super) fn new(
        pre_state: NormalizedDurableState,
        post_state: NormalizedDurableState,
    ) -> Self {
        Self {
            pre_state,
            post_state,
        }
    }

    pub(super) fn pre_state(&self) -> &NormalizedDurableState {
        &self.pre_state
    }

    pub(super) fn post_state(&self) -> &NormalizedDurableState {
        &self.post_state
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ResourceOwner(Box<str>);

impl ResourceOwner {
    pub(super) fn new(value: &str) -> Self {
        Self(value.into())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct FixtureResource(Box<str>);

impl FixtureResource {
    pub(super) fn new(value: &str) -> Self {
        Self(value.into())
    }

    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

pub(super) struct FixtureExecutionCapabilities {
    resource_owner: ResourceOwner,
    resources: BTreeSet<FixtureResource>,
    public_readback: Option<FreshPublicReadback>,
    declarative_driver: Option<Box<dyn CaseDriver>>,
    driver_capabilities: DriverExecutionCapabilities,
}

pub(super) struct DriverExecutionCapabilities;

impl FixtureExecutionCapabilities {
    pub(super) fn new(
        resource_owner: ResourceOwner,
        public_readback: Option<FreshPublicReadback>,
    ) -> Self {
        Self {
            resource_owner,
            resources: BTreeSet::from([FixtureResource::new("runtime")]),
            public_readback,
            declarative_driver: None,
            driver_capabilities: DriverExecutionCapabilities,
        }
    }

    pub(super) fn with_declarative_driver(
        resource_owner: ResourceOwner,
        public_readback: Option<FreshPublicReadback>,
        declarative_driver: Box<dyn CaseDriver>,
    ) -> Self {
        Self {
            resource_owner,
            resources: BTreeSet::from([FixtureResource::new("runtime")]),
            public_readback,
            declarative_driver: Some(declarative_driver),
            driver_capabilities: DriverExecutionCapabilities,
        }
    }

    pub(super) fn with_resources(mut self, resources: BTreeSet<FixtureResource>) -> Self {
        self.resources = resources;
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct DriverExecution {
    trace: ExecutedOperationTrace,
    raw_result: RawDriverResult,
    readback_request: PublicReadbackRequest,
    public_pre_state: Option<NormalizedPublicPreState>,
    public_readback: Option<FreshPublicReadback>,
    durable_readback: Option<FreshDurableReadback>,
    interruption: Option<ActualInterruptionEvidence>,
}

impl DriverExecution {
    pub(super) fn new(
        trace: ExecutedOperationTrace,
        raw_result: RawDriverResult,
        readback_request: PublicReadbackRequest,
    ) -> Self {
        Self {
            trace,
            raw_result,
            readback_request,
            public_pre_state: None,
            public_readback: None,
            durable_readback: None,
            interruption: None,
        }
    }

    pub(super) fn with_public_observation(
        mut self,
        public_pre_state: NormalizedPublicPreState,
        public_readback: FreshPublicReadback,
    ) -> Self {
        self.public_pre_state = Some(public_pre_state);
        self.public_readback = Some(public_readback);
        self
    }

    pub(super) fn with_durable_readback(mut self, readback: FreshDurableReadback) -> Self {
        self.durable_readback = Some(readback);
        self
    }

    pub(super) fn with_actual_interruption(
        mut self,
        interruption: ActualInterruptionEvidence,
    ) -> Self {
        self.interruption = Some(interruption);
        self
    }

    pub(super) fn trace(&self) -> &ExecutedOperationTrace {
        &self.trace
    }

    pub(super) fn raw_result(&self) -> &RawDriverResult {
        &self.raw_result
    }

    pub(super) fn readback_request(&self) -> &PublicReadbackRequest {
        &self.readback_request
    }
}

pub(super) trait CaseDriver: sealed::CaseDriver {
    fn execute(
        &mut self,
        permit: ExecutionPermit,
        binding: ValidatedDriverBinding<'_>,
        capabilities: &mut DriverExecutionCapabilities,
    ) -> DriverExecution;
}

pub(super) struct CaseRegistration {
    key: CaseKey,
    definition: SemanticDefinition,
    metadata: CaseMetadata,
}

impl CaseRegistration {
    pub(super) fn new(
        key: CaseKey,
        definition: SemanticDefinition,
        metadata: CaseMetadata,
    ) -> Self {
        Self {
            key,
            definition,
            metadata,
        }
    }
}

pub(super) struct ExpectationBinding {
    key: CaseKey,
    provider: Box<dyn ExpectationProvider>,
}

impl ExpectationBinding {
    pub(super) fn new(key: CaseKey, provider: Box<dyn ExpectationProvider>) -> Self {
        Self { key, provider }
    }
}

pub(super) enum DriverBindingDraft {
    Ordinary {
        key: CaseKey,
        program: Option<DeclarativeProgram>,
    },
    Exceptional {
        key: CaseKey,
        capability: Option<ExceptionalCapability>,
        justification: Option<String>,
        driver: Option<Box<dyn CaseDriver>>,
    },
}

impl DriverBindingDraft {
    pub(super) fn ordinary(key: CaseKey, program: Option<DeclarativeProgram>) -> Self {
        Self::Ordinary { key, program }
    }

    pub(super) fn exceptional(
        key: CaseKey,
        capability: Option<ExceptionalCapability>,
        justification: Option<String>,
        driver: Option<Box<dyn CaseDriver>>,
    ) -> Self {
        Self::Exceptional {
            key,
            capability,
            justification,
            driver,
        }
    }

    fn key(&self) -> &CaseKey {
        match self {
            Self::Ordinary { key, .. } | Self::Exceptional { key, .. } => key,
        }
    }
}

enum DriverBinding {
    Ordinary(DeclarativeProgram),
    Exceptional {
        capability: ExceptionalCapability,
        justification: ExceptionalJustification,
        driver: Box<dyn CaseDriver>,
    },
}

struct RegisteredCase {
    key: CaseKey,
    definition: SemanticDefinition,
    metadata: CaseMetadata,
    provider: Box<dyn ExpectationProvider>,
    driver: DriverBinding,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ExternalActivity {
    PublicCall,
    DriverCall,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum KernelPhase {
    Registered,
    ExternalActivity,
    Prepared,
    Executed,
    Compared,
    ComparisonFailed,
    CleanupFailed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum KernelOperation {
    Registration,
    ExecutionAdmission,
    DriverExecution,
    PublicReadback,
    Comparison,
    Cleanup,
    ExpectationPreparation,
    RecordExternalActivity(ExternalActivity),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct KernelDiagnosticContext {
    key: CaseKey,
    phase: KernelPhase,
    reproduction_selector: ReproductionSelector,
    activity: Option<ExternalActivity>,
    operation: KernelOperation,
}

impl KernelDiagnosticContext {
    fn registered(case: &RegisteredCase) -> Self {
        Self {
            key: case.key.clone(),
            phase: KernelPhase::Registered,
            reproduction_selector: case.metadata.reproduction_selector().clone(),
            activity: None,
            operation: KernelOperation::Registration,
        }
    }

    fn for_operation(&self, operation: KernelOperation) -> Self {
        let mut context = self.clone();
        context.operation = operation;
        context
    }

    fn after_external_activity(&self, activity: ExternalActivity) -> Self {
        let mut context = self.clone();
        context.phase = KernelPhase::ExternalActivity;
        context.activity = Some(activity);
        context.operation = KernelOperation::RecordExternalActivity(activity);
        context
    }

    fn after_preparation(&self) -> Self {
        let mut context = self.clone();
        context.phase = KernelPhase::Prepared;
        context.activity = None;
        context.operation = KernelOperation::ExpectationPreparation;
        context
    }

    fn after_execution(&self) -> Self {
        let mut context = self.clone();
        context.phase = KernelPhase::Executed;
        context.activity = Some(ExternalActivity::DriverCall);
        context.operation = KernelOperation::DriverExecution;
        context
    }

    fn after_comparison_failure(&self) -> Self {
        let mut context = self.clone();
        context.phase = KernelPhase::ComparisonFailed;
        context.operation = KernelOperation::Comparison;
        context
    }

    fn after_comparison(&self) -> Self {
        let mut context = self.clone();
        context.phase = KernelPhase::Compared;
        context.operation = KernelOperation::Comparison;
        context
    }

    fn after_cleanup_failure(&self) -> Self {
        let mut context = self.clone();
        context.phase = KernelPhase::CleanupFailed;
        context.operation = KernelOperation::Cleanup;
        context
    }

    pub(super) fn key(&self) -> &CaseKey {
        &self.key
    }

    pub(super) fn phase(&self) -> KernelPhase {
        self.phase
    }

    pub(super) fn reproduction_selector(&self) -> &ReproductionSelector {
        &self.reproduction_selector
    }

    pub(super) fn activity(&self) -> Option<ExternalActivity> {
        self.activity
    }

    pub(super) fn operation(&self) -> KernelOperation {
        self.operation
    }
}

enum RegistrationState {
    Registered {
        case: Option<RegisteredCase>,
        context: KernelDiagnosticContext,
    },
    ExternalActivity(KernelDiagnosticContext),
    Prepared(KernelDiagnosticContext),
}

impl RegistrationState {
    fn context(&self) -> &KernelDiagnosticContext {
        match self {
            Self::Registered { context, .. }
            | Self::ExternalActivity(context)
            | Self::Prepared(context) => context,
        }
    }
}

pub(super) struct CaseRegistry {
    known_obligations: BTreeSet<CoverageObligation>,
    coverage_cases: BTreeMap<CaseKey, CoverageCaseAuthority>,
    cases: BTreeMap<CaseKey, RegistrationState>,
}

#[derive(Clone)]
struct CoverageCaseAuthority {
    family: CaseFamily,
    obligations: BTreeSet<CoverageObligation>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum RegistryError {
    DuplicateCaseKey(CaseKey),
    UnknownCoverageObligation {
        key: CaseKey,
        obligation: CoverageObligation,
    },
    ExpectationBindingCount {
        key: CaseKey,
        actual: usize,
    },
    DriverBindingCount {
        key: CaseKey,
        actual: usize,
    },
    ExpectationForUnknownCase(CaseKey),
    DriverForUnknownCase(CaseKey),
    DeclarativeProgramRequired(CaseKey),
    ExceptionalCapabilityRequired,
    ExceptionalJustificationRequired,
    ExceptionalDriverRequired,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum KernelError {
    UnknownCase(CaseKey),
    PreparationRequired(KernelDiagnosticContext),
    PreparationTooLate(KernelDiagnosticContext),
    ExpectationAlreadyPrepared(KernelDiagnosticContext),
    ExpectationPreparationFailed {
        context: KernelDiagnosticContext,
        source: ExpectationPreparationError,
    },
}

impl CaseRegistry {
    pub(super) fn validate(
        known_obligations: BTreeSet<CoverageObligation>,
        registrations: Vec<CaseRegistration>,
        expectations: Vec<ExpectationBinding>,
        drivers: Vec<DriverBindingDraft>,
    ) -> Result<Self, RegistryError> {
        let mut registrations_by_key = BTreeMap::new();
        for registration in registrations {
            let key = registration.key.clone();
            if registrations_by_key
                .insert(key.clone(), registration)
                .is_some()
            {
                return Err(RegistryError::DuplicateCaseKey(key));
            }
        }

        for (key, registration) in &registrations_by_key {
            if let Some(obligation) = registration
                .metadata
                .coverage_obligations
                .iter()
                .find(|obligation| !known_obligations.contains(*obligation))
            {
                return Err(RegistryError::UnknownCoverageObligation {
                    key: key.clone(),
                    obligation: obligation.clone(),
                });
            }
        }

        let mut expectations_by_key: BTreeMap<CaseKey, Vec<Box<dyn ExpectationProvider>>> =
            BTreeMap::new();
        for binding in expectations {
            if !registrations_by_key.contains_key(&binding.key) {
                return Err(RegistryError::ExpectationForUnknownCase(binding.key));
            }
            expectations_by_key
                .entry(binding.key)
                .or_default()
                .push(binding.provider);
        }

        let mut drivers_by_key: BTreeMap<CaseKey, Vec<DriverBindingDraft>> = BTreeMap::new();
        for binding in drivers {
            if !registrations_by_key.contains_key(binding.key()) {
                return Err(RegistryError::DriverForUnknownCase(binding.key().clone()));
            }
            drivers_by_key
                .entry(binding.key().clone())
                .or_default()
                .push(binding);
        }

        let mut cases = BTreeMap::new();
        let mut coverage_cases = BTreeMap::new();
        for (key, registration) in registrations_by_key {
            let mut provider_bindings = expectations_by_key.remove(&key).unwrap_or_default();
            if provider_bindings.len() != 1 {
                return Err(RegistryError::ExpectationBindingCount {
                    key,
                    actual: provider_bindings.len(),
                });
            }
            let provider = provider_bindings
                .pop()
                .expect("the exact provider cardinality was validated");

            let mut driver_bindings = drivers_by_key.remove(&key).unwrap_or_default();
            if driver_bindings.len() != 1 {
                return Err(RegistryError::DriverBindingCount {
                    key,
                    actual: driver_bindings.len(),
                });
            }
            let driver = validate_driver_binding(
                driver_bindings
                    .pop()
                    .expect("the exact driver cardinality was validated"),
            )?;

            let case = RegisteredCase {
                key,
                definition: registration.definition,
                metadata: registration.metadata,
                provider,
                driver,
            };
            coverage_cases.insert(
                case.key.clone(),
                CoverageCaseAuthority {
                    family: case.metadata.family().clone(),
                    obligations: case.metadata.coverage_obligations().clone(),
                },
            );
            let context = KernelDiagnosticContext::registered(&case);
            cases.insert(
                case.key.clone(),
                RegistrationState::Registered {
                    case: Some(case),
                    context,
                },
            );
        }

        Ok(Self {
            known_obligations,
            coverage_cases,
            cases,
        })
    }

    pub(super) fn try_admit_execution(
        &self,
        key: &CaseKey,
    ) -> Result<ExecutionPermit, KernelError> {
        let state = self
            .cases
            .get(key)
            .ok_or_else(|| KernelError::UnknownCase(key.clone()))?;
        Err(KernelError::PreparationRequired(
            state
                .context()
                .for_operation(KernelOperation::ExecutionAdmission),
        ))
    }

    pub(super) fn try_execute(
        &mut self,
        key: &CaseKey,
        fixture: FixtureExecutionCapabilities,
    ) -> Result<ExecutedCase, ExecutionFailure> {
        let Some(state) = self.cases.get(key) else {
            return Err(ExecutionFailure(Box::new(ExecutionFailureData {
                kind: ExecutionFailureKind::ExecutionUnavailable,
                context: KernelDiagnosticContext {
                    key: key.clone(),
                    phase: KernelPhase::Registered,
                    reproduction_selector: ReproductionSelector::new("unknown case")
                        .expect("valid diagnostic selector"),
                    activity: None,
                    operation: KernelOperation::DriverExecution,
                },
                admission: None,
                fixture,
                actual: None,
                public_readback: None,
                oracle_before: None,
            })));
        };
        let context = state
            .context()
            .for_operation(KernelOperation::DriverExecution);
        Err(ExecutionFailure(Box::new(ExecutionFailureData {
            kind: ExecutionFailureKind::PreparationRequired,
            context,
            admission: None,
            fixture,
            actual: None,
            public_readback: None,
            oracle_before: None,
        })))
    }

    pub(super) fn record_external_activity(
        &mut self,
        key: &CaseKey,
        activity: ExternalActivity,
    ) -> Result<(), KernelError> {
        let state = self
            .cases
            .get_mut(key)
            .ok_or_else(|| KernelError::UnknownCase(key.clone()))?;
        match state {
            RegistrationState::Registered { context, .. } => {
                *state =
                    RegistrationState::ExternalActivity(context.after_external_activity(activity));
                Ok(())
            }
            RegistrationState::ExternalActivity(context) => Err(KernelError::PreparationTooLate(
                context.for_operation(KernelOperation::RecordExternalActivity(activity)),
            )),
            RegistrationState::Prepared(context) => Err(KernelError::ExpectationAlreadyPrepared(
                context.for_operation(KernelOperation::RecordExternalActivity(activity)),
            )),
        }
    }

    pub(super) fn prepare(
        &mut self,
        key: &CaseKey,
        inputs: PreparationInputs,
    ) -> Result<PreparedCase, KernelError> {
        let state = self
            .cases
            .get_mut(key)
            .ok_or_else(|| KernelError::UnknownCase(key.clone()))?;
        let (mut registered, context) = match state {
            RegistrationState::Registered { case, context } => (
                case.take()
                    .expect("a registered phase retains its case authority"),
                context.clone(),
            ),
            RegistrationState::ExternalActivity(context) => {
                return Err(KernelError::PreparationTooLate(
                    context.for_operation(KernelOperation::ExpectationPreparation),
                ));
            }
            RegistrationState::Prepared(context) => {
                return Err(KernelError::ExpectationAlreadyPrepared(
                    context.for_operation(KernelOperation::ExpectationPreparation),
                ));
            }
        };

        let expectation = registered.provider.prepare(ExpectationContext {
            definition: &registered.definition,
            fixture_facts: &inputs.fixture_facts,
            public_pre_state: &inputs.public_pre_state,
            oracle_state: &inputs.oracle_state,
        });
        let expectation = match expectation {
            Ok(expectation) => expectation,
            Err(source) => {
                let error_context = context.for_operation(KernelOperation::ExpectationPreparation);
                *state = RegistrationState::Registered {
                    case: Some(registered),
                    context,
                };
                return Err(KernelError::ExpectationPreparationFailed {
                    context: error_context,
                    source,
                });
            }
        };

        *state = RegistrationState::Prepared(context.after_preparation());
        Ok(PreparedCase {
            permit: ExecutionPermit {
                key: registered.key.clone(),
            },
            key: registered.key,
            definition: registered.definition,
            metadata: registered.metadata,
            expectation,
            public_pre_state: inputs.public_pre_state,
            oracle_before: inputs.oracle_state,
            driver: registered.driver,
        })
    }

    fn registered_keys(&self) -> impl Iterator<Item = &CaseKey> {
        self.cases.keys()
    }

    fn known_obligations(&self) -> &BTreeSet<CoverageObligation> {
        &self.known_obligations
    }
}

fn validate_driver_binding(binding: DriverBindingDraft) -> Result<DriverBinding, RegistryError> {
    match binding {
        DriverBindingDraft::Ordinary { key, program } => program
            .map(DriverBinding::Ordinary)
            .ok_or(RegistryError::DeclarativeProgramRequired(key)),
        DriverBindingDraft::Exceptional {
            capability,
            justification,
            driver,
            ..
        } => {
            let capability = capability.ok_or(RegistryError::ExceptionalCapabilityRequired)?;
            let justification = justification
                .ok_or(RegistryError::ExceptionalJustificationRequired)
                .and_then(|value| ExceptionalJustification::new(&value))?;
            let driver = driver.ok_or(RegistryError::ExceptionalDriverRequired)?;
            Ok(DriverBinding::Exceptional {
                capability,
                justification,
                driver,
            })
        }
    }
}

pub(super) struct PreparationInputs {
    fixture_facts: FixtureFacts,
    public_pre_state: NormalizedPublicPreState,
    oracle_state: IndependentOracleState,
}

impl PreparationInputs {
    pub(super) fn new(
        fixture_facts: FixtureFacts,
        public_pre_state: NormalizedPublicPreState,
        oracle_state: IndependentOracleState,
    ) -> Self {
        Self {
            fixture_facts,
            public_pre_state,
            oracle_state,
        }
    }
}

pub(super) struct PreparedCase {
    key: CaseKey,
    definition: SemanticDefinition,
    metadata: CaseMetadata,
    expectation: PreparedExpectation,
    public_pre_state: NormalizedPublicPreState,
    oracle_before: IndependentOracleState,
    driver: DriverBinding,
    permit: ExecutionPermit,
}

impl PreparedCase {
    pub(super) fn admit_execution(self) -> ExecutionAdmission {
        ExecutionAdmission {
            key: self.key,
            definition: self.definition,
            metadata: self.metadata,
            expectation: self.expectation,
            public_pre_state: self.public_pre_state,
            oracle_before: self.oracle_before,
            driver: self.driver,
            permit: self.permit,
        }
    }
}

pub(super) struct ExecutionAdmission {
    key: CaseKey,
    definition: SemanticDefinition,
    metadata: CaseMetadata,
    expectation: PreparedExpectation,
    public_pre_state: NormalizedPublicPreState,
    oracle_before: IndependentOracleState,
    driver: DriverBinding,
    permit: ExecutionPermit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ExecutionFailureKind {
    ExecutionUnavailable,
    PreparationRequired,
    CaseKeyMismatch { requested: CaseKey },
    ReadbackRequestMismatch,
    FreshReadbackRequired { mutation: MutationKind },
    ReusedPublicReadback,
    ExecutionAlreadyConsumed,
}

struct ExecutionFailureData {
    kind: ExecutionFailureKind,
    context: KernelDiagnosticContext,
    admission: Option<ExecutionAdmission>,
    fixture: FixtureExecutionCapabilities,
    actual: Option<DriverExecution>,
    public_readback: Option<FreshPublicReadback>,
    oracle_before: Option<IndependentOracleState>,
}

pub(super) struct ExecutionFailure(Box<ExecutionFailureData>);

impl ExecutionFailure {
    pub(super) fn kind(&self) -> &ExecutionFailureKind {
        &self.0.kind
    }

    pub(super) fn context(&self) -> &KernelDiagnosticContext {
        &self.0.context
    }

    pub(super) fn resource_owner(&self) -> &ResourceOwner {
        &self.0.fixture.resource_owner
    }

    pub(super) fn actual(&self) -> Option<&DriverExecution> {
        self.0.actual.as_ref()
    }

    pub(super) fn public_readback(&self) -> Option<&FreshPublicReadback> {
        self.0.public_readback.as_ref()
    }

    pub(super) fn oracle_state(&self) -> Option<&IndependentOracleState> {
        self.0.oracle_before.as_ref().or_else(|| {
            self.0
                .admission
                .as_ref()
                .map(|admission| &admission.oracle_before)
        })
    }

    pub(super) fn into_retry(self) -> Option<(ExecutionAdmission, FixtureExecutionCapabilities)> {
        let failure = *self.0;
        failure
            .admission
            .map(|admission| (admission, failure.fixture))
    }
}

pub(super) struct ExecutedCase {
    key: CaseKey,
    metadata: CaseMetadata,
    expectation: PreparedExpectation,
    expected_public_pre_state: NormalizedPublicPreState,
    public_pre_state: NormalizedPublicPreState,
    oracle_before: IndependentOracleState,
    driver: DriverBinding,
    fixture: FixtureExecutionCapabilities,
    actual: DriverExecution,
    public_readback: FreshPublicReadback,
    durable_readback: Option<FreshDurableReadback>,
    context: KernelDiagnosticContext,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ComparisonFailureKind {
    RawResult,
    PublicReadback,
    Interruption,
}

struct ComparisonFailureData {
    kind: ComparisonFailureKind,
    executed: ExecutedCase,
    context: KernelDiagnosticContext,
}

pub(super) struct ComparisonFailure(Box<ComparisonFailureData>);

struct ReexecutionFailureData {
    executed: ExecutedCase,
    context: KernelDiagnosticContext,
}

pub(super) struct ReexecutionFailure(Box<ReexecutionFailureData>);

impl ReexecutionFailure {
    pub(super) fn kind(&self) -> ExecutionFailureKind {
        ExecutionFailureKind::ExecutionAlreadyConsumed
    }

    pub(super) fn context(&self) -> &KernelDiagnosticContext {
        &self.0.context
    }

    pub(super) fn resource_owner(&self) -> &ResourceOwner {
        &self.0.executed.fixture.resource_owner
    }

    pub(super) fn into_executed(self) -> ExecutedCase {
        self.0.executed
    }
}

impl ComparisonFailure {
    pub(super) fn kind(&self) -> ComparisonFailureKind {
        self.0.kind
    }

    pub(super) fn context(&self) -> &KernelDiagnosticContext {
        &self.0.context
    }

    pub(super) fn actual(&self) -> &DriverExecution {
        &self.0.executed.actual
    }

    pub(super) fn public_readback(&self) -> &FreshPublicReadback {
        &self.0.executed.public_readback
    }

    pub(super) fn resource_owner(&self) -> &ResourceOwner {
        &self.0.executed.fixture.resource_owner
    }

    pub(super) fn oracle_state(&self) -> &IndependentOracleState {
        &self.0.executed.oracle_before
    }
}

pub(super) struct ComparedCase {
    key: CaseKey,
    metadata: CaseMetadata,
    actual: DriverExecution,
    public_pre_state: NormalizedPublicPreState,
    public_readback: FreshPublicReadback,
    required_readback: PublicReadbackRequest,
    durable_readback: Option<FreshDurableReadback>,
    oracle_state: IndependentOracleState,
    driver: DriverBinding,
    fixture: FixtureExecutionCapabilities,
    context: KernelDiagnosticContext,
}

impl ComparedCase {
    pub(super) fn key(&self) -> &CaseKey {
        &self.key
    }

    pub(super) fn oracle_state(&self) -> &IndependentOracleState {
        &self.oracle_state
    }

    pub(super) fn metadata(&self) -> &CaseMetadata {
        &self.metadata
    }

    pub(super) fn actual(&self) -> &DriverExecution {
        &self.actual
    }

    pub(super) fn public_readback(&self) -> &FreshPublicReadback {
        &self.public_readback
    }

    pub(super) fn exceptional_capability(&self) -> Option<ExceptionalCapability> {
        match &self.driver {
            DriverBinding::Ordinary(_) => None,
            DriverBinding::Exceptional { capability, .. } => Some(*capability),
        }
    }

    pub(super) fn resource_owner(&self) -> &ResourceOwner {
        &self.fixture.resource_owner
    }

    pub(super) fn begin_cleanup(self) -> CleanupGuard {
        CleanupGuard { compared: self }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CleanupObservation {
    closed_resources: BTreeSet<FixtureResource>,
    residual_resources: BTreeSet<FixtureResource>,
    retained_diagnostic_fixture: bool,
}

impl CleanupObservation {
    pub(super) fn new(
        closed_resources: BTreeSet<FixtureResource>,
        residual_resources: BTreeSet<FixtureResource>,
        retained_diagnostic_fixture: bool,
    ) -> Self {
        Self {
            closed_resources,
            residual_resources,
            retained_diagnostic_fixture,
        }
    }

    pub(super) fn closed_resources(&self) -> &BTreeSet<FixtureResource> {
        &self.closed_resources
    }

    pub(super) fn residual_resources(&self) -> &BTreeSet<FixtureResource> {
        &self.residual_resources
    }

    pub(super) fn retained_diagnostic_fixture(&self) -> bool {
        self.retained_diagnostic_fixture
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum CleanupFailureKind {
    DiagnosticFixtureRetained,
    ResidualResources(BTreeSet<FixtureResource>),
    UnclosedResources(BTreeSet<FixtureResource>),
}

pub(super) struct CleanupGuard {
    compared: ComparedCase,
}

struct CleanupFailureData {
    kind: CleanupFailureKind,
    guard: CleanupGuard,
    context: KernelDiagnosticContext,
}

pub(super) struct CleanupFailure(Box<CleanupFailureData>);

impl CleanupFailure {
    pub(super) fn kind(&self) -> &CleanupFailureKind {
        &self.0.kind
    }

    pub(super) fn resource_owner(&self) -> &ResourceOwner {
        self.0.guard.compared.resource_owner()
    }

    pub(super) fn context(&self) -> &KernelDiagnosticContext {
        &self.0.context
    }

    pub(super) fn into_guard(self) -> CleanupGuard {
        self.0.guard
    }
}

pub(super) struct CleanupClosedCase {
    compared: ComparedCase,
    closure: CleanupObservation,
}

impl CleanupGuard {
    pub(super) fn close(
        self,
        observation: CleanupObservation,
    ) -> Result<CleanupClosedCase, CleanupFailure> {
        let failure_kind = if observation.retained_diagnostic_fixture {
            Some(CleanupFailureKind::DiagnosticFixtureRetained)
        } else if !observation.residual_resources.is_empty() {
            Some(CleanupFailureKind::ResidualResources(
                observation.residual_resources.clone(),
            ))
        } else {
            let unclosed = self
                .compared
                .fixture
                .resources
                .difference(&observation.closed_resources)
                .cloned()
                .collect::<BTreeSet<_>>();
            (!unclosed.is_empty()).then_some(CleanupFailureKind::UnclosedResources(unclosed))
        };
        if let Some(kind) = failure_kind {
            let context = self.compared.context.after_cleanup_failure();
            return Err(CleanupFailure(Box::new(CleanupFailureData {
                kind,
                guard: self,
                context,
            })));
        }
        Ok(CleanupClosedCase {
            compared: self.compared,
            closure: observation,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum DriverBindingEvidence {
    Declarative,
    Exceptional(ExceptionalCapability),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ReceiptEvidence {
    key: CaseKey,
    family: CaseFamily,
    trace: ExecutedOperationTrace,
    result: RawDriverResult,
    public_pre_state: NormalizedPublicPreState,
    public_readback: FreshPublicReadback,
    durable_readback: Option<Box<FreshDurableReadback>>,
    driver_readback_request: PublicReadbackRequest,
    required_readback: PublicReadbackRequest,
    interruption: Option<ActualInterruptionEvidence>,
    binding: DriverBindingEvidence,
    registered_resources: BTreeSet<FixtureResource>,
    cleanup: CleanupObservation,
}

pub(super) struct AuthoritativeCaseReceipt(Box<ReceiptEvidence>);

pub(super) struct MintedReceiptEvidenceView<'a>(&'a ReceiptEvidence);

impl AuthoritativeCaseReceipt {
    pub(super) fn view(&self) -> MintedReceiptEvidenceView<'_> {
        MintedReceiptEvidenceView(&self.0)
    }
}

impl<'a> MintedReceiptEvidenceView<'a> {
    pub(super) fn key(&self) -> &'a CaseKey {
        &self.0.key
    }

    pub(super) fn family(&self) -> &'a CaseFamily {
        &self.0.family
    }

    pub(super) fn operation_trace(&self) -> &'a ExecutedOperationTrace {
        &self.0.trace
    }

    pub(super) fn raw_result(&self) -> &'a RawDriverResult {
        &self.0.result
    }

    pub(super) fn public_pre_state(&self) -> &'a NormalizedPublicPreState {
        &self.0.public_pre_state
    }

    pub(super) fn public_readback(&self) -> &'a FreshPublicReadback {
        &self.0.public_readback
    }

    pub(super) fn durable_readback(&self) -> Option<&'a FreshDurableReadback> {
        self.0.durable_readback.as_deref()
    }

    pub(super) fn driver_readback_request(&self) -> &'a PublicReadbackRequest {
        &self.0.driver_readback_request
    }

    pub(super) fn required_readback(&self) -> &'a PublicReadbackRequest {
        &self.0.required_readback
    }

    pub(super) fn interruption(&self) -> Option<&'a ActualInterruptionEvidence> {
        self.0.interruption.as_ref()
    }

    pub(super) fn binding(&self) -> &'a DriverBindingEvidence {
        &self.0.binding
    }

    pub(super) fn registered_resources(&self) -> &'a BTreeSet<FixtureResource> {
        &self.0.registered_resources
    }

    pub(super) fn cleanup(&self) -> &'a CleanupObservation {
        &self.0.cleanup
    }
}

impl CleanupClosedCase {
    pub(super) fn mint_receipt(self) -> AuthoritativeCaseReceipt {
        let binding = match &self.compared.driver {
            DriverBinding::Ordinary(_) => DriverBindingEvidence::Declarative,
            DriverBinding::Exceptional { capability, .. } => {
                DriverBindingEvidence::Exceptional(*capability)
            }
        };
        AuthoritativeCaseReceipt(Box::new(ReceiptEvidence {
            key: self.compared.key,
            family: self.compared.metadata.family,
            trace: self.compared.actual.trace,
            result: self.compared.actual.raw_result,
            public_pre_state: self.compared.public_pre_state,
            driver_readback_request: self.compared.actual.readback_request,
            required_readback: self.compared.required_readback,
            interruption: self.compared.actual.interruption,
            public_readback: self.compared.public_readback,
            durable_readback: self.compared.durable_readback.map(Box::new),
            binding,
            registered_resources: self.compared.fixture.resources,
            cleanup: self.closure,
        }))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CoverageRequirement {
    obligation: CoverageObligation,
    family: CaseFamily,
    result: RawDriverResult,
    operation: Box<str>,
    public_pre_state: NormalizedPublicPreState,
    public_readback: NormalizedPublicReadback,
    readback_request: PublicReadbackRequest,
    required_readback: PublicReadbackRequest,
}

impl CoverageRequirement {
    pub(super) fn new(
        obligation: CoverageObligation,
        family: CaseFamily,
        result: RawDriverResult,
        operation: &str,
        public_pre_state: NormalizedPublicPreState,
        public_readback: NormalizedPublicReadback,
        readback_request: PublicReadbackRequest,
    ) -> Self {
        let required_readback = readback_request.clone();
        Self {
            obligation,
            family,
            result,
            operation: operation.into(),
            public_pre_state,
            public_readback,
            readback_request,
            required_readback,
        }
    }

    pub(super) fn with_required_readback(mut self, required_readback: &str) -> Self {
        self.required_readback = PublicReadbackRequest::new(required_readback);
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CoverageClaim {
    key: CaseKey,
    obligation: CoverageObligation,
}

impl CoverageClaim {
    pub(super) fn new(key: CaseKey, obligation: CoverageObligation) -> Self {
        Self { key, obligation }
    }
}

pub(super) enum CoverageSubmission {
    Receipt(AuthoritativeCaseReceipt),
    Claim(CoverageClaim),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum CoverageRejectionKind {
    NonAuthoritativeClaim,
    DuplicateReceipt(CaseKey),
    UnknownCase(CaseKey),
    MissingRequirement(CoverageObligation),
    FamilyMismatch(CoverageObligation),
    ResultMismatch(CoverageObligation),
    OperationMismatch(CoverageObligation),
    PublicPreStateMismatch(CoverageObligation),
    PublicReadbackMismatch(CoverageObligation),
    ReadbackBindingMismatch(CoverageObligation),
    CleanupNotClosed,
}

pub(super) struct CoverageRejection {
    kind: CoverageRejectionKind,
    receipt: Option<Box<AuthoritativeCaseReceipt>>,
    claim: Option<CoverageClaim>,
}

impl CoverageRejection {
    pub(super) fn kind(&self) -> &CoverageRejectionKind {
        &self.kind
    }

    pub(super) fn into_receipt(self) -> Option<AuthoritativeCaseReceipt> {
        self.receipt.map(|receipt| *receipt)
    }

    pub(super) fn claim(&self) -> Option<&CoverageClaim> {
        self.claim.as_ref()
    }
}

pub(super) struct CoverageCredit {
    receipt: Option<AuthoritativeCaseReceipt>,
    obligations: BTreeSet<CoverageObligation>,
}

impl CoverageCredit {
    pub(super) fn obligations(&self) -> &BTreeSet<CoverageObligation> {
        &self.obligations
    }

    pub(super) fn into_receipt(self) -> Option<AuthoritativeCaseReceipt> {
        self.receipt
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct UnexecutedObligation {
    key: CaseKey,
    obligation: CoverageObligation,
}

impl UnexecutedObligation {
    pub(super) fn key(&self) -> &CaseKey {
        &self.key
    }

    pub(super) fn obligation(&self) -> &CoverageObligation {
        &self.obligation
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CoverageIncomplete {
    unexecuted: BTreeSet<UnexecutedObligation>,
}

impl CoverageIncomplete {
    pub(super) fn unexecuted(&self) -> &BTreeSet<UnexecutedObligation> {
        &self.unexecuted
    }
}

pub(super) struct CoverageAudit {
    cases: BTreeMap<CaseKey, CoverageCaseAuthority>,
    requirements: BTreeMap<CoverageObligation, CoverageRequirement>,
    credited_cases: BTreeSet<CaseKey>,
    credited_obligations: BTreeSet<UnexecutedObligation>,
}

impl CoverageAudit {
    pub(super) fn new(registry: &CaseRegistry, requirements: Vec<CoverageRequirement>) -> Self {
        Self {
            cases: registry.coverage_cases.clone(),
            requirements: requirements
                .into_iter()
                .map(|requirement| (requirement.obligation.clone(), requirement))
                .collect(),
            credited_cases: BTreeSet::new(),
            credited_obligations: BTreeSet::new(),
        }
    }

    pub(super) fn admit(
        &mut self,
        submission: CoverageSubmission,
    ) -> Result<CoverageCredit, CoverageRejection> {
        let receipt = match submission {
            CoverageSubmission::Receipt(receipt) => receipt,
            CoverageSubmission::Claim(claim) => {
                return Err(CoverageRejection {
                    kind: CoverageRejectionKind::NonAuthoritativeClaim,
                    receipt: None,
                    claim: Some(claim),
                });
            }
        };
        let key = receipt.0.key.clone();
        let Some(case_authority) = self.cases.get(&key) else {
            return Err(reject_receipt(
                CoverageRejectionKind::UnknownCase(key),
                receipt,
            ));
        };
        if self.credited_cases.contains(&key) {
            return Err(reject_receipt(
                CoverageRejectionKind::DuplicateReceipt(key),
                receipt,
            ));
        }
        if receipt.0.cleanup.retained_diagnostic_fixture
            || !receipt.0.cleanup.residual_resources.is_empty()
            || receipt.0.cleanup.closed_resources != receipt.0.registered_resources
        {
            return Err(reject_receipt(
                CoverageRejectionKind::CleanupNotClosed,
                receipt,
            ));
        }

        for obligation in &case_authority.obligations {
            let Some(requirement) = self.requirements.get(obligation) else {
                return Err(reject_receipt(
                    CoverageRejectionKind::MissingRequirement(obligation.clone()),
                    receipt,
                ));
            };
            let mismatch = if receipt.0.family != case_authority.family
                || receipt.0.family != requirement.family
            {
                Some(CoverageRejectionKind::FamilyMismatch(obligation.clone()))
            } else if receipt.0.result != requirement.result {
                Some(CoverageRejectionKind::ResultMismatch(obligation.clone()))
            } else if !receipt
                .0
                .trace
                .0
                .iter()
                .any(|operation| operation.as_ref() == requirement.operation.as_ref())
            {
                Some(CoverageRejectionKind::OperationMismatch(obligation.clone()))
            } else if receipt.0.public_pre_state != requirement.public_pre_state {
                Some(CoverageRejectionKind::PublicPreStateMismatch(
                    obligation.clone(),
                ))
            } else if receipt.0.public_readback.normalized != requirement.public_readback {
                Some(CoverageRejectionKind::PublicReadbackMismatch(
                    obligation.clone(),
                ))
            } else if receipt.0.driver_readback_request != requirement.readback_request
                || receipt.0.public_readback.request != requirement.readback_request
                || receipt.0.required_readback != requirement.required_readback
            {
                Some(CoverageRejectionKind::ReadbackBindingMismatch(
                    obligation.clone(),
                ))
            } else {
                None
            };
            if let Some(kind) = mismatch {
                return Err(reject_receipt(kind, receipt));
            }
        }

        let obligations = case_authority.obligations.clone();
        self.credited_cases.insert(key.clone());
        self.credited_obligations
            .extend(
                obligations
                    .iter()
                    .cloned()
                    .map(|obligation| UnexecutedObligation {
                        key: key.clone(),
                        obligation,
                    }),
            );
        Ok(CoverageCredit {
            receipt: Some(receipt),
            obligations,
        })
    }

    pub(super) fn finish(&self) -> Result<(), CoverageIncomplete> {
        let expected = self
            .cases
            .iter()
            .flat_map(|(key, authority)| {
                authority
                    .obligations
                    .iter()
                    .cloned()
                    .map(|obligation| UnexecutedObligation {
                        key: key.clone(),
                        obligation,
                    })
            })
            .collect::<BTreeSet<_>>();
        let unexecuted = expected
            .difference(&self.credited_obligations)
            .cloned()
            .collect::<BTreeSet<_>>();
        if unexecuted.is_empty() {
            Ok(())
        } else {
            Err(CoverageIncomplete { unexecuted })
        }
    }
}

fn reject_receipt(
    kind: CoverageRejectionKind,
    receipt: AuthoritativeCaseReceipt,
) -> CoverageRejection {
    CoverageRejection {
        kind,
        receipt: Some(Box::new(receipt)),
        claim: None,
    }
}

impl ExecutionAdmission {
    pub(super) fn execute_for_key(
        mut self,
        requested_key: &CaseKey,
        mut fixture: FixtureExecutionCapabilities,
    ) -> Result<ExecutedCase, ExecutionFailure> {
        if requested_key != &self.key {
            let context = KernelDiagnosticContext {
                key: self.key.clone(),
                phase: KernelPhase::Prepared,
                reproduction_selector: self.metadata.reproduction_selector().clone(),
                activity: None,
                operation: KernelOperation::DriverExecution,
            };
            return Err(ExecutionFailure(Box::new(ExecutionFailureData {
                kind: ExecutionFailureKind::CaseKeyMismatch {
                    requested: requested_key.clone(),
                },
                context,
                admission: Some(self),
                fixture,
                actual: None,
                public_readback: None,
                oracle_before: None,
            })));
        }

        let mut actual = match &mut self.driver {
            DriverBinding::Ordinary(program) => {
                let Some(mut driver) = fixture.declarative_driver.take() else {
                    return Err(ExecutionFailure(Box::new(ExecutionFailureData {
                        kind: ExecutionFailureKind::ExecutionUnavailable,
                        context: KernelDiagnosticContext {
                            key: self.key,
                            phase: KernelPhase::Prepared,
                            reproduction_selector: self.metadata.reproduction_selector().clone(),
                            activity: None,
                            operation: KernelOperation::DriverExecution,
                        },
                        admission: None,
                        fixture,
                        actual: None,
                        public_readback: None,
                        oracle_before: Some(self.oracle_before),
                    })));
                };
                let actual = driver.execute(
                    self.permit,
                    ValidatedDriverBinding {
                        key: &self.key,
                        program: Some(program),
                        capability: None,
                    },
                    &mut fixture.driver_capabilities,
                );
                fixture.declarative_driver = Some(driver);
                actual
            }
            DriverBinding::Exceptional {
                capability, driver, ..
            } => driver.execute(
                self.permit,
                ValidatedDriverBinding {
                    key: &self.key,
                    program: None,
                    capability: Some(*capability),
                },
                &mut fixture.driver_capabilities,
            ),
        };

        if actual.readback_request != self.expectation.1.readback_request {
            return Err(ExecutionFailure(Box::new(ExecutionFailureData {
                kind: ExecutionFailureKind::ReadbackRequestMismatch,
                context: KernelDiagnosticContext {
                    key: self.key,
                    phase: KernelPhase::Executed,
                    reproduction_selector: self.metadata.reproduction_selector().clone(),
                    activity: Some(ExternalActivity::DriverCall),
                    operation: KernelOperation::PublicReadback,
                },
                admission: None,
                fixture,
                actual: Some(actual),
                public_readback: None,
                oracle_before: Some(self.oracle_before),
            })));
        }
        let public_pre_state = actual
            .public_pre_state
            .take()
            .unwrap_or_else(|| self.public_pre_state.clone());
        let durable_readback = actual.durable_readback.take();
        let Some(public_readback) = actual
            .public_readback
            .take()
            .or_else(|| fixture.public_readback.take())
        else {
            return Err(ExecutionFailure(Box::new(ExecutionFailureData {
                kind: ExecutionFailureKind::FreshReadbackRequired {
                    mutation: self.expectation.1.mutation,
                },
                context: KernelDiagnosticContext {
                    key: self.key,
                    phase: KernelPhase::Executed,
                    reproduction_selector: self.metadata.reproduction_selector().clone(),
                    activity: Some(ExternalActivity::DriverCall),
                    operation: KernelOperation::PublicReadback,
                },
                admission: None,
                fixture,
                actual: Some(actual),
                public_readback: None,
                oracle_before: Some(self.oracle_before),
            })));
        };
        if public_readback.request != self.expectation.1.readback_request {
            return Err(ExecutionFailure(Box::new(ExecutionFailureData {
                kind: ExecutionFailureKind::ReadbackRequestMismatch,
                context: KernelDiagnosticContext {
                    key: self.key,
                    phase: KernelPhase::Executed,
                    reproduction_selector: self.metadata.reproduction_selector().clone(),
                    activity: Some(ExternalActivity::DriverCall),
                    operation: KernelOperation::PublicReadback,
                },
                admission: None,
                fixture,
                actual: Some(actual),
                public_readback: Some(public_readback),
                oracle_before: Some(self.oracle_before),
            })));
        }
        if public_readback.observation <= self.expectation.1.public_pre_observation {
            return Err(ExecutionFailure(Box::new(ExecutionFailureData {
                kind: ExecutionFailureKind::ReusedPublicReadback,
                context: KernelDiagnosticContext {
                    key: self.key,
                    phase: KernelPhase::Executed,
                    reproduction_selector: self.metadata.reproduction_selector().clone(),
                    activity: Some(ExternalActivity::DriverCall),
                    operation: KernelOperation::PublicReadback,
                },
                admission: None,
                fixture,
                actual: Some(actual),
                public_readback: Some(public_readback),
                oracle_before: Some(self.oracle_before),
            })));
        }
        let context = KernelDiagnosticContext {
            key: self.key.clone(),
            phase: KernelPhase::Prepared,
            reproduction_selector: self.metadata.reproduction_selector().clone(),
            activity: None,
            operation: KernelOperation::ExecutionAdmission,
        }
        .after_execution();
        Ok(ExecutedCase {
            key: self.key,
            metadata: self.metadata,
            expectation: self.expectation,
            expected_public_pre_state: self.public_pre_state,
            public_pre_state,
            oracle_before: self.oracle_before,
            driver: self.driver,
            fixture,
            actual,
            public_readback,
            durable_readback,
            context,
        })
    }
}

impl ExecutedCase {
    pub(super) fn try_execute_again(self) -> Result<Self, ReexecutionFailure> {
        let context = self.context.for_operation(KernelOperation::DriverExecution);
        Err(ReexecutionFailure(Box::new(ReexecutionFailureData {
            executed: self,
            context,
        })))
    }

    pub(super) fn compare(self) -> Result<ComparedCase, ComparisonFailure> {
        let failure_kind = if self.actual.raw_result != self.expectation.1.raw_result {
            Some(ComparisonFailureKind::RawResult)
        } else if self.public_pre_state != self.expected_public_pre_state
            || self.public_readback.normalized != self.expectation.1.public_readback
            || !durable_readback_matches(
                self.expectation.1.durable_readback,
                self.durable_readback.as_ref(),
            )
        {
            Some(ComparisonFailureKind::PublicReadback)
        } else if !interruption_matches(
            self.expectation.1.interruption.as_ref(),
            self.actual.interruption.as_ref(),
        ) {
            Some(ComparisonFailureKind::Interruption)
        } else {
            None
        };
        if let Some(kind) = failure_kind {
            let context = self.context.after_comparison_failure();
            return Err(ComparisonFailure(Box::new(ComparisonFailureData {
                kind,
                executed: self,
                context,
            })));
        }
        let oracle_state = match &self.expectation.1.oracle_closure {
            OracleClosure::Successor(successor) => successor.clone(),
            OracleClosure::NoEffect => self.oracle_before.clone(),
        };
        Ok(ComparedCase {
            key: self.key,
            metadata: self.metadata,
            actual: self.actual,
            public_pre_state: self.public_pre_state,
            public_readback: self.public_readback,
            required_readback: self.expectation.1.required_readback,
            durable_readback: self.durable_readback,
            oracle_state,
            driver: self.driver,
            fixture: self.fixture,
            context: self.context.after_comparison(),
        })
    }
}

fn interruption_matches(
    expected: Option<&ExpectedInterruptionEvidence>,
    actual: Option<&ActualInterruptionEvidence>,
) -> bool {
    match (expected, actual) {
        (None, None) => true,
        (Some(expected), Some(actual)) => expected.matches(actual),
        _ => false,
    }
}

fn durable_readback_matches(
    expectation: Option<DurableReadbackExpectation>,
    actual: Option<&FreshDurableReadback>,
) -> bool {
    match (expectation, actual) {
        (None, None) => true,
        (Some(DurableReadbackExpectation::NoEffect), Some(actual)) => {
            actual.pre_state == actual.post_state
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use super::*;

    struct IndependentProvider;

    impl sealed::ExpectationProvider for IndependentProvider {}

    impl ExpectationProvider for IndependentProvider {
        fn prepare(
            &mut self,
            context: ExpectationContext<'_>,
        ) -> Result<PreparedExpectation, ExpectationPreparationError> {
            Ok(PreparedExpectation::seal(&format!(
                "{}:{}:{}:{}",
                context.definition().0,
                context.fixture_facts().0,
                context.public_pre_state().0,
                context.oracle_state().0
            )))
        }
    }

    struct ExceptionalDriver;

    impl sealed::CaseDriver for ExceptionalDriver {}

    impl CaseDriver for ExceptionalDriver {
        fn execute(
            &mut self,
            permit: ExecutionPermit,
            binding: ValidatedDriverBinding<'_>,
            _capabilities: &mut DriverExecutionCapabilities,
        ) -> DriverExecution {
            assert_eq!(permit.key(), binding.key());
            assert!(binding.capability().is_some());
            assert!(binding.program().is_none());
            DriverExecution::new(
                ExecutedOperationTrace::new(&["private-interruption"]),
                RawDriverResult::new("accepted"),
                PublicReadbackRequest::new("public-status"),
            )
        }
    }

    struct ExecutionProvider {
        expectation: Option<ExecutionExpectation>,
    }

    impl sealed::ExpectationProvider for ExecutionProvider {}

    impl ExpectationProvider for ExecutionProvider {
        fn prepare(
            &mut self,
            _context: ExpectationContext<'_>,
        ) -> Result<PreparedExpectation, ExpectationPreparationError> {
            Ok(PreparedExpectation::for_execution(
                "independently-prepared",
                self.expectation
                    .take()
                    .expect("one independently prepared expectation"),
            ))
        }
    }

    struct CountingExecutionProvider {
        calls: Rc<Cell<usize>>,
        expectation: Option<ExecutionExpectation>,
    }

    impl sealed::ExpectationProvider for CountingExecutionProvider {}

    impl ExpectationProvider for CountingExecutionProvider {
        fn prepare(
            &mut self,
            _context: ExpectationContext<'_>,
        ) -> Result<PreparedExpectation, ExpectationPreparationError> {
            self.calls.set(self.calls.get() + 1);
            Ok(PreparedExpectation::for_execution(
                "independently-prepared",
                self.expectation
                    .take()
                    .expect("one independently prepared expectation"),
            ))
        }
    }

    struct RecordingDriver {
        calls: Rc<Cell<usize>>,
        actual: DriverExecution,
    }

    impl sealed::CaseDriver for RecordingDriver {}

    impl CaseDriver for RecordingDriver {
        fn execute(
            &mut self,
            permit: ExecutionPermit,
            binding: ValidatedDriverBinding<'_>,
            _capabilities: &mut DriverExecutionCapabilities,
        ) -> DriverExecution {
            assert_eq!(permit.key(), binding.key());
            assert!(binding.program().is_none());
            assert!(binding.capability().is_some());
            self.calls.set(self.calls.get() + 1);
            self.actual.clone()
        }
    }

    struct DeclarativeRecordingDriver {
        calls: Rc<Cell<usize>>,
        actual: DriverExecution,
    }

    impl sealed::CaseDriver for DeclarativeRecordingDriver {}

    impl CaseDriver for DeclarativeRecordingDriver {
        fn execute(
            &mut self,
            permit: ExecutionPermit,
            binding: ValidatedDriverBinding<'_>,
            _capabilities: &mut DriverExecutionCapabilities,
        ) -> DriverExecution {
            assert_eq!(permit.key(), binding.key());
            assert_eq!(binding.capability(), None);
            assert_eq!(
                binding.program(),
                DeclarativeProgram::new(&["read-public-status"]).as_ref()
            );
            self.calls.set(self.calls.get() + 1);
            self.actual.clone()
        }
    }

    struct UnavailableProvider;

    impl sealed::ExpectationProvider for UnavailableProvider {}

    impl ExpectationProvider for UnavailableProvider {
        fn prepare(
            &mut self,
            _context: ExpectationContext<'_>,
        ) -> Result<PreparedExpectation, ExpectationPreparationError> {
            Err(ExpectationPreparationError::IndependentOracleUnavailable)
        }
    }

    fn key(case_id: &str) -> CaseKey {
        CaseKey::new(
            ScenarioId::new("kernel-registration").expect("valid scenario ID"),
            CaseId::new(case_id).expect("valid case ID"),
        )
    }

    fn obligation() -> CoverageObligation {
        CoverageObligation::new("registration-authority").expect("valid obligation")
    }

    fn metadata() -> CaseMetadata {
        CaseMetadata::new(
            MinimumTier::Fast,
            Platform::All,
            CaseFamily::new("lifecycle").expect("valid family"),
            ReproductionSelector::new(
                "cargo test --offline --locked --test mcp_conformance kernel-registration",
            )
            .expect("valid reproduction selector"),
            BTreeSet::from([obligation()]),
        )
        .expect("complete metadata")
    }

    fn registration(case_id: &str) -> CaseRegistration {
        CaseRegistration::new(
            key(case_id),
            SemanticDefinition::new("registered-semantic-definition"),
            metadata(),
        )
    }

    fn expectation(case_id: &str) -> ExpectationBinding {
        ExpectationBinding::new(key(case_id), Box::new(IndependentProvider))
    }

    fn ordinary_driver(case_id: &str) -> DriverBindingDraft {
        DriverBindingDraft::ordinary(
            key(case_id),
            DeclarativeProgram::new(&["read-public-status"]),
        )
    }

    fn known_obligations() -> BTreeSet<CoverageObligation> {
        BTreeSet::from([obligation()])
    }

    fn preparation_inputs() -> PreparationInputs {
        PreparationInputs::new(
            FixtureFacts::new("fixture-facts"),
            NormalizedPublicPreState::new("normalized-pre-state"),
            IndependentOracleState::new("independent-oracle"),
        )
    }

    fn execution_expectation(
        mutation: MutationKind,
        raw_result: &str,
        public_readback: &str,
        oracle_closure: OracleClosure,
    ) -> ExecutionExpectation {
        ExecutionExpectation::new(
            mutation,
            RawDriverResult::new(raw_result),
            PublicReadbackRequest::new("public-status"),
            NormalizedPublicReadback::new(public_readback),
            7,
            oracle_closure,
        )
    }

    fn driver_execution(raw_result: &str) -> DriverExecution {
        DriverExecution::new(
            ExecutedOperationTrace::new(&["admin-correct", "public-status"]),
            RawDriverResult::new(raw_result),
            PublicReadbackRequest::new("public-status"),
        )
    }

    fn execution_registry(
        case_id: &str,
        prepared: ExecutionExpectation,
        actual: DriverExecution,
        calls: Rc<Cell<usize>>,
    ) -> CaseRegistry {
        CaseRegistry::validate(
            known_obligations(),
            vec![registration(case_id)],
            vec![ExpectationBinding::new(
                key(case_id),
                Box::new(ExecutionProvider {
                    expectation: Some(prepared),
                }),
            )],
            vec![DriverBindingDraft::exceptional(
                key(case_id),
                Some(ExceptionalCapability::PrivateInterruption),
                Some("records one bounded driver execution".into()),
                Some(Box::new(RecordingDriver { calls, actual })),
            )],
        )
        .unwrap_or_else(|_| panic!("valid execution registry"))
    }

    fn execution_fixture(
        public_readback: Option<FreshPublicReadback>,
    ) -> FixtureExecutionCapabilities {
        FixtureExecutionCapabilities::new(ResourceOwner::new("fixture-TOP-01"), public_readback)
    }

    fn fresh_readback(value: &str) -> FreshPublicReadback {
        FreshPublicReadback::new(
            PublicReadbackRequest::new("public-status"),
            8,
            NormalizedPublicReadback::new(value),
        )
    }

    fn fixture_resources() -> BTreeSet<FixtureResource> {
        ["runtime", "database", "sidecar"]
            .into_iter()
            .map(FixtureResource::new)
            .collect()
    }

    fn coverage_requirement() -> CoverageRequirement {
        CoverageRequirement::new(
            obligation(),
            CaseFamily::new("lifecycle").expect("valid family"),
            RawDriverResult::new("accepted"),
            "admin-correct",
            NormalizedPublicPreState::new("normalized-pre-state"),
            NormalizedPublicReadback::new("normalized-successor"),
            PublicReadbackRequest::new("public-status"),
        )
    }

    struct ActualEvidence<'a> {
        family: &'a str,
        result: &'a str,
        operations: &'a [&'a str],
        public_pre_state: &'a str,
        public_readback: &'a str,
        readback_request: &'a str,
        exceptional: bool,
    }

    fn case_with_actual_evidence(
        case_id: &str,
        evidence: ActualEvidence<'_>,
    ) -> (CoverageAudit, ComparedCase) {
        let case_key = key(case_id);
        let case_metadata = CaseMetadata::new(
            MinimumTier::Fast,
            Platform::All,
            CaseFamily::new(evidence.family).expect("valid family"),
            ReproductionSelector::new("stable lifecycle rerun").expect("valid selector"),
            BTreeSet::from([obligation()]),
        )
        .expect("complete metadata");
        let expectation = ExecutionExpectation::new(
            MutationKind::Administrative,
            RawDriverResult::new(evidence.result),
            PublicReadbackRequest::new(evidence.readback_request),
            NormalizedPublicReadback::new(evidence.public_readback),
            7,
            OracleClosure::Successor(IndependentOracleState::new("successor-oracle")),
        );
        let actual = DriverExecution::new(
            ExecutedOperationTrace::new(evidence.operations),
            RawDriverResult::new(evidence.result),
            PublicReadbackRequest::new(evidence.readback_request),
        );
        let calls = Rc::new(Cell::new(0));
        let driver = if evidence.exceptional {
            DriverBindingDraft::exceptional(
                case_key.clone(),
                Some(ExceptionalCapability::PrivateInterruption),
                Some("requires one bounded private interruption".into()),
                Some(Box::new(RecordingDriver {
                    calls: calls.clone(),
                    actual: actual.clone(),
                })),
            )
        } else {
            DriverBindingDraft::ordinary(
                case_key.clone(),
                DeclarativeProgram::new(&["read-public-status"]),
            )
        };
        let mut registry = CaseRegistry::validate(
            known_obligations(),
            vec![CaseRegistration::new(
                case_key.clone(),
                SemanticDefinition::new("registered-semantic-definition"),
                case_metadata,
            )],
            vec![ExpectationBinding::new(
                case_key.clone(),
                Box::new(ExecutionProvider {
                    expectation: Some(expectation),
                }),
            )],
            vec![driver],
        )
        .unwrap_or_else(|_| panic!("valid lifecycle registry"));
        let audit = CoverageAudit::new(&registry, vec![coverage_requirement()]);
        let fixture = if evidence.exceptional {
            FixtureExecutionCapabilities::new(
                ResourceOwner::new(&format!("fixture-{case_id}")),
                Some(FreshPublicReadback::new(
                    PublicReadbackRequest::new(evidence.readback_request),
                    8,
                    NormalizedPublicReadback::new(evidence.public_readback),
                )),
            )
        } else {
            FixtureExecutionCapabilities::with_declarative_driver(
                ResourceOwner::new(&format!("fixture-{case_id}")),
                Some(FreshPublicReadback::new(
                    PublicReadbackRequest::new(evidence.readback_request),
                    8,
                    NormalizedPublicReadback::new(evidence.public_readback),
                )),
                Box::new(DeclarativeRecordingDriver {
                    calls: calls.clone(),
                    actual,
                }),
            )
        }
        .with_resources(fixture_resources());
        let compared = registry
            .prepare(
                &case_key,
                PreparationInputs::new(
                    FixtureFacts::new("fixture-facts"),
                    NormalizedPublicPreState::new(evidence.public_pre_state),
                    IndependentOracleState::new("independent-oracle"),
                ),
            )
            .expect("independent expectation preparation succeeds")
            .admit_execution()
            .execute_for_key(&case_key, fixture)
            .unwrap_or_else(|_| panic!("actual execution and readback are retained"))
            .compare()
            .unwrap_or_else(|_| panic!("actual evidence matches independent case expectation"));
        assert_eq!(calls.get(), 1);
        (audit, compared)
    }

    fn ordinary_case() -> (CoverageAudit, ComparedCase) {
        case_with_actual_evidence(
            "TOP-01",
            ActualEvidence {
                family: "lifecycle",
                result: "accepted",
                operations: &["admin-correct", "public-status"],
                public_pre_state: "normalized-pre-state",
                public_readback: "normalized-successor",
                readback_request: "public-status",
                exceptional: false,
            },
        )
    }

    fn unexecuted_audit(case_id: &str) -> CoverageAudit {
        let calls = Rc::new(Cell::new(0));
        let registry = execution_registry(
            case_id,
            execution_expectation(
                MutationKind::Administrative,
                "accepted",
                "normalized-successor",
                OracleClosure::Successor(IndependentOracleState::new("successor-oracle")),
            ),
            driver_execution("accepted"),
            calls.clone(),
        );
        let audit = CoverageAudit::new(&registry, vec![coverage_requirement()]);
        assert_eq!(calls.get(), 0, "registration does not execute the driver");
        audit
    }

    fn close_and_mint(compared: ComparedCase) -> AuthoritativeCaseReceipt {
        compared
            .begin_cleanup()
            .close(CleanupObservation::new(
                fixture_resources(),
                BTreeSet::new(),
                false,
            ))
            .unwrap_or_else(|_| panic!("all registered resources close without residue"))
            .mint_receipt()
    }

    fn rejection_kind(result: Result<CoverageCredit, CoverageRejection>) -> CoverageRejectionKind {
        match result {
            Err(rejection) => rejection.kind().clone(),
            Ok(_) => panic!("coverage was awarded to rejected evidence"),
        }
    }

    #[test]
    fn minted_receipt_view_retains_actual_execution_and_cleanup_evidence() {
        let (_, compared) = ordinary_case();
        let receipt = close_and_mint(compared);
        let view = receipt.view();

        assert_eq!(view.key().scenario_id().as_str(), "kernel-registration");
        assert_eq!(view.key().case_id().as_str(), "TOP-01");
        assert_eq!(view.family().as_str(), "lifecycle");
        assert_eq!(
            view.operation_trace()
                .operations()
                .iter()
                .map(Box::as_ref)
                .collect::<Vec<_>>(),
            ["admin-correct", "public-status"],
            "the minted view retains the actual driver operation trace"
        );
        assert_eq!(view.raw_result().as_str(), "accepted");
        assert_eq!(view.public_pre_state().as_str(), "normalized-pre-state");
        assert_eq!(view.public_readback().request().as_str(), "public-status");
        assert_eq!(view.public_readback().observation(), 8);
        assert_eq!(
            view.public_readback().normalized().as_str(),
            "normalized-successor"
        );
        assert_eq!(view.driver_readback_request().as_str(), "public-status");
        assert_eq!(view.binding(), &DriverBindingEvidence::Declarative);
        assert_eq!(view.registered_resources(), &fixture_resources());
        assert_eq!(view.cleanup().closed_resources(), &fixture_resources());
        assert!(view.cleanup().residual_resources().is_empty());
        assert!(!view.cleanup().retained_diagnostic_fixture());
        assert_eq!(
            view.registered_resources()
                .iter()
                .map(FixtureResource::as_str)
                .collect::<Vec<_>>(),
            ["database", "runtime", "sidecar"]
        );

        let (_, exceptional_compared) = case_with_actual_evidence(
            "RES-03",
            ActualEvidence {
                family: "lifecycle",
                result: "accepted",
                operations: &["private-interruption", "public-status"],
                public_pre_state: "normalized-pre-state",
                public_readback: "normalized-successor",
                readback_request: "public-status",
                exceptional: true,
            },
        );
        let exceptional_receipt = close_and_mint(exceptional_compared);
        assert_eq!(
            exceptional_receipt.view().binding(),
            &DriverBindingEvidence::Exceptional(ExceptionalCapability::PrivateInterruption)
        );
    }

    #[test]
    fn pre_cleanup_or_forged_values_cannot_create_receipt_view() {
        let (mut audit, compared) = ordinary_case();
        let cleanup_failure = match compared.begin_cleanup().close(CleanupObservation::new(
            fixture_resources(),
            BTreeSet::new(),
            true,
        )) {
            Err(failure) => failure,
            Ok(_) => panic!("retained diagnostics cannot close cleanup"),
        };
        assert_eq!(
            cleanup_failure.kind(),
            &CleanupFailureKind::DiagnosticFixtureRetained
        );

        let rejected_claim = match audit.admit(CoverageSubmission::Claim(CoverageClaim::new(
            key("TOP-01"),
            obligation(),
        ))) {
            Err(rejection) => rejection,
            Ok(_) => panic!("a claim without execution cannot earn coverage"),
        };
        assert_eq!(
            rejected_claim.kind(),
            &CoverageRejectionKind::NonAuthoritativeClaim
        );
        assert!(rejected_claim.claim().is_some());
        assert!(
            rejected_claim.into_receipt().is_none(),
            "a rejected claim cannot yield the receipt required to create a view"
        );

        let receipt = cleanup_failure
            .into_guard()
            .close(CleanupObservation::new(
                fixture_resources(),
                BTreeSet::new(),
                false,
            ))
            .unwrap_or_else(|_| panic!("zero-residue cleanup closes after diagnostic retry"))
            .mint_receipt();
        assert_eq!(receipt.view().key(), &key("TOP-01"));
    }

    #[test]
    fn receipt_is_unavailable_until_comparison_and_cleanup_close() {
        let mut unexecuted = unexecuted_audit("TOP-01");
        let before_comparison = unexecuted.admit(CoverageSubmission::Claim(CoverageClaim::new(
            key("TOP-01"),
            obligation(),
        )));
        assert_eq!(
            rejection_kind(before_comparison),
            CoverageRejectionKind::NonAuthoritativeClaim,
            "registration and labels cannot substitute for executed comparison"
        );

        let (mut audit, compared) = ordinary_case();

        let early = audit.admit(CoverageSubmission::Claim(CoverageClaim::new(
            key("TOP-01"),
            obligation(),
        )));
        assert_eq!(
            rejection_kind(early),
            CoverageRejectionKind::NonAuthoritativeClaim,
            "compared evidence without cleanup closure is not a receipt"
        );

        let receipt = close_and_mint(compared);
        assert_eq!(receipt.0.key, key("TOP-01"));
        assert_eq!(receipt.0.family, CaseFamily::new("lifecycle").unwrap());
        assert_eq!(
            receipt.0.trace,
            ExecutedOperationTrace::new(&["admin-correct", "public-status"])
        );
        assert_eq!(receipt.0.result, RawDriverResult::new("accepted"));
        assert_eq!(
            receipt.0.public_pre_state,
            NormalizedPublicPreState::new("normalized-pre-state")
        );
        assert_eq!(
            receipt.0.public_readback.normalized(),
            &NormalizedPublicReadback::new("normalized-successor")
        );
        assert_eq!(
            receipt.0.driver_readback_request,
            PublicReadbackRequest::new("public-status")
        );
        assert_eq!(receipt.0.binding, DriverBindingEvidence::Declarative);
        assert_eq!(receipt.0.cleanup.closed_resources, fixture_resources());

        let credit = audit
            .admit(CoverageSubmission::Receipt(receipt))
            .unwrap_or_else(|_| panic!("cleanup-closed receipt earns its exact obligation"));
        assert_eq!(credit.obligations(), &BTreeSet::from([obligation()]));
    }

    #[test]
    fn retained_or_residual_fixture_cannot_mint_receipt() {
        for (observation, expected_kind) in [
            (
                CleanupObservation::new(fixture_resources(), BTreeSet::new(), true),
                CleanupFailureKind::DiagnosticFixtureRetained,
            ),
            (
                CleanupObservation::new(
                    fixture_resources(),
                    BTreeSet::from([FixtureResource::new("database-sidecar")]),
                    false,
                ),
                CleanupFailureKind::ResidualResources(BTreeSet::from([FixtureResource::new(
                    "database-sidecar",
                )])),
            ),
            (
                CleanupObservation::new(
                    BTreeSet::from([FixtureResource::new("runtime")]),
                    BTreeSet::new(),
                    false,
                ),
                CleanupFailureKind::UnclosedResources(BTreeSet::from([
                    FixtureResource::new("database"),
                    FixtureResource::new("sidecar"),
                ])),
            ),
        ] {
            let (_, compared) = ordinary_case();
            let failure = match compared.begin_cleanup().close(observation) {
                Err(failure) => failure,
                Ok(_) => panic!("retained, residual, or unclosed resources minted a receipt"),
            };
            assert_eq!(failure.kind(), &expected_kind);
            assert_eq!(failure.context().key(), &key("TOP-01"));
            assert_eq!(failure.context().phase(), KernelPhase::CleanupFailed);
            assert_eq!(failure.context().operation(), KernelOperation::Cleanup);
            assert_eq!(
                failure.context().reproduction_selector().0.as_ref(),
                "stable lifecycle rerun"
            );
            assert_eq!(
                failure.resource_owner(),
                &ResourceOwner::new("fixture-TOP-01")
            );

            let receipt = failure
                .into_guard()
                .close(CleanupObservation::new(
                    fixture_resources(),
                    BTreeSet::new(),
                    false,
                ))
                .unwrap_or_else(|_| panic!("failed cleanup retains ownership for retry"))
                .mint_receipt();
            assert_eq!(receipt.0.key, key("TOP-01"));
        }
    }

    #[test]
    fn duplicate_forged_or_unknown_receipts_receive_no_coverage_credit() {
        let (mut audit, compared) = ordinary_case();
        assert_eq!(
            rejection_kind(audit.admit(CoverageSubmission::Claim(CoverageClaim::new(
                key("TOP-01"),
                obligation(),
            )))),
            CoverageRejectionKind::NonAuthoritativeClaim
        );

        let (_, unknown_compared) = case_with_actual_evidence(
            "TOP-99",
            ActualEvidence {
                family: "lifecycle",
                result: "accepted",
                operations: &["admin-correct", "public-status"],
                public_pre_state: "normalized-pre-state",
                public_readback: "normalized-successor",
                readback_request: "public-status",
                exceptional: false,
            },
        );
        let unknown_receipt = close_and_mint(unknown_compared);
        let unknown = match audit.admit(CoverageSubmission::Receipt(unknown_receipt)) {
            Err(rejection) => rejection,
            Ok(_) => panic!("unknown receipt earned coverage"),
        };
        assert_eq!(
            unknown.kind(),
            &CoverageRejectionKind::UnknownCase(key("TOP-99"))
        );
        assert_eq!(
            unknown
                .into_receipt()
                .expect("unknown rejection retains receipt authority")
                .0
                .key,
            key("TOP-99")
        );

        let credit = audit
            .admit(CoverageSubmission::Receipt(close_and_mint(compared)))
            .unwrap_or_else(|_| panic!("first exact receipt earns credit"));
        let receipt = credit
            .into_receipt()
            .expect("credit retains the authoritative receipt");
        let duplicate = audit.admit(CoverageSubmission::Receipt(receipt));
        assert_eq!(
            rejection_kind(duplicate),
            CoverageRejectionKind::DuplicateReceipt(key("TOP-01"))
        );
    }

    #[test]
    fn exceptional_driver_cannot_certify_its_own_coverage() {
        let (mut audit, compared) = case_with_actual_evidence(
            "RES-03",
            ActualEvidence {
                family: "lifecycle",
                result: "accepted",
                operations: &["admin-correct", "public-status"],
                public_pre_state: "normalized-pre-state",
                public_readback: "normalized-successor",
                readback_request: "public-status",
                exceptional: true,
            },
        );
        assert_eq!(
            compared.exceptional_capability(),
            Some(ExceptionalCapability::PrivateInterruption)
        );
        let driver_claim = match audit.admit(CoverageSubmission::Claim(CoverageClaim::new(
            key("RES-03"),
            obligation(),
        ))) {
            Err(rejection) => rejection,
            Ok(_) => panic!("exceptional driver claim earned coverage"),
        };
        assert_eq!(
            driver_claim.kind(),
            &CoverageRejectionKind::NonAuthoritativeClaim
        );
        let retained_claim = driver_claim
            .claim()
            .expect("rejected driver claim remains actionable");
        assert_eq!(retained_claim.key, key("RES-03"));
        assert_eq!(retained_claim.obligation, obligation());

        let receipt = close_and_mint(compared);
        assert_eq!(
            receipt.0.binding,
            DriverBindingEvidence::Exceptional(ExceptionalCapability::PrivateInterruption)
        );
        let credit = audit
            .admit(CoverageSubmission::Receipt(receipt))
            .unwrap_or_else(|_| panic!("shared cleanup/audit lifecycle admits exceptional case"));
        assert_eq!(credit.obligations(), &BTreeSet::from([obligation()]));
        assert_eq!(audit.finish(), Ok(()));
    }

    #[test]
    fn case_label_without_authoritative_receipt_earns_no_credit() {
        let mut audit = unexecuted_audit("TOP-01");
        assert_eq!(
            rejection_kind(audit.admit(CoverageSubmission::Claim(CoverageClaim::new(
                key("TOP-01"),
                obligation(),
            )))),
            CoverageRejectionKind::NonAuthoritativeClaim
        );
    }

    #[test]
    fn registered_but_unexecuted_obligation_remains_incomplete() {
        let audit = unexecuted_audit("TOP-01");
        let incomplete = audit
            .finish()
            .expect_err("registration without actual receipt remains unexecuted");
        assert_eq!(
            incomplete.unexecuted(),
            &BTreeSet::from([UnexecutedObligation {
                key: key("TOP-01"),
                obligation: obligation(),
            }])
        );
    }

    #[test]
    fn mismatched_actual_family_result_operation_or_readback_evidence_earns_no_credit() {
        for (family, result, operations, pre_state, readback, request, expected_rejection) in [
            (
                "replanning",
                "accepted",
                vec!["admin-correct", "public-status"],
                "normalized-pre-state",
                "normalized-successor",
                "public-status",
                CoverageRejectionKind::FamilyMismatch(obligation()),
            ),
            (
                "lifecycle",
                "rejected",
                vec!["admin-correct", "public-status"],
                "normalized-pre-state",
                "normalized-successor",
                "public-status",
                CoverageRejectionKind::ResultMismatch(obligation()),
            ),
            (
                "lifecycle",
                "accepted",
                vec!["coordinator-status"],
                "normalized-pre-state",
                "normalized-successor",
                "public-status",
                CoverageRejectionKind::OperationMismatch(obligation()),
            ),
            (
                "lifecycle",
                "accepted",
                vec!["admin-correct", "public-status"],
                "different-pre-state",
                "normalized-successor",
                "public-status",
                CoverageRejectionKind::PublicPreStateMismatch(obligation()),
            ),
            (
                "lifecycle",
                "accepted",
                vec!["admin-correct", "public-status"],
                "normalized-pre-state",
                "different-successor",
                "public-status",
                CoverageRejectionKind::PublicReadbackMismatch(obligation()),
            ),
            (
                "lifecycle",
                "accepted",
                vec!["admin-correct", "public-status"],
                "normalized-pre-state",
                "normalized-successor",
                "different-status",
                CoverageRejectionKind::ReadbackBindingMismatch(obligation()),
            ),
        ] {
            let (mut audit, compared) = case_with_actual_evidence(
                "TOP-01",
                ActualEvidence {
                    family,
                    result,
                    operations: &operations,
                    public_pre_state: pre_state,
                    public_readback: readback,
                    readback_request: request,
                    exceptional: false,
                },
            );
            let rejection = audit.admit(CoverageSubmission::Receipt(close_and_mint(compared)));
            assert_eq!(rejection_kind(rejection), expected_rejection);
        }
    }

    #[test]
    fn execution_without_prepared_expectation_is_rejected_before_driver_call() {
        let calls = Rc::new(Cell::new(0));
        let mut registry = execution_registry(
            "TOP-01",
            execution_expectation(
                MutationKind::Ordinary,
                "accepted",
                "normalized-successor",
                OracleClosure::Successor(IndependentOracleState::new("successor-oracle")),
            ),
            driver_execution("accepted"),
            calls.clone(),
        );

        let failure = match registry.try_execute(
            &key("TOP-01"),
            execution_fixture(Some(fresh_readback("normalized-successor"))),
        ) {
            Err(failure) => failure,
            Ok(_) => panic!("execution bypassed independent expectation preparation"),
        };

        assert_eq!(failure.kind(), &ExecutionFailureKind::PreparationRequired);
        assert_eq!(failure.context().key(), &key("TOP-01"));
        assert_eq!(
            failure.resource_owner(),
            &ResourceOwner::new("fixture-TOP-01")
        );
        assert_eq!(calls.get(), 0, "driver ran before expectation preparation");
    }

    #[test]
    fn mismatched_case_key_does_not_consume_prepared_intent() {
        let calls = Rc::new(Cell::new(0));
        let mut registry = execution_registry(
            "TOP-01",
            execution_expectation(
                MutationKind::Ordinary,
                "accepted",
                "normalized-successor",
                OracleClosure::Successor(IndependentOracleState::new("successor-oracle")),
            ),
            driver_execution("accepted"),
            calls.clone(),
        );
        let admission = registry
            .prepare(&key("TOP-01"), preparation_inputs())
            .expect("expectation is independently prepared")
            .admit_execution();

        let failure = match admission.execute_for_key(
            &key("TOP-02"),
            execution_fixture(Some(fresh_readback("normalized-successor"))),
        ) {
            Err(failure) => failure,
            Ok(_) => panic!("mismatched case key executed the prepared intent"),
        };
        assert_eq!(
            failure.kind(),
            &ExecutionFailureKind::CaseKeyMismatch {
                requested: key("TOP-02")
            }
        );
        assert_eq!(calls.get(), 0, "mismatched key reached the driver");

        let (admission, fixture) = failure
            .into_retry()
            .expect("mismatched admission retains the prepared intent and fixture");
        let executed = admission
            .execute_for_key(&key("TOP-01"), fixture)
            .unwrap_or_else(|_| panic!("retained prepared intent executes for its own key"));
        let compared = executed
            .compare()
            .unwrap_or_else(|_| panic!("independent expected result and readback match"));
        assert_eq!(compared.key(), &key("TOP-01"));
        assert_eq!(
            compared.oracle_state(),
            &IndependentOracleState::new("successor-oracle")
        );
        assert_eq!(
            calls.get(),
            1,
            "exactly one matching driver call is admitted"
        );
    }

    #[test]
    fn administrative_success_without_fresh_readback_does_not_advance_expectation() {
        let calls = Rc::new(Cell::new(0));
        let mut registry = execution_registry(
            "TOP-01",
            execution_expectation(
                MutationKind::Administrative,
                "accepted",
                "normalized-successor",
                OracleClosure::Successor(IndependentOracleState::new("successor-oracle")),
            ),
            driver_execution("accepted"),
            calls.clone(),
        );
        let admission = registry
            .prepare(&key("TOP-01"), preparation_inputs())
            .expect("administrative expectation is prepared before execution")
            .admit_execution();

        let failure = match admission.execute_for_key(&key("TOP-01"), execution_fixture(None)) {
            Err(failure) => failure,
            Ok(_) => panic!("administrative success advanced without public readback"),
        };

        assert_eq!(
            failure.kind(),
            &ExecutionFailureKind::FreshReadbackRequired {
                mutation: MutationKind::Administrative,
            }
        );
        assert_eq!(
            calls.get(),
            1,
            "the one admitted driver execution is retained"
        );
        assert_eq!(
            failure.actual().map(DriverExecution::raw_result),
            Some(&RawDriverResult::new("accepted"))
        );
        assert_eq!(
            failure.oracle_state(),
            Some(&IndependentOracleState::new("independent-oracle")),
            "the prepared oracle remains at its pre-execution state"
        );
        assert_eq!(
            failure.resource_owner(),
            &ResourceOwner::new("fixture-TOP-01")
        );
    }

    #[test]
    fn divergent_result_or_readback_does_not_create_compared_case() {
        for (actual_result, actual_readback, expected_kind) in [
            (
                "rejected",
                "normalized-successor",
                ComparisonFailureKind::RawResult,
            ),
            (
                "accepted",
                "divergent-successor",
                ComparisonFailureKind::PublicReadback,
            ),
        ] {
            let calls = Rc::new(Cell::new(0));
            let mut registry = execution_registry(
                "TOP-01",
                execution_expectation(
                    MutationKind::Administrative,
                    "accepted",
                    "normalized-successor",
                    OracleClosure::Successor(IndependentOracleState::new("successor-oracle")),
                ),
                driver_execution(actual_result),
                calls.clone(),
            );
            let executed = registry
                .prepare(&key("TOP-01"), preparation_inputs())
                .expect("expectation is prepared independently")
                .admit_execution()
                .execute_for_key(
                    &key("TOP-01"),
                    execution_fixture(Some(fresh_readback(actual_readback))),
                )
                .unwrap_or_else(|_| panic!("driver execution and fresh readback are retained"));

            let failure = match executed.compare() {
                Err(failure) => failure,
                Ok(_) => panic!("divergent actual evidence created a compared case"),
            };
            assert_eq!(failure.kind(), expected_kind);
            assert_eq!(failure.context().phase(), KernelPhase::ComparisonFailed);
            assert_eq!(
                failure.actual().trace(),
                &ExecutedOperationTrace::new(&["admin-correct", "public-status"])
            );
            assert_eq!(
                failure.actual().raw_result(),
                &RawDriverResult::new(actual_result)
            );
            assert_eq!(
                failure.public_readback().normalized(),
                &NormalizedPublicReadback::new(actual_readback)
            );
            assert_eq!(
                failure.resource_owner(),
                &ResourceOwner::new("fixture-TOP-01")
            );
            assert_eq!(
                failure.oracle_state(),
                &IndependentOracleState::new("independent-oracle")
            );
            assert_eq!(calls.get(), 1);
        }
    }

    #[test]
    fn second_execution_is_rejected_without_another_driver_call() {
        let calls = Rc::new(Cell::new(0));
        let mut registry = execution_registry(
            "TOP-01",
            execution_expectation(
                MutationKind::Ordinary,
                "accepted",
                "normalized-successor",
                OracleClosure::Successor(IndependentOracleState::new("successor-oracle")),
            ),
            driver_execution("accepted"),
            calls.clone(),
        );
        let executed = registry
            .prepare(&key("TOP-01"), preparation_inputs())
            .expect("one prepared intent")
            .admit_execution()
            .execute_for_key(
                &key("TOP-01"),
                execution_fixture(Some(fresh_readback("normalized-successor"))),
            )
            .unwrap_or_else(|_| panic!("first execution is admitted"));

        let failure = match executed.try_execute_again() {
            Err(failure) => failure,
            Ok(_) => panic!("executed case admitted a second driver call"),
        };
        assert_eq!(
            failure.kind(),
            ExecutionFailureKind::ExecutionAlreadyConsumed
        );
        assert_eq!(failure.context().phase(), KernelPhase::Executed);
        assert_eq!(
            failure.resource_owner(),
            &ResourceOwner::new("fixture-TOP-01")
        );
        assert_eq!(calls.get(), 1, "only the first driver execution occurred");

        let compared = failure
            .into_executed()
            .compare()
            .unwrap_or_else(|_| panic!("the first execution still compares"));
        assert_eq!(compared.key(), &key("TOP-01"));
    }

    #[test]
    fn pre_execution_observation_reused_as_post_readback_is_rejected() {
        let calls = Rc::new(Cell::new(0));
        let mut registry = execution_registry(
            "TOP-01",
            execution_expectation(
                MutationKind::Administrative,
                "accepted",
                "normalized-successor",
                OracleClosure::Successor(IndependentOracleState::new("successor-oracle")),
            ),
            driver_execution("accepted"),
            calls.clone(),
        );
        let reused = FreshPublicReadback::new(
            PublicReadbackRequest::new("public-status"),
            7,
            NormalizedPublicReadback::new("normalized-successor"),
        );

        let failure = match registry
            .prepare(&key("TOP-01"), preparation_inputs())
            .expect("expectation is prepared before execution")
            .admit_execution()
            .execute_for_key(&key("TOP-01"), execution_fixture(Some(reused)))
        {
            Err(failure) => failure,
            Ok(_) => panic!("reused pre-execution observation was treated as fresh"),
        };

        assert_eq!(failure.kind(), &ExecutionFailureKind::ReusedPublicReadback);
        let observed = failure
            .public_readback()
            .expect("reused observation is retained for diagnosis");
        assert_eq!(observed.observation(), 7);
        assert_eq!(
            observed.request(),
            &PublicReadbackRequest::new("public-status")
        );
        assert_eq!(
            failure.oracle_state(),
            Some(&IndependentOracleState::new("independent-oracle"))
        );
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn expectation_prepared_after_driver_activity_is_rejected_as_late_intent() {
        let provider_calls = Rc::new(Cell::new(0));
        let mut registry = CaseRegistry::validate(
            known_obligations(),
            vec![registration("TOP-01")],
            vec![ExpectationBinding::new(
                key("TOP-01"),
                Box::new(CountingExecutionProvider {
                    calls: provider_calls.clone(),
                    expectation: Some(execution_expectation(
                        MutationKind::Ordinary,
                        "accepted",
                        "normalized-successor",
                        OracleClosure::Successor(IndependentOracleState::new("successor-oracle")),
                    )),
                }),
            )],
            vec![ordinary_driver("TOP-01")],
        )
        .unwrap_or_else(|_| panic!("valid late-intent registry"));
        registry
            .record_external_activity(&key("TOP-01"), ExternalActivity::DriverCall)
            .expect("driver activity is recorded before intent preparation");

        let result = registry.prepare(&key("TOP-01"), preparation_inputs());

        assert!(matches!(
            result,
            Err(KernelError::PreparationTooLate(context))
                if context.key() == &key("TOP-01")
                    && context.activity() == Some(ExternalActivity::DriverCall)
        ));
        assert_eq!(
            provider_calls.get(),
            0,
            "late intent never reaches the expectation provider"
        );
    }

    #[test]
    fn exact_result_and_no_effect_readback_close_without_oracle_advance() {
        let calls = Rc::new(Cell::new(0));
        let mut registry = execution_registry(
            "TOP-01",
            execution_expectation(
                MutationKind::Administrative,
                "coordination-rejected",
                "normalized-no-effect",
                OracleClosure::NoEffect,
            ),
            driver_execution("coordination-rejected"),
            calls.clone(),
        );

        let compared = registry
            .prepare(&key("TOP-01"), preparation_inputs())
            .expect("no-effect expectation is prepared first")
            .admit_execution()
            .execute_for_key(
                &key("TOP-01"),
                execution_fixture(Some(fresh_readback("normalized-no-effect"))),
            )
            .unwrap_or_else(|_| panic!("one execution and fresh readback complete"))
            .compare()
            .unwrap_or_else(|_| panic!("exact no-effect result and readback compare"));

        assert_eq!(
            compared.oracle_state(),
            &IndependentOracleState::new("independent-oracle")
        );
        assert_eq!(compared.metadata(), &metadata());
        assert_eq!(
            compared.actual().raw_result(),
            &RawDriverResult::new("coordination-rejected")
        );
        assert_eq!(
            compared.actual().readback_request(),
            &PublicReadbackRequest::new("public-status")
        );
        assert_eq!(compared.public_readback().observation(), 8);
        assert_eq!(
            compared.exceptional_capability(),
            Some(ExceptionalCapability::PrivateInterruption)
        );
        assert_eq!(
            compared.resource_owner(),
            &ResourceOwner::new("fixture-TOP-01")
        );
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn ordinary_declarative_program_uses_the_shared_execution_and_comparison_closure() {
        let calls = Rc::new(Cell::new(0));
        let mut registry = CaseRegistry::validate(
            known_obligations(),
            vec![registration("TOP-01")],
            vec![ExpectationBinding::new(
                key("TOP-01"),
                Box::new(ExecutionProvider {
                    expectation: Some(execution_expectation(
                        MutationKind::Ordinary,
                        "accepted",
                        "normalized-successor",
                        OracleClosure::Successor(IndependentOracleState::new("successor-oracle")),
                    )),
                }),
            )],
            vec![ordinary_driver("TOP-01")],
        )
        .unwrap_or_else(|_| panic!("valid ordinary execution registry"));
        let fixture = FixtureExecutionCapabilities::with_declarative_driver(
            ResourceOwner::new("fixture-TOP-01"),
            Some(fresh_readback("normalized-successor")),
            Box::new(DeclarativeRecordingDriver {
                calls: calls.clone(),
                actual: DriverExecution::new(
                    ExecutedOperationTrace::new(&["read-public-status"]),
                    RawDriverResult::new("accepted"),
                    PublicReadbackRequest::new("public-status"),
                ),
            }),
        );

        let compared = registry
            .prepare(&key("TOP-01"), preparation_inputs())
            .expect("ordinary expectation is independently prepared")
            .admit_execution()
            .execute_for_key(&key("TOP-01"), fixture)
            .unwrap_or_else(|_| panic!("ordinary driver executes once"))
            .compare()
            .unwrap_or_else(|_| panic!("ordinary result and public readback compare"));

        assert_eq!(calls.get(), 1);
        assert_eq!(compared.exceptional_capability(), None);
        assert_eq!(
            compared.actual().trace(),
            &ExecutedOperationTrace::new(&["read-public-status"])
        );
        assert_eq!(
            compared.oracle_state(),
            &IndependentOracleState::new("successor-oracle")
        );
    }

    #[test]
    fn driver_or_fixture_readback_substitution_is_rejected_before_comparison() {
        for (driver_request, fixture_request, retained_readback) in [
            ("wrong-status", "public-status", false),
            ("public-status", "wrong-status", true),
        ] {
            let calls = Rc::new(Cell::new(0));
            let mut registry = execution_registry(
                "TOP-01",
                execution_expectation(
                    MutationKind::Administrative,
                    "accepted",
                    "normalized-successor",
                    OracleClosure::Successor(IndependentOracleState::new("successor-oracle")),
                ),
                DriverExecution::new(
                    ExecutedOperationTrace::new(&["admin-correct", "public-status"]),
                    RawDriverResult::new("accepted"),
                    PublicReadbackRequest::new(driver_request),
                ),
                calls.clone(),
            );
            let fixture = execution_fixture(Some(FreshPublicReadback::new(
                PublicReadbackRequest::new(fixture_request),
                8,
                NormalizedPublicReadback::new("normalized-successor"),
            )));

            let failure = match registry
                .prepare(&key("TOP-01"), preparation_inputs())
                .expect("readback request is independently prepared")
                .admit_execution()
                .execute_for_key(&key("TOP-01"), fixture)
            {
                Err(failure) => failure,
                Ok(_) => panic!("substituted readback request reached comparison"),
            };

            assert_eq!(
                failure.kind(),
                &ExecutionFailureKind::ReadbackRequestMismatch
            );
            assert_eq!(failure.public_readback().is_some(), retained_readback);
            assert_eq!(
                failure.actual().map(DriverExecution::readback_request),
                Some(&PublicReadbackRequest::new(driver_request))
            );
            assert_eq!(calls.get(), 1);
        }
    }

    #[test]
    fn duplicate_case_keys_are_rejected_before_registration() {
        let result = CaseRegistry::validate(
            known_obligations(),
            vec![registration("TOP-01"), registration("TOP-01")],
            vec![expectation("TOP-01")],
            vec![ordinary_driver("TOP-01")],
        );

        assert!(matches!(
            result,
            Err(RegistryError::DuplicateCaseKey(duplicate)) if duplicate == key("TOP-01")
        ));
    }

    #[test]
    fn ordinary_case_without_one_expectation_and_program_is_rejected() {
        let missing_expectation = CaseRegistry::validate(
            known_obligations(),
            vec![registration("TOP-01")],
            Vec::new(),
            vec![ordinary_driver("TOP-01")],
        );
        assert!(matches!(
            missing_expectation,
            Err(RegistryError::ExpectationBindingCount { actual: 0, .. })
        ));

        let missing_program = CaseRegistry::validate(
            known_obligations(),
            vec![registration("TOP-01")],
            vec![expectation("TOP-01")],
            vec![DriverBindingDraft::ordinary(key("TOP-01"), None)],
        );
        assert!(matches!(
            missing_program,
            Err(RegistryError::DeclarativeProgramRequired(missing)) if missing == key("TOP-01")
        ));
    }

    #[test]
    fn exceptional_case_without_capability_justification_is_rejected() {
        let missing_capability = CaseRegistry::validate(
            known_obligations(),
            vec![registration("RES-03")],
            vec![expectation("RES-03")],
            vec![DriverBindingDraft::exceptional(
                key("RES-03"),
                None,
                None,
                Some(Box::new(ExceptionalDriver)),
            )],
        );

        assert!(matches!(
            missing_capability,
            Err(RegistryError::ExceptionalCapabilityRequired)
        ));

        let missing_justification = CaseRegistry::validate(
            known_obligations(),
            vec![registration("RES-03")],
            vec![expectation("RES-03")],
            vec![DriverBindingDraft::exceptional(
                key("RES-03"),
                Some(ExceptionalCapability::PrivateInterruption),
                Some("   ".into()),
                Some(Box::new(ExceptionalDriver)),
            )],
        );
        assert!(matches!(
            missing_justification,
            Err(RegistryError::ExceptionalJustificationRequired)
        ));

        let overlong_justification = CaseRegistry::validate(
            known_obligations(),
            vec![registration("RES-03")],
            vec![expectation("RES-03")],
            vec![DriverBindingDraft::exceptional(
                key("RES-03"),
                Some(ExceptionalCapability::PrivateInterruption),
                Some("x".repeat(MAX_EXCEPTION_JUSTIFICATION_BYTES + 1)),
                Some(Box::new(ExceptionalDriver)),
            )],
        );
        assert!(matches!(
            overlong_justification,
            Err(RegistryError::ExceptionalJustificationRequired)
        ));
    }

    #[test]
    fn execution_is_not_admitted_until_expectation_is_prepared() {
        let mut registry = CaseRegistry::validate(
            known_obligations(),
            vec![registration("TOP-01")],
            vec![expectation("TOP-01")],
            vec![ordinary_driver("TOP-01")],
        )
        .unwrap_or_else(|_| panic!("valid registry seam"));

        let result = registry.try_admit_execution(&key("TOP-01"));

        assert!(matches!(
            result,
            Err(KernelError::PreparationRequired(context))
                if context.key() == &key("TOP-01")
        ));

        let prepared = registry
            .prepare(&key("TOP-01"), preparation_inputs())
            .expect("independent preparation succeeds before admission");
        let admission = prepared.admit_execution();
        assert_eq!(admission.key, key("TOP-01"));
        assert_eq!(admission.permit.key, admission.key);
        assert_eq!(
            admission.expectation.0.as_ref(),
            "registered-semantic-definition:fixture-facts:normalized-pre-state:independent-oracle"
        );
        assert_eq!(
            admission.definition.0.as_ref(),
            "registered-semantic-definition"
        );
        assert_eq!(admission.metadata, metadata());
        match admission.driver {
            DriverBinding::Ordinary(program) => {
                assert_eq!(program.0, vec![Box::<str>::from("read-public-status")]);
            }
            DriverBinding::Exceptional { .. } => panic!("ordinary binding changed kind"),
        }
    }

    #[test]
    fn scenario_and_case_identifiers_enforce_their_distinct_stable_syntax() {
        assert_eq!(
            ScenarioId::new("Kernel-Registration"),
            Err(IdentityError::InvalidSyntax)
        );
        assert_eq!(
            ScenarioId::new("kernel-registration"),
            Ok(ScenarioId("kernel-registration".into()))
        );
        assert_eq!(CaseId::new("TOP-01"), Ok(CaseId("TOP-01".into())));
        let semantic_key = key("TOP-01");
        assert_eq!(semantic_key.scenario_id().0.as_ref(), "kernel-registration");
        assert_eq!(semantic_key.case_id().0.as_ref(), "TOP-01");

        for malformed in ["", "-TOP", "TOP-", "TOP--01", "TOP_01"] {
            assert!(CaseId::new(malformed).is_err(), "accepted {malformed:?}");
        }
        assert_eq!(
            CaseId::new(&"A".repeat(MAX_STABLE_ID_BYTES + 1)),
            Err(IdentityError::TooLong)
        );
    }

    #[test]
    fn unknown_coverage_obligation_is_rejected_before_registration() {
        let unknown = CoverageObligation::new("unknown-obligation").expect("valid obligation ID");
        let registration = CaseRegistration::new(
            key("TOP-01"),
            SemanticDefinition::new("registered-semantic-definition"),
            CaseMetadata::new(
                MinimumTier::Fast,
                Platform::All,
                CaseFamily::new("lifecycle").expect("valid family"),
                ReproductionSelector::new("stable rerun selector").expect("valid selector"),
                BTreeSet::from([unknown.clone()]),
            )
            .expect("metadata has one declared obligation"),
        );

        let result = CaseRegistry::validate(
            known_obligations(),
            vec![registration],
            vec![expectation("TOP-01")],
            vec![ordinary_driver("TOP-01")],
        );

        assert!(matches!(
            result,
            Err(RegistryError::UnknownCoverageObligation { key: rejected, obligation })
                if rejected == key("TOP-01") && obligation == unknown
        ));
    }

    #[test]
    fn duplicate_expectation_bindings_are_rejected_before_registration() {
        let result = CaseRegistry::validate(
            known_obligations(),
            vec![registration("TOP-01")],
            vec![expectation("TOP-01"), expectation("TOP-01")],
            vec![ordinary_driver("TOP-01")],
        );

        assert!(matches!(
            result,
            Err(RegistryError::ExpectationBindingCount { key: rejected, actual: 2 })
                if rejected == key("TOP-01")
        ));
    }

    #[test]
    fn duplicate_driver_bindings_are_rejected_before_registration() {
        let result = CaseRegistry::validate(
            known_obligations(),
            vec![registration("TOP-01")],
            vec![expectation("TOP-01")],
            vec![ordinary_driver("TOP-01"), ordinary_driver("TOP-01")],
        );

        assert!(matches!(
            result,
            Err(RegistryError::DriverBindingCount { key: rejected, actual: 2 })
                if rejected == key("TOP-01")
        ));
    }

    #[test]
    fn case_without_a_driver_binding_is_rejected_before_registration() {
        let result = CaseRegistry::validate(
            known_obligations(),
            vec![registration("TOP-01")],
            vec![expectation("TOP-01")],
            Vec::new(),
        );

        assert!(matches!(
            result,
            Err(RegistryError::DriverBindingCount { key: rejected, actual: 0 })
                if rejected == key("TOP-01")
        ));
    }

    #[test]
    fn exceptional_case_without_a_driver_is_rejected_before_registration() {
        let result = CaseRegistry::validate(
            known_obligations(),
            vec![registration("RES-03")],
            vec![expectation("RES-03")],
            vec![DriverBindingDraft::exceptional(
                key("RES-03"),
                Some(ExceptionalCapability::PrivateInterruption),
                Some("requires private interruption control".into()),
                None,
            )],
        );

        assert!(matches!(
            result,
            Err(RegistryError::ExceptionalDriverRequired)
        ));
    }

    #[test]
    fn prepared_expectation_cannot_be_reused() {
        let mut registry = CaseRegistry::validate(
            known_obligations(),
            vec![registration("TOP-01")],
            vec![expectation("TOP-01")],
            vec![ordinary_driver("TOP-01")],
        )
        .unwrap_or_else(|_| panic!("valid registry"));

        let first = registry.prepare(&key("TOP-01"), preparation_inputs());
        assert!(first.is_ok());
        let reused = registry.prepare(&key("TOP-01"), preparation_inputs());

        assert!(matches!(
            reused,
            Err(KernelError::ExpectationAlreadyPrepared(context))
                if context.key() == &key("TOP-01")
        ));
    }

    #[test]
    fn external_activity_before_preparation_is_rejected_as_late() {
        for activity in [ExternalActivity::PublicCall, ExternalActivity::DriverCall] {
            let mut registry = CaseRegistry::validate(
                known_obligations(),
                vec![registration("TOP-01")],
                vec![expectation("TOP-01")],
                vec![ordinary_driver("TOP-01")],
            )
            .unwrap_or_else(|_| panic!("valid registry"));
            registry
                .record_external_activity(&key("TOP-01"), activity)
                .expect("first external activity is recorded");

            let result = registry.prepare(&key("TOP-01"), preparation_inputs());

            assert!(matches!(
                result,
                Err(KernelError::PreparationTooLate(context))
                    if context.key() == &key("TOP-01") && context.activity() == Some(activity)
            ));
        }
    }

    fn assert_diagnostic_context(
        context: &KernelDiagnosticContext,
        expected_key: &CaseKey,
        expected_phase: KernelPhase,
        expected_selector: &ReproductionSelector,
        expected_activity: Option<ExternalActivity>,
        expected_operation: KernelOperation,
    ) {
        assert_eq!(context.key(), expected_key);
        assert_eq!(context.phase(), expected_phase);
        assert_eq!(context.reproduction_selector(), expected_selector);
        assert_eq!(context.activity(), expected_activity);
        assert_eq!(context.operation(), expected_operation);
    }

    #[test]
    fn preparation_errors_retain_phase_selector_and_applicable_activity() {
        let expected_key = key("TOP-01");
        let expected_selector = metadata().reproduction_selector().clone();

        let unprepared = CaseRegistry::validate(
            known_obligations(),
            vec![registration("TOP-01")],
            vec![expectation("TOP-01")],
            vec![ordinary_driver("TOP-01")],
        )
        .unwrap_or_else(|_| panic!("valid unprepared registry"));
        let error = unprepared
            .try_admit_execution(&expected_key)
            .expect_err("execution admission requires preparation");
        let KernelError::PreparationRequired(context) = error else {
            panic!("unexpected preparation-required error: {error:?}");
        };
        assert_diagnostic_context(
            &context,
            &expected_key,
            KernelPhase::Registered,
            &expected_selector,
            None,
            KernelOperation::ExecutionAdmission,
        );

        let mut externally_active = CaseRegistry::validate(
            known_obligations(),
            vec![registration("TOP-01")],
            vec![expectation("TOP-01")],
            vec![ordinary_driver("TOP-01")],
        )
        .unwrap_or_else(|_| panic!("valid externally active registry"));
        externally_active
            .record_external_activity(&expected_key, ExternalActivity::PublicCall)
            .expect("first external activity is retained");
        let error = externally_active
            .record_external_activity(&expected_key, ExternalActivity::DriverCall)
            .expect_err("a second external activity is rejected");
        let KernelError::PreparationTooLate(context) = error else {
            panic!("unexpected late-activity error: {error:?}");
        };
        assert_diagnostic_context(
            &context,
            &expected_key,
            KernelPhase::ExternalActivity,
            &expected_selector,
            Some(ExternalActivity::PublicCall),
            KernelOperation::RecordExternalActivity(ExternalActivity::DriverCall),
        );
        let error = match externally_active.prepare(&expected_key, preparation_inputs()) {
            Err(error) => error,
            Ok(_) => panic!("preparation after external activity was accepted"),
        };
        let KernelError::PreparationTooLate(context) = error else {
            panic!("unexpected late-preparation error: {error:?}");
        };
        assert_diagnostic_context(
            &context,
            &expected_key,
            KernelPhase::ExternalActivity,
            &expected_selector,
            Some(ExternalActivity::PublicCall),
            KernelOperation::ExpectationPreparation,
        );

        let mut prepared = CaseRegistry::validate(
            known_obligations(),
            vec![registration("TOP-01")],
            vec![expectation("TOP-01")],
            vec![ordinary_driver("TOP-01")],
        )
        .unwrap_or_else(|_| panic!("valid prepared registry"));
        prepared
            .prepare(&expected_key, preparation_inputs())
            .expect("initial preparation succeeds");
        let error = prepared
            .record_external_activity(&expected_key, ExternalActivity::DriverCall)
            .expect_err("activity after preparation is rejected");
        let KernelError::ExpectationAlreadyPrepared(context) = error else {
            panic!("unexpected post-preparation activity error: {error:?}");
        };
        assert_diagnostic_context(
            &context,
            &expected_key,
            KernelPhase::Prepared,
            &expected_selector,
            None,
            KernelOperation::RecordExternalActivity(ExternalActivity::DriverCall),
        );
        let error = match prepared.prepare(&expected_key, preparation_inputs()) {
            Err(error) => error,
            Ok(_) => panic!("expectation preparation was reused"),
        };
        let KernelError::ExpectationAlreadyPrepared(context) = error else {
            panic!("unexpected duplicate-preparation error: {error:?}");
        };
        assert_diagnostic_context(
            &context,
            &expected_key,
            KernelPhase::Prepared,
            &expected_selector,
            None,
            KernelOperation::ExpectationPreparation,
        );

        let mut provider_failure = CaseRegistry::validate(
            known_obligations(),
            vec![registration("TOP-01")],
            vec![ExpectationBinding::new(
                expected_key.clone(),
                Box::new(UnavailableProvider),
            )],
            vec![ordinary_driver("TOP-01")],
        )
        .unwrap_or_else(|_| panic!("valid failing-provider registry"));
        let error = match provider_failure.prepare(&expected_key, preparation_inputs()) {
            Err(error) => error,
            Ok(_) => panic!("provider failure was discarded"),
        };
        let KernelError::ExpectationPreparationFailed { context, source } = error else {
            panic!("unexpected provider-preparation error: {error:?}");
        };
        assert_eq!(
            source,
            ExpectationPreparationError::IndependentOracleUnavailable
        );
        assert_diagnostic_context(
            &context,
            &expected_key,
            KernelPhase::Registered,
            &expected_selector,
            None,
            KernelOperation::ExpectationPreparation,
        );
    }

    #[test]
    fn registry_iteration_is_stable_and_owns_known_obligations() {
        let registry = CaseRegistry::validate(
            known_obligations(),
            vec![
                registration("TOP-03"),
                registration("TOP-01"),
                registration("TOP-02"),
            ],
            vec![
                expectation("TOP-02"),
                expectation("TOP-03"),
                expectation("TOP-01"),
            ],
            vec![
                ordinary_driver("TOP-03"),
                ordinary_driver("TOP-01"),
                ordinary_driver("TOP-02"),
            ],
        )
        .unwrap_or_else(|_| panic!("valid registry"));

        assert_eq!(
            registry.registered_keys().cloned().collect::<Vec<_>>(),
            vec![key("TOP-01"), key("TOP-02"), key("TOP-03")]
        );
        assert_eq!(registry.known_obligations(), &known_obligations());
    }

    #[test]
    fn metadata_preserves_tier_platform_family_selector_and_obligations() {
        for (minimum_tier, platform, family) in [
            (
                MinimumTier::Comprehensive,
                Platform::Unix,
                CaseFamily::new("topology").expect("valid family"),
            ),
            (
                MinimumTier::Stress,
                Platform::Windows,
                CaseFamily::new("replanning").expect("valid family"),
            ),
        ] {
            let metadata = CaseMetadata::new(
                minimum_tier,
                platform,
                family.clone(),
                ReproductionSelector::new("stable exact rerun selector").expect("valid selector"),
                known_obligations(),
            )
            .expect("complete metadata");

            assert_eq!(metadata.minimum_tier(), minimum_tier);
            assert_eq!(metadata.platform(), platform);
            assert_eq!(metadata.family(), &family);
            assert_eq!(
                metadata.reproduction_selector().0.as_ref(),
                "stable exact rerun selector"
            );
            assert_eq!(metadata.coverage_obligations(), &known_obligations());
        }
    }

    #[test]
    fn incomplete_case_metadata_is_rejected_at_construction() {
        let empty_obligations = CaseMetadata::new(
            MinimumTier::Fast,
            Platform::All,
            CaseFamily::new("lifecycle").expect("valid family"),
            ReproductionSelector::new("stable selector").expect("valid selector"),
            BTreeSet::new(),
        );
        assert_eq!(
            empty_obligations,
            Err(MetadataError::MissingCoverageObligation)
        );
        assert_eq!(
            ReproductionSelector::new("  "),
            Err(MetadataError::InvalidReproductionSelector)
        );
        assert_eq!(
            ReproductionSelector::new(&"x".repeat(MAX_REPRODUCTION_SELECTOR_BYTES + 1)),
            Err(MetadataError::InvalidReproductionSelector)
        );
    }

    #[test]
    fn bindings_for_unknown_case_keys_are_rejected() {
        let unknown_expectation = CaseRegistry::validate(
            known_obligations(),
            vec![registration("TOP-01")],
            vec![expectation("TOP-02")],
            vec![ordinary_driver("TOP-01")],
        );
        assert!(matches!(
            unknown_expectation,
            Err(RegistryError::ExpectationForUnknownCase(rejected))
                if rejected == key("TOP-02")
        ));

        let unknown_driver = CaseRegistry::validate(
            known_obligations(),
            vec![registration("TOP-01")],
            vec![expectation("TOP-01")],
            vec![ordinary_driver("TOP-02")],
        );
        assert!(matches!(
            unknown_driver,
            Err(RegistryError::DriverForUnknownCase(rejected))
                if rejected == key("TOP-02")
        ));
    }

    #[test]
    fn failed_expectation_preparation_restores_registered_authority_for_retry() {
        let mut registry = CaseRegistry::validate(
            known_obligations(),
            vec![registration("TOP-01")],
            vec![ExpectationBinding::new(
                key("TOP-01"),
                Box::new(UnavailableProvider),
            )],
            vec![ordinary_driver("TOP-01")],
        )
        .unwrap_or_else(|_| panic!("valid registry"));

        for _attempt in 0..2 {
            let result = registry.prepare(&key("TOP-01"), preparation_inputs());
            assert!(matches!(
                result,
                Err(KernelError::ExpectationPreparationFailed {
                    context,
                    source: ExpectationPreparationError::IndependentOracleUnavailable,
                }) if context.key() == &key("TOP-01")
            ));
        }
    }

    #[test]
    fn only_bounded_exceptional_capabilities_are_admitted() {
        for (ordinal, capability) in [
            ExceptionalCapability::ProcessTopology,
            ExceptionalCapability::PrivateInterruption,
            ExceptionalCapability::ConcurrentScheduling,
            ExceptionalCapability::FailureArtifactExchange,
        ]
        .into_iter()
        .enumerate()
        {
            let case_id = format!("EXC-{:02}", ordinal + 1);
            let mut registry = CaseRegistry::validate(
                known_obligations(),
                vec![registration(&case_id)],
                vec![expectation(&case_id)],
                vec![DriverBindingDraft::exceptional(
                    key(&case_id),
                    Some(capability),
                    Some("closed declarative language cannot express control".into()),
                    Some(Box::new(ExceptionalDriver)),
                )],
            )
            .unwrap_or_else(|_| panic!("bounded capability is valid"));

            let admission = registry
                .prepare(&key(&case_id), preparation_inputs())
                .expect("exceptional case uses independent preparation")
                .admit_execution();
            match admission.driver {
                DriverBinding::Exceptional {
                    capability: registered,
                    ..
                } => assert_eq!(registered, capability),
                DriverBinding::Ordinary(_) => panic!("exceptional case changed binding kind"),
            }
        }
    }

    #[test]
    fn exceptional_binding_replaces_only_the_declarative_program() {
        let mut registry = CaseRegistry::validate(
            known_obligations(),
            vec![registration("RES-03")],
            vec![expectation("RES-03")],
            vec![DriverBindingDraft::exceptional(
                key("RES-03"),
                Some(ExceptionalCapability::PrivateInterruption),
                Some("requires a private pre-commit interruption".into()),
                Some(Box::new(ExceptionalDriver)),
            )],
        )
        .unwrap_or_else(|_| panic!("valid exceptional registration"));

        let admission = registry
            .prepare(&key("RES-03"), preparation_inputs())
            .expect("same independent preparation applies")
            .admit_execution();

        assert_eq!(admission.key, key("RES-03"));
        match admission.driver {
            DriverBinding::Exceptional {
                capability,
                justification,
                driver,
            } => {
                assert_eq!(capability, ExceptionalCapability::PrivateInterruption);
                assert_eq!(
                    justification.0.as_ref(),
                    "requires a private pre-commit interruption"
                );
                let _sealed_driver = driver.as_ref();
            }
            DriverBinding::Ordinary(_) => panic!("exceptional binding became declarative"),
        }
    }
}
