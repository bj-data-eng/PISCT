use std::collections::{BTreeMap, BTreeSet};

use super::dependency_replanning_matrix::{
    CaseId, DependencyReplanningMatrix, ExpectedResult, MatrixCase,
};

const MAX_PUBLIC_STEPS: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum PublicOperation {
    CoordinatorEdit,
    CoordinatorPublishPlanning,
    CoordinatorNext,
    CoordinatorPrompt,
    CoordinatorVerify,
    CoordinatorSubmit,
    AdminCorrect,
    CoordinatorStatus,
}

impl PublicOperation {
    pub(super) const fn tool(self) -> &'static str {
        match self {
            Self::CoordinatorEdit => "coordinator_edit",
            Self::CoordinatorPublishPlanning => "coordinator_publish",
            Self::CoordinatorNext => "coordinator_next",
            Self::CoordinatorPrompt => "coordinator_prompt",
            Self::CoordinatorVerify => "coordinator_verify",
            Self::CoordinatorSubmit => "coordinator_submit",
            Self::AdminCorrect => "admin_correct",
            Self::CoordinatorStatus => "coordinator_status",
        }
    }

    const fn capability(self) -> PublicCapability {
        match self {
            Self::CoordinatorEdit => PublicCapability::EditDependenciesAndDocuments,
            Self::CoordinatorPublishPlanning => PublicCapability::PublishPlanningSnapshot,
            Self::CoordinatorNext => PublicCapability::ReserveNextAction,
            Self::CoordinatorPrompt => PublicCapability::ReadRolePrompt,
            Self::CoordinatorVerify => PublicCapability::VerifyRoleEvidence,
            Self::CoordinatorSubmit => PublicCapability::SubmitRoleOutcome,
            Self::AdminCorrect => PublicCapability::CorrectOrReturnAssignment,
            Self::CoordinatorStatus => PublicCapability::ReadNormalizedStatus,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum PublicCapability {
    EditDependenciesAndDocuments,
    PublishPlanningSnapshot,
    ReserveNextAction,
    ReadRolePrompt,
    VerifyRoleEvidence,
    SubmitRoleOutcome,
    CorrectOrReturnAssignment,
    ReadNormalizedStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DependencyRequestShape {
    AddSingle,
    AddChain,
    AddFanInReverse,
    AddFanOut,
    AddIndependentBranches,
    RemoveSingle,
    AddThreeReverseOrder,
    DuplicateAdd,
    RepeatedAdd,
    AbsentRemove,
    SelfEdge,
    TwoNodeCycle,
    LongCycle,
    UnknownTask,
    NonTask,
    CrossProject,
    StaleGeneration,
    IneligibleTarget,
    CandidateFrozen,
    ValidDocumentWithInvalidDependency,
    InvalidDocumentWithValidDependency,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SubmitOutcome {
    Completed,
    Rejected,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PublicRequestShape {
    DependencyEdit(DependencyRequestShape),
    PlanningPublication,
    NextAction,
    RolePrompt,
    RoleVerification,
    RoleSubmission(SubmitOutcome),
    AssignmentCorrection,
    FullStatusReadback,
}

impl PublicRequestShape {
    const fn operation(self) -> PublicOperation {
        match self {
            Self::DependencyEdit(_) => PublicOperation::CoordinatorEdit,
            Self::PlanningPublication => PublicOperation::CoordinatorPublishPlanning,
            Self::NextAction => PublicOperation::CoordinatorNext,
            Self::RolePrompt => PublicOperation::CoordinatorPrompt,
            Self::RoleVerification => PublicOperation::CoordinatorVerify,
            Self::RoleSubmission(_) => PublicOperation::CoordinatorSubmit,
            Self::AssignmentCorrection => PublicOperation::AdminCorrect,
            Self::FullStatusReadback => PublicOperation::CoordinatorStatus,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum CaptureSlot {
    Workspace,
    PrimaryClient,
    PrimaryTarget,
    TaskOnePath,
    TaskTwoPath,
    TaskThreePath,
    TaskFourPath,
    RequestedGeneration,
    ObservedGeneration,
    ContextKey,
    ContextDigest,
    AcceptedSnapshot,
    CandidateSnapshot,
    Assignment,
    AllocationCursor,
    LifecycleRevision,
    CleanupOwner,
    ResultEnvelope,
    PublicPreState,
    PublicPostState,
}

impl CaptureSlot {
    pub(super) const ALL: [Self; 20] = [
        Self::Workspace,
        Self::PrimaryClient,
        Self::PrimaryTarget,
        Self::TaskOnePath,
        Self::TaskTwoPath,
        Self::TaskThreePath,
        Self::TaskFourPath,
        Self::RequestedGeneration,
        Self::ObservedGeneration,
        Self::ContextKey,
        Self::ContextDigest,
        Self::AcceptedSnapshot,
        Self::CandidateSnapshot,
        Self::Assignment,
        Self::AllocationCursor,
        Self::LifecycleRevision,
        Self::CleanupOwner,
        Self::ResultEnvelope,
        Self::PublicPreState,
        Self::PublicPostState,
    ];

    const fn value_kind(self) -> CapturedValueKind {
        match self {
            Self::RequestedGeneration
            | Self::ObservedGeneration
            | Self::AllocationCursor
            | Self::LifecycleRevision => CapturedValueKind::Number,
            Self::ResultEnvelope => CapturedValueKind::ResultEnvelope,
            Self::PublicPreState | Self::PublicPostState => CapturedValueKind::PublicState,
            _ => CapturedValueKind::Text,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CaptureSource {
    PreExecution,
    ResultEnvelope,
    PublicPreReadback,
    PublicPostReadback,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CaptureDeclaration {
    slot: CaptureSlot,
    source: CaptureSource,
}

impl CaptureDeclaration {
    const fn expected(slot: CaptureSlot) -> Self {
        let source = match slot {
            CaptureSlot::ResultEnvelope => CaptureSource::ResultEnvelope,
            CaptureSlot::PublicPreState => CaptureSource::PublicPreReadback,
            CaptureSlot::PublicPostState => CaptureSource::PublicPostReadback,
            _ => CaptureSource::PreExecution,
        };
        Self { slot, source }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CapturedValueKind {
    Text,
    Number,
    ResultEnvelope,
    PublicState,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum CapturedValue {
    Text(String),
    Number(u64),
}

impl CapturedValue {
    const fn kind(&self) -> CapturedValueKind {
        match self {
            Self::Text(_) => CapturedValueKind::Text,
            Self::Number(_) => CapturedValueKind::Number,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CapturedBindings {
    values: BTreeMap<CaptureSlot, CapturedValue>,
}

impl CapturedBindings {
    pub(super) fn try_new(
        program: &ValidatedPublicProgram,
        values: impl IntoIterator<Item = (CaptureSlot, CapturedValue)>,
    ) -> Result<Self, BindingError> {
        let mut bound = BTreeMap::new();
        for (slot, value) in values {
            if slot.value_kind() != value.kind() {
                return Err(BindingError::TypeMismatch {
                    slot,
                    expected: slot.value_kind(),
                    actual: value.kind(),
                });
            }
            if bound.insert(slot, value).is_some() {
                return Err(BindingError::Duplicate(slot));
            }
        }
        let required = program
            .captures
            .iter()
            .filter_map(|capture| {
                (capture.source == CaptureSource::PreExecution).then_some(capture.slot)
            })
            .collect::<BTreeSet<_>>();
        let actual = bound.keys().copied().collect::<BTreeSet<_>>();
        if let Some(slot) = required.difference(&actual).next() {
            return Err(BindingError::Missing(*slot));
        }
        if let Some(slot) = actual.difference(&required).next() {
            return Err(BindingError::Unexpected(*slot));
        }
        Ok(Self { values: bound })
    }

    pub(super) fn text(&self, slot: CaptureSlot) -> &str {
        match self.values.get(&slot) {
            Some(CapturedValue::Text(value)) => value,
            _ => panic!("validated text capture {slot:?}"),
        }
    }

    pub(super) fn number(&self, slot: CaptureSlot) -> u64 {
        match self.values.get(&slot) {
            Some(CapturedValue::Number(value)) => *value,
            _ => panic!("validated numeric capture {slot:?}"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BindingError {
    Missing(CaptureSlot),
    Unexpected(CaptureSlot),
    Duplicate(CaptureSlot),
    TypeMismatch {
        slot: CaptureSlot,
        expected: CapturedValueKind,
        actual: CapturedValueKind,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct ProgramId(String);

impl ProgramId {
    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ProgramToken {
    id: ProgramId,
    fixture_identity: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PublicStep {
    ordinal: u8,
    operation: PublicOperation,
    request: PublicRequestShape,
    client: CaptureSlot,
    workspace: CaptureSlot,
    target: CaptureSlot,
    required_captures: BTreeSet<CaptureSlot>,
    owns_readback: bool,
}

impl PublicStep {
    fn new(case_id: CaseId, ordinal: u8, operation: PublicOperation, owns_readback: bool) -> Self {
        Self {
            ordinal,
            operation,
            request: request_shape_for_case(case_id, ordinal, operation),
            client: CaptureSlot::PrimaryClient,
            workspace: CaptureSlot::Workspace,
            target: CaptureSlot::PrimaryTarget,
            required_captures: operation_required_captures(operation),
            owns_readback,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CleanupPlan {
    owner: CaptureSlot,
    workspace: CaptureSlot,
    expected_spawned_processes: usize,
    expected_database_residue: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ValidatedPublicProgram {
    case_id: CaseId,
    id: ProgramId,
    fixture_identity: String,
    expected_result: ExpectedResult,
    required_readback: String,
    capabilities: BTreeSet<PublicCapability>,
    captures: Vec<CaptureDeclaration>,
    steps: Vec<PublicStep>,
    result_step_ordinals: Vec<u8>,
    cleanup: CleanupPlan,
}

impl ValidatedPublicProgram {
    pub(super) const fn case_id(&self) -> CaseId {
        self.case_id
    }

    pub(super) fn id(&self) -> &ProgramId {
        &self.id
    }

    pub(super) fn token(&self) -> ProgramToken {
        ProgramToken {
            id: self.id.clone(),
            fixture_identity: self.fixture_identity.clone(),
        }
    }

    pub(super) const fn expected_result(&self) -> ExpectedResult {
        self.expected_result
    }

    pub(super) fn required_readback(&self) -> &str {
        &self.required_readback
    }

    pub(super) fn capabilities(&self) -> &BTreeSet<PublicCapability> {
        &self.capabilities
    }

    pub(super) fn operations(&self) -> impl Iterator<Item = PublicOperation> + '_ {
        self.steps.iter().map(|step| step.operation)
    }

    pub(super) fn requests(&self) -> impl Iterator<Item = PublicRequestShape> + '_ {
        self.steps.iter().map(|step| step.request)
    }

    pub(super) fn result_operations(&self) -> Vec<PublicOperation> {
        self.result_step_ordinals
            .iter()
            .map(|ordinal| {
                self.steps
                    .iter()
                    .find(|step| step.ordinal == *ordinal)
                    .expect("validated result step")
                    .operation
            })
            .collect()
    }

    pub(super) fn materialized_readback_owner(&self, bindings: &CapturedBindings) -> ReadbackOwner {
        let step = self
            .steps
            .iter()
            .find(|step| step.owns_readback)
            .expect("validated readback owner");
        ReadbackOwner {
            client: bindings.text(step.client).to_owned(),
            workspace: bindings.text(step.workspace).to_owned(),
            target: bindings.text(step.target).to_owned(),
        }
    }

    pub(super) fn materialized_cleanup_owner(
        &self,
        bindings: &CapturedBindings,
    ) -> CleanupExpectation {
        CleanupExpectation {
            owner: bindings.text(self.cleanup.owner).to_owned(),
            workspace: bindings.text(self.cleanup.workspace).to_owned(),
            expected_spawned_processes: self.cleanup.expected_spawned_processes,
            expected_database_residue: self.cleanup.expected_database_residue,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ReadbackOwner {
    pub(super) client: String,
    pub(super) workspace: String,
    pub(super) target: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CleanupExpectation {
    pub(super) owner: String,
    pub(super) workspace: String,
    pub(super) expected_spawned_processes: usize,
    pub(super) expected_database_residue: usize,
}

#[derive(Debug, Clone)]
pub(super) struct AuthoredPublicProgram {
    case_id: CaseId,
    id: ProgramId,
    fixture_identity: String,
    expected_result: ExpectedResult,
    required_readback: String,
    capabilities: Vec<PublicCapability>,
    captures: Vec<CaptureDeclaration>,
    steps: Vec<PublicStep>,
    result_step_ordinals: Vec<u8>,
    cleanup: Vec<CleanupPlan>,
}

impl AuthoredPublicProgram {
    fn lower(case: &MatrixCase, fixture_ordinal: usize) -> Self {
        let operations = operations_for_case(case.id());
        let result_step_ordinals = result_operation_indexes(case.id(), &operations)
            .into_iter()
            .map(|index| u8::try_from(index + 1).expect("bounded program result ordinal"))
            .collect();
        let mut steps = operations
            .into_iter()
            .enumerate()
            .map(|(index, operation)| {
                PublicStep::new(
                    case.id(),
                    u8::try_from(index + 1).expect("bounded public step ordinal"),
                    operation,
                    false,
                )
            })
            .collect::<Vec<_>>();
        if steps
            .last()
            .is_none_or(|step| step.operation != PublicOperation::CoordinatorStatus)
        {
            steps.push(PublicStep::new(
                case.id(),
                u8::try_from(steps.len() + 1).expect("bounded status ordinal"),
                PublicOperation::CoordinatorStatus,
                true,
            ));
        } else if let Some(step) = steps.last_mut() {
            step.owns_readback = true;
        }
        let capabilities = steps
            .iter()
            .map(|step| step.operation.capability())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        Self {
            case_id: case.id(),
            id: ProgramId(format!("p04-c05-t02-{}", case.id().as_str())),
            fixture_identity: format!(
                "p04-c05-t02-fixture-{fixture_ordinal:02}-{}",
                case.id().as_str()
            ),
            expected_result: case.expected_result(),
            required_readback: case.required_readback().to_owned(),
            capabilities,
            captures: CaptureSlot::ALL
                .into_iter()
                .map(CaptureDeclaration::expected)
                .collect(),
            steps,
            result_step_ordinals,
            cleanup: vec![CleanupPlan {
                owner: CaptureSlot::CleanupOwner,
                workspace: CaptureSlot::Workspace,
                expected_spawned_processes: 0,
                expected_database_residue: 0,
            }],
        }
    }

    pub(super) fn validate(self) -> Result<ValidatedPublicProgram, ProgramValidationError> {
        if self.steps.is_empty() || self.steps.len() > MAX_PUBLIC_STEPS {
            return Err(ProgramValidationError::StepBound(self.steps.len()));
        }
        for (index, step) in self.steps.iter().enumerate() {
            if usize::from(step.ordinal) != index + 1 {
                return Err(ProgramValidationError::StepOrder);
            }
            if step.request.operation() != step.operation {
                return Err(ProgramValidationError::RequestOperationMismatch);
            }
        }
        let authored_operations = operations_for_case(self.case_id);
        let expected_result_ordinals = result_operation_indexes(self.case_id, &authored_operations)
            .into_iter()
            .map(|index| u8::try_from(index + 1).expect("bounded expected result ordinal"))
            .collect::<Vec<_>>();
        let mut expected_operations = authored_operations;
        if expected_operations
            .last()
            .is_none_or(|operation| *operation != PublicOperation::CoordinatorStatus)
        {
            expected_operations.push(PublicOperation::CoordinatorStatus);
        }
        let actual_operations = self
            .steps
            .iter()
            .map(|step| step.operation)
            .collect::<Vec<_>>();
        if actual_operations != expected_operations {
            let missing = expected_operations
                .iter()
                .copied()
                .find(|operation| !actual_operations.contains(operation))
                .unwrap_or(expected_operations[0]);
            return Err(ProgramValidationError::MissingOperation(missing));
        }
        if self.result_step_ordinals != expected_result_ordinals
            || self
                .result_step_ordinals
                .iter()
                .any(|ordinal| !self.steps.iter().any(|step| step.ordinal == *ordinal))
        {
            return Err(ProgramValidationError::MissingResultEnvelope);
        }
        let operations = self
            .steps
            .iter()
            .map(|step| step.operation)
            .collect::<BTreeSet<_>>();
        let expected_capabilities = operations
            .iter()
            .copied()
            .map(PublicOperation::capability)
            .collect::<BTreeSet<_>>();
        let actual_capabilities = self.capabilities.iter().copied().collect::<BTreeSet<_>>();
        if actual_capabilities.len() != self.capabilities.len() {
            return Err(ProgramValidationError::DuplicateCapability);
        }
        if let Some(capability) = expected_capabilities
            .difference(&actual_capabilities)
            .next()
        {
            return Err(ProgramValidationError::MissingCapability(*capability));
        }
        if let Some(capability) = actual_capabilities
            .difference(&expected_capabilities)
            .next()
        {
            return Err(ProgramValidationError::UnexpectedCapability(*capability));
        }
        let declared = self
            .captures
            .iter()
            .map(|capture| capture.slot)
            .collect::<BTreeSet<_>>();
        if declared.len() != self.captures.len() {
            return Err(ProgramValidationError::DuplicateCapture);
        }
        for slot in CaptureSlot::ALL {
            if !declared.contains(&slot) {
                return Err(ProgramValidationError::MissingCapture(slot));
            }
            let declaration = self
                .captures
                .iter()
                .find(|capture| capture.slot == slot)
                .expect("declared capture");
            if declaration.source != CaptureDeclaration::expected(slot).source {
                return Err(ProgramValidationError::CaptureSource(slot));
            }
        }
        for step in &self.steps {
            if !operations.contains(&step.operation) {
                return Err(ProgramValidationError::MissingOperation(step.operation));
            }
            for slot in step
                .required_captures
                .iter()
                .chain([step.client, step.workspace, step.target].iter())
            {
                if !declared.contains(slot) {
                    return Err(ProgramValidationError::MissingCapture(*slot));
                }
            }
        }
        let readback_owners = self.steps.iter().filter(|step| step.owns_readback).count();
        if readback_owners != 1 {
            return Err(ProgramValidationError::ReadbackOwnerCount(readback_owners));
        }
        let readback = self
            .steps
            .iter()
            .find(|step| step.owns_readback)
            .expect("single readback owner");
        if readback.operation != PublicOperation::CoordinatorStatus {
            return Err(ProgramValidationError::ReadbackOperation);
        }
        let [cleanup] = self.cleanup.as_slice() else {
            return Err(ProgramValidationError::CleanupOwnerCount(
                self.cleanup.len(),
            ));
        };
        if cleanup.owner != CaptureSlot::CleanupOwner
            || cleanup.workspace != CaptureSlot::Workspace
            || cleanup.expected_spawned_processes != 0
            || cleanup.expected_database_residue != 0
        {
            return Err(ProgramValidationError::CleanupContract);
        }
        Ok(ValidatedPublicProgram {
            case_id: self.case_id,
            id: self.id,
            fixture_identity: self.fixture_identity,
            expected_result: self.expected_result,
            required_readback: self.required_readback,
            capabilities: actual_capabilities,
            captures: self.captures,
            steps: self.steps,
            result_step_ordinals: self.result_step_ordinals,
            cleanup: cleanup.clone(),
        })
    }

    #[cfg(test)]
    pub(super) fn remove_capability_for_test(&mut self) {
        self.capabilities.pop();
    }

    #[cfg(test)]
    pub(super) fn duplicate_capability_for_test(&mut self) {
        if let Some(capability) = self.capabilities.first().copied() {
            self.capabilities.push(capability);
        }
    }

    #[cfg(test)]
    pub(super) fn remove_operation_for_test(&mut self) {
        if self.steps.len() > 1 {
            self.steps.remove(0);
        }
    }

    #[cfg(test)]
    pub(super) fn remove_capture_for_test(&mut self, slot: CaptureSlot) {
        self.captures.retain(|capture| capture.slot != slot);
    }

    #[cfg(test)]
    pub(super) fn duplicate_capture_for_test(&mut self, slot: CaptureSlot) {
        self.captures.push(CaptureDeclaration::expected(slot));
    }

    #[cfg(test)]
    pub(super) fn remove_result_envelope_for_test(&mut self) {
        self.result_step_ordinals.clear();
    }

    #[cfg(test)]
    pub(super) fn remove_readback_owner_for_test(&mut self) {
        for step in &mut self.steps {
            step.owns_readback = false;
        }
    }

    #[cfg(test)]
    pub(super) fn duplicate_readback_owner_for_test(&mut self) {
        if self.steps.len() > 1 {
            self.steps[0].owns_readback = true;
        }
    }

    #[cfg(test)]
    pub(super) fn remove_cleanup_for_test(&mut self) {
        self.cleanup.clear();
    }

    #[cfg(test)]
    pub(super) fn add_process_residue_for_test(&mut self) {
        if let Some(cleanup) = self.cleanup.first_mut() {
            cleanup.expected_spawned_processes = 1;
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ProgramValidationError {
    StepBound(usize),
    StepOrder,
    MissingCapability(PublicCapability),
    UnexpectedCapability(PublicCapability),
    DuplicateCapability,
    MissingOperation(PublicOperation),
    RequestOperationMismatch,
    MissingCapture(CaptureSlot),
    DuplicateCapture,
    CaptureSource(CaptureSlot),
    MissingResultEnvelope,
    ReadbackOwnerCount(usize),
    ReadbackOperation,
    CleanupOwnerCount(usize),
    CleanupContract,
}

#[derive(Debug)]
pub(super) struct DependencyReplanningPrograms {
    programs: Vec<ValidatedPublicProgram>,
}

impl DependencyReplanningPrograms {
    pub(super) fn lower(matrix: &DependencyReplanningMatrix) -> Result<Self, ProgramCatalogError> {
        let mut programs = Vec::with_capacity(matrix.cases().len());
        let mut cases = BTreeSet::new();
        let mut ids = BTreeSet::new();
        let mut fixtures = BTreeSet::new();
        for (index, case) in matrix.cases().iter().enumerate() {
            let program = AuthoredPublicProgram::lower(case, index + 1)
                .validate()
                .map_err(|error| ProgramCatalogError::InvalidProgram {
                    case: case.id(),
                    error,
                })?;
            if !cases.insert(program.case_id) {
                return Err(ProgramCatalogError::DuplicateCase(program.case_id));
            }
            if !ids.insert(program.id.clone()) {
                return Err(ProgramCatalogError::DuplicateProgramId(program.case_id));
            }
            if !fixtures.insert(program.fixture_identity.clone()) {
                return Err(ProgramCatalogError::ReusedFixture(program.case_id));
            }
            programs.push(program);
        }
        if programs.len() != 49 {
            return Err(ProgramCatalogError::ProgramCount(programs.len()));
        }
        Ok(Self { programs })
    }

    pub(super) fn programs(&self) -> &[ValidatedPublicProgram] {
        &self.programs
    }

    pub(super) fn program(&self, case_id: &str) -> Option<&ValidatedPublicProgram> {
        self.programs
            .iter()
            .find(|program| program.case_id.as_str() == case_id)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ProgramCatalogError {
    InvalidProgram {
        case: CaseId,
        error: ProgramValidationError,
    },
    DuplicateCase(CaseId),
    DuplicateProgramId(CaseId),
    ReusedFixture(CaseId),
    ProgramCount(usize),
}

#[cfg(test)]
pub(super) fn authored_program_for_test(
    case: &MatrixCase,
    fixture_ordinal: usize,
) -> AuthoredPublicProgram {
    AuthoredPublicProgram::lower(case, fixture_ordinal)
}

fn operation_required_captures(operation: PublicOperation) -> BTreeSet<CaptureSlot> {
    let common = [
        CaptureSlot::Workspace,
        CaptureSlot::PrimaryClient,
        CaptureSlot::PrimaryTarget,
    ];
    let specific: &[CaptureSlot] = match operation {
        PublicOperation::CoordinatorEdit => &[
            CaptureSlot::TaskOnePath,
            CaptureSlot::TaskTwoPath,
            CaptureSlot::RequestedGeneration,
        ],
        PublicOperation::CoordinatorPublishPlanning => &[
            CaptureSlot::AcceptedSnapshot,
            CaptureSlot::CandidateSnapshot,
            CaptureSlot::ContextDigest,
        ],
        PublicOperation::CoordinatorNext => &[CaptureSlot::AllocationCursor],
        PublicOperation::CoordinatorPrompt => &[
            CaptureSlot::Assignment,
            CaptureSlot::RequestedGeneration,
            CaptureSlot::ContextKey,
            CaptureSlot::ContextDigest,
        ],
        PublicOperation::CoordinatorVerify | PublicOperation::CoordinatorSubmit => &[
            CaptureSlot::Assignment,
            CaptureSlot::RequestedGeneration,
            CaptureSlot::ContextKey,
            CaptureSlot::ContextDigest,
        ],
        PublicOperation::AdminCorrect => &[
            CaptureSlot::Assignment,
            CaptureSlot::ObservedGeneration,
            CaptureSlot::ContextKey,
        ],
        PublicOperation::CoordinatorStatus => &[
            CaptureSlot::AllocationCursor,
            CaptureSlot::LifecycleRevision,
        ],
    };
    common.iter().chain(specific).copied().collect()
}

fn operations_for_case(case_id: CaseId) -> Vec<PublicOperation> {
    use PublicOperation as Operation;

    match case_id.as_str().as_str() {
        "TOP-01" | "TOP-10" => vec![Operation::CoordinatorNext],
        "TOP-02" | "TOP-03" | "TOP-04" | "TOP-05" | "TOP-06" | "TOP-09" => vec![
            Operation::CoordinatorEdit,
            Operation::CoordinatorNext,
            Operation::CoordinatorPrompt,
            Operation::CoordinatorSubmit,
        ],
        "TOP-07" => vec![Operation::CoordinatorEdit, Operation::CoordinatorNext],
        "TOP-08" => vec![
            Operation::CoordinatorEdit,
            Operation::CoordinatorEdit,
            Operation::CoordinatorNext,
        ],
        "NEG-01" | "NEG-02" | "NEG-03" | "NEG-04" | "NEG-05" | "NEG-06" | "NEG-07" | "NEG-08"
        | "NEG-09" | "NEG-10" | "NEG-11" | "NEG-12" | "NEG-13" | "NEG-14" => {
            vec![Operation::CoordinatorEdit]
        }
        "RPL-01" => vec![
            Operation::CoordinatorPublishPlanning,
            Operation::CoordinatorNext,
        ],
        "RPL-02" => vec![
            Operation::CoordinatorNext,
            Operation::CoordinatorPrompt,
            Operation::CoordinatorVerify,
            Operation::CoordinatorSubmit,
            Operation::AdminCorrect,
            Operation::CoordinatorEdit,
        ],
        "RPL-03" => vec![
            Operation::CoordinatorPublishPlanning,
            Operation::CoordinatorPublishPlanning,
        ],
        "RPL-04" => vec![
            Operation::CoordinatorNext,
            Operation::CoordinatorPrompt,
            Operation::CoordinatorSubmit,
        ],
        "RPL-05" | "RPL-07" => vec![
            Operation::AdminCorrect,
            Operation::CoordinatorNext,
            Operation::CoordinatorPrompt,
        ],
        "RPL-06" => vec![
            Operation::CoordinatorPublishPlanning,
            Operation::CoordinatorNext,
            Operation::CoordinatorPrompt,
        ],
        "REC-08" => vec![Operation::CoordinatorSubmit],
        "REC-01" | "REC-02" | "REC-03" | "REC-04" | "REC-05" | "REC-06" | "REC-07" | "REC-09" => {
            vec![
                Operation::CoordinatorPublishPlanning,
                Operation::CoordinatorNext,
                Operation::CoordinatorPrompt,
                Operation::CoordinatorSubmit,
            ]
        }
        "RES-01" | "RES-02" => vec![Operation::CoordinatorStatus],
        "RES-03" | "RES-04" => vec![Operation::CoordinatorPublishPlanning],
        "RES-05" => vec![
            Operation::AdminCorrect,
            Operation::CoordinatorNext,
            Operation::CoordinatorPrompt,
            Operation::CoordinatorSubmit,
            Operation::CoordinatorPublishPlanning,
        ],
        "COV-01" | "COV-02" | "COV-04" => vec![Operation::CoordinatorStatus],
        "COV-03" => vec![Operation::CoordinatorNext],
        unknown => panic!("matrix parser admitted undeclared case {unknown}"),
    }
}

fn result_operation_indexes(case_id: CaseId, operations: &[PublicOperation]) -> Vec<usize> {
    match case_id.as_str().as_str() {
        "RPL-02" => (0..operations.len()).collect(),
        _ => vec![operations.len() - 1],
    }
}

fn request_shape_for_case(
    case_id: CaseId,
    ordinal: u8,
    operation: PublicOperation,
) -> PublicRequestShape {
    use DependencyRequestShape as Edit;
    use PublicOperation as Operation;
    use PublicRequestShape as Request;

    match operation {
        Operation::CoordinatorEdit => Request::DependencyEdit(match case_id.as_str().as_str() {
            "TOP-02" => Edit::AddSingle,
            "TOP-03" => Edit::AddChain,
            "TOP-04" => Edit::AddFanInReverse,
            "TOP-05" => Edit::AddFanOut,
            "TOP-06" => Edit::AddIndependentBranches,
            "TOP-07" => Edit::RemoveSingle,
            "TOP-08" if ordinal == 1 => Edit::AddSingle,
            "TOP-08" => Edit::RemoveSingle,
            "TOP-09" => Edit::AddThreeReverseOrder,
            "NEG-01" => Edit::DuplicateAdd,
            "NEG-02" => Edit::RepeatedAdd,
            "NEG-03" => Edit::AbsentRemove,
            "NEG-04" => Edit::SelfEdge,
            "NEG-05" => Edit::TwoNodeCycle,
            "NEG-06" => Edit::LongCycle,
            "NEG-07" => Edit::UnknownTask,
            "NEG-08" => Edit::NonTask,
            "NEG-09" => Edit::CrossProject,
            "NEG-10" => Edit::StaleGeneration,
            "NEG-11" => Edit::IneligibleTarget,
            "NEG-12" | "RPL-02" => Edit::CandidateFrozen,
            "NEG-13" => Edit::ValidDocumentWithInvalidDependency,
            "NEG-14" => Edit::InvalidDocumentWithValidDependency,
            unknown => panic!("case {unknown} does not own coordinator_edit"),
        }),
        Operation::CoordinatorPublishPlanning => Request::PlanningPublication,
        Operation::CoordinatorNext => Request::NextAction,
        Operation::CoordinatorPrompt => Request::RolePrompt,
        Operation::CoordinatorVerify => Request::RoleVerification,
        Operation::CoordinatorSubmit => Request::RoleSubmission(if case_id.as_str() == "RPL-04" {
            SubmitOutcome::Rejected
        } else {
            SubmitOutcome::Completed
        }),
        Operation::AdminCorrect => Request::AssignmentCorrection,
        Operation::CoordinatorStatus => Request::FullStatusReadback,
    }
}
