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
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct CaseId(Box<str>);

impl CaseId {
    pub(super) fn new(value: &str) -> Result<Self, IdentityError> {
        validate_case_id(value)?;
        Ok(Self(value.into()))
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
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct CoverageObligation(Box<str>);

impl CoverageObligation {
    pub(super) fn new(value: &str) -> Result<Self, IdentityError> {
        validate_scenario_id(value)?;
        Ok(Self(value.into()))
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

pub(super) struct PreparedExpectation(Box<str>);

impl PreparedExpectation {
    pub(super) fn seal(value: &str) -> Self {
        Self(value.into())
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
    capability: Option<ExceptionalCapability>,
}

impl<'a> ValidatedDriverBinding<'a> {
    pub(super) fn key(&self) -> &'a CaseKey {
        self.key
    }

    pub(super) fn capability(&self) -> Option<ExceptionalCapability> {
        self.capability
    }
}

pub(super) struct FixtureExecutionCapabilities;
pub(super) struct DriverExecution;

pub(super) trait CaseDriver: sealed::CaseDriver {
    #[expect(
        dead_code,
        reason = "T02 seals the T03 driver-call boundary without executing a case"
    )]
    fn execute(
        &mut self,
        permit: ExecutionPermit,
        binding: ValidatedDriverBinding<'_>,
        fixture: &mut FixtureExecutionCapabilities,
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum KernelOperation {
    Registration,
    ExecutionAdmission,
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
    cases: BTreeMap<CaseKey, RegistrationState>,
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
    driver: DriverBinding,
    permit: ExecutionPermit,
}

#[cfg(test)]
mod tests {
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
            _fixture: &mut FixtureExecutionCapabilities,
        ) -> DriverExecution {
            assert_eq!(permit.key(), binding.key());
            assert!(binding.capability().is_some());
            DriverExecution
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
