use std::collections::{BTreeMap, BTreeSet};

use super::dependency_replanning_matrix::{
    CaseFamily, CaseId, DependencyReplanningMatrix, ExpectedResult, MatrixCase,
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

    pub(super) fn from_tool(tool: &str) -> Option<Self> {
        match tool {
            "coordinator_edit" => Some(Self::CoordinatorEdit),
            "coordinator_publish" => Some(Self::CoordinatorPublishPlanning),
            "coordinator_next" => Some(Self::CoordinatorNext),
            "coordinator_prompt" => Some(Self::CoordinatorPrompt),
            "coordinator_verify" => Some(Self::CoordinatorVerify),
            "coordinator_submit" => Some(Self::CoordinatorSubmit),
            "admin_correct" => Some(Self::AdminCorrect),
            "coordinator_status" => Some(Self::CoordinatorStatus),
            _ => None,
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum TaskReference {
    One,
    Two,
    Three,
    Four,
    Unknown,
    ForeignOne,
    Cycle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GenerationReference {
    Requested,
    Observed,
    Next,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SnapshotReference {
    Accepted,
    Candidate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AssignmentReference {
    Active,
    PlanningReview,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DependencyMutationKind {
    Add,
    Remove,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct DependencyMutation {
    pub(super) kind: DependencyMutationKind,
    pub(super) target: TaskReference,
    pub(super) prerequisite: TaskReference,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DocumentMutation {
    InsertValidSection,
    ReplaceUnknownSection,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct DependencyEditRequest {
    pub(super) semantic: CaseId,
    pub(super) shape: DependencyRequestShape,
    pub(super) generation: GenerationReference,
    pub(super) edits: Vec<DependencyMutation>,
    pub(super) document: Option<DocumentMutation>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CorrectionDirective {
    AttemptFrozen,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum PublicRequestShape {
    DependencyEdit(DependencyEditRequest),
    PlanningPublication {
        semantic: CaseId,
        accepted: SnapshotReference,
        candidate: SnapshotReference,
    },
    NextAction {
        semantic: CaseId,
        generation: GenerationReference,
    },
    RolePrompt {
        semantic: CaseId,
        assignment: AssignmentReference,
        generation: GenerationReference,
    },
    RoleVerification {
        semantic: CaseId,
        assignment: AssignmentReference,
        generation: GenerationReference,
    },
    RoleSubmission {
        semantic: CaseId,
        assignment: AssignmentReference,
        generation: GenerationReference,
        outcome: SubmitOutcome,
    },
    AssignmentCorrection {
        semantic: CaseId,
        assignment: AssignmentReference,
        generation: GenerationReference,
        directive: CorrectionDirective,
    },
    FullStatusReadback {
        semantic: CaseId,
    },
}

impl PublicRequestShape {
    const fn operation(&self) -> PublicOperation {
        match self {
            Self::DependencyEdit(_) => PublicOperation::CoordinatorEdit,
            Self::PlanningPublication { .. } => PublicOperation::CoordinatorPublishPlanning,
            Self::NextAction { .. } => PublicOperation::CoordinatorNext,
            Self::RolePrompt { .. } => PublicOperation::CoordinatorPrompt,
            Self::RoleVerification { .. } => PublicOperation::CoordinatorVerify,
            Self::RoleSubmission { .. } => PublicOperation::CoordinatorSubmit,
            Self::AssignmentCorrection { .. } => PublicOperation::AdminCorrect,
            Self::FullStatusReadback { .. } => PublicOperation::CoordinatorStatus,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DescriptorStage {
    Implementation,
    ReplanningReview,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DescriptorActionState {
    Pending,
    Reserved,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BasisState {
    AcceptedOnly,
    CandidateUnderReview,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TaskLifecycleState {
    Pending,
    CheckedOut,
    Completed,
    Accepted,
    Returned,
    Invalidated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ReviewLifecycleState {
    NotStarted,
    Pending,
    CheckedOut,
    Completed,
    Accepted,
    Invalidated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ContextReference {
    Accepted,
    Candidate,
    Stale,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct LifecycleDescriptor {
    pub(super) stage: DescriptorStage,
    pub(super) basis: BasisState,
    pub(super) action: DescriptorActionState,
    pub(super) assignment: AssignmentReference,
    pub(super) generation: GenerationReference,
    pub(super) context: ContextReference,
    pub(super) task_states: BTreeMap<TaskReference, TaskLifecycleState>,
    pub(super) review_states: BTreeMap<TaskReference, ReviewLifecycleState>,
    pub(super) reservations: BTreeSet<TaskReference>,
    pub(super) evidence: BTreeSet<TaskReference>,
    pub(super) cursor_delta: i8,
    pub(super) revision_delta: i8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum ReadbackAxis {
    Registration,
    Ownership,
    ProjectPaths,
    Cursor,
    Revision,
    Stage,
    Tasks,
    Graph,
    Readiness,
    Assignments,
    AcceptedBasis,
    CandidateBasis,
    Generations,
    Context,
    Reservations,
    Evidence,
    Findings,
    GitEvidence,
    GeneratedOperation,
    Publication,
}

impl ReadbackAxis {
    const ALL: [Self; 20] = [
        Self::Registration,
        Self::Ownership,
        Self::ProjectPaths,
        Self::Cursor,
        Self::Revision,
        Self::Stage,
        Self::Tasks,
        Self::Graph,
        Self::Readiness,
        Self::Assignments,
        Self::AcceptedBasis,
        Self::CandidateBasis,
        Self::Generations,
        Self::Context,
        Self::Reservations,
        Self::Evidence,
        Self::Findings,
        Self::GitEvidence,
        Self::GeneratedOperation,
        Self::Publication,
    ];
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CasePrecondition {
    pub(super) semantic: CaseId,
    pub(super) lifecycle: LifecycleDescriptor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TransitionEffect {
    NoEffect,
    GraphEdit,
    ReadinessAdvance,
    CandidatePublished,
    TransactionRolledBack,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ExpectedTransition {
    pub(super) semantic: CaseId,
    pub(super) effect: TransitionEffect,
    pub(super) post: LifecycleDescriptor,
    pub(super) preserved: BTreeSet<TaskReference>,
    pub(super) invalidated: BTreeSet<TaskReference>,
    pub(super) released: BTreeSet<TaskReference>,
    pub(super) evidence_invalidated: BTreeSet<TaskReference>,
    pub(super) added: BTreeSet<TaskReference>,
    pub(super) removed: BTreeSet<TaskReference>,
    pub(super) reseeded: BTreeSet<TaskReference>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ReadbackDescription {
    pub(super) semantic: CaseId,
    pub(super) client: CaptureSlot,
    pub(super) workspace: CaptureSlot,
    pub(super) target: CaptureSlot,
    pub(super) axes: BTreeSet<ReadbackAxis>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CaseDescriptor {
    pub(super) semantic: CaseId,
    pub(super) precondition: CasePrecondition,
    pub(super) requests: Vec<PublicRequestShape>,
    pub(super) expected_results: Vec<ExpectedResult>,
    pub(super) transition: ExpectedTransition,
    pub(super) readback: ReadbackDescription,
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

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct FixtureDefinitionIdentity(String);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ProgramToken {
    id: ProgramId,
    fixture_definition: FixtureDefinitionIdentity,
}

impl ProgramToken {
    pub(super) fn id(&self) -> &ProgramId {
        &self.id
    }

    pub(super) const fn fixture_definition(&self) -> &FixtureDefinitionIdentity {
        &self.fixture_definition
    }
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
    fn new(ordinal: u8, request: PublicRequestShape, owns_readback: bool) -> Self {
        let operation = request.operation();
        Self {
            ordinal,
            operation,
            request,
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
    fixture_definition: FixtureDefinitionIdentity,
    expected_result: ExpectedResult,
    required_readback: String,
    capabilities: BTreeSet<PublicCapability>,
    captures: Vec<CaptureDeclaration>,
    steps: Vec<PublicStep>,
    result_step_ordinals: Vec<u8>,
    cleanup: CleanupPlan,
    descriptor: CaseDescriptor,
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
            fixture_definition: self.fixture_definition.clone(),
        }
    }

    pub(super) const fn expected_result(&self) -> ExpectedResult {
        self.expected_result
    }

    pub(super) fn required_readback(&self) -> &str {
        &self.required_readback
    }

    pub(super) fn operations(&self) -> impl Iterator<Item = PublicOperation> + '_ {
        self.steps.iter().map(|step| step.operation)
    }

    pub(super) fn requests(&self) -> impl Iterator<Item = PublicRequestShape> + '_ {
        self.steps.iter().map(|step| step.request.clone())
    }

    pub(super) const fn descriptor(&self) -> &CaseDescriptor {
        &self.descriptor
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
    fixture_definition: FixtureDefinitionIdentity,
    expected_result: ExpectedResult,
    required_readback: String,
    capabilities: Vec<PublicCapability>,
    captures: Vec<CaptureDeclaration>,
    steps: Vec<PublicStep>,
    result_step_ordinals: Vec<u8>,
    cleanup: Vec<CleanupPlan>,
    descriptor: CaseDescriptor,
}

impl AuthoredPublicProgram {
    fn lower(case: &MatrixCase, fixture_ordinal: usize) -> Result<Self, ProgramValidationError> {
        let descriptor = descriptor_for_case(case.id());
        let requests = descriptor.requests.clone();
        let operations = requests
            .iter()
            .map(PublicRequestShape::operation)
            .collect::<Vec<_>>();
        let result_step_ordinals = result_operation_indexes(case.id(), &operations)
            .into_iter()
            .map(|index| u8::try_from(index + 1).expect("bounded program result ordinal"))
            .collect();
        let mut steps = requests
            .into_iter()
            .enumerate()
            .map(|(index, request)| {
                PublicStep::new(
                    u8::try_from(index + 1).expect("bounded public step ordinal"),
                    request,
                    false,
                )
            })
            .collect::<Vec<_>>();
        if steps
            .last()
            .is_none_or(|step| step.operation != PublicOperation::CoordinatorStatus)
        {
            steps.push(PublicStep::new(
                u8::try_from(steps.len() + 1).expect("bounded status ordinal"),
                status(descriptor.semantic),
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
        Ok(Self {
            case_id: case.id(),
            id: ProgramId(format!("p04-c05-t02-{}", case.id().as_str())),
            fixture_definition: FixtureDefinitionIdentity(format!(
                "p04-c05-t02-fixture-{fixture_ordinal:02}-{}",
                case.id().as_str()
            )),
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
            descriptor,
        })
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
        let canonical_descriptor = descriptor_for_case(self.case_id);
        if self.descriptor != canonical_descriptor {
            return Err(ProgramValidationError::DescriptorMismatch);
        }
        let mut expected_requests = canonical_descriptor.requests.clone();
        if expected_requests
            .last()
            .is_none_or(|request| request.operation() != PublicOperation::CoordinatorStatus)
        {
            expected_requests.push(status(canonical_descriptor.semantic));
        }
        if self
            .steps
            .iter()
            .map(|step| step.request.clone())
            .collect::<Vec<_>>()
            != expected_requests
        {
            return Err(ProgramValidationError::DescriptorMismatch);
        }
        if self.expected_result
            != *canonical_descriptor
                .expected_results
                .last()
                .expect("closed descriptor has a result")
        {
            return Err(ProgramValidationError::DescriptorMismatch);
        }
        let authored_operations = canonical_descriptor
            .requests
            .iter()
            .map(PublicRequestShape::operation)
            .collect::<Vec<_>>();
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
            fixture_definition: self.fixture_definition,
            expected_result: self.expected_result,
            required_readback: self.required_readback,
            capabilities: actual_capabilities,
            captures: self.captures,
            steps: self.steps,
            result_step_ordinals: self.result_step_ordinals,
            cleanup: cleanup.clone(),
            descriptor: self.descriptor,
        })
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
    DescriptorMismatch,
}

#[derive(Debug)]
pub(super) struct DependencyReplanningPrograms {
    programs: Vec<ValidatedPublicProgram>,
}

impl DependencyReplanningPrograms {
    pub(super) fn lower(matrix: &DependencyReplanningMatrix) -> Result<Self, ProgramCatalogError> {
        let mut programs = Vec::with_capacity(28);
        let mut cases = BTreeSet::new();
        let mut ids = BTreeSet::new();
        let mut fixtures = BTreeSet::new();
        for (index, case) in matrix
            .cases()
            .iter()
            .filter(|case| case.family() != CaseFamily::Coverage)
            .enumerate()
        {
            let program = AuthoredPublicProgram::lower(case, index + 1)
                .map_err(|error| ProgramCatalogError::InvalidProgram {
                    case: case.id(),
                    error,
                })?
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
            if !fixtures.insert(program.fixture_definition.clone()) {
                return Err(ProgramCatalogError::ReusedFixture(program.case_id));
            }
            programs.push(program);
        }
        if programs.len() != 28 {
            return Err(ProgramCatalogError::ProgramCount(programs.len()));
        }
        Ok(Self { programs })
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

fn result_operation_indexes(case_id: CaseId, operations: &[PublicOperation]) -> Vec<usize> {
    match case_id {
        CaseId::Rpl02 => (0..operations.len()).collect(),
        CaseId::Top01
        | CaseId::Top02
        | CaseId::Top03
        | CaseId::Top04
        | CaseId::Top05
        | CaseId::Top06
        | CaseId::Top07
        | CaseId::Top08
        | CaseId::Top09
        | CaseId::Top10
        | CaseId::Neg01
        | CaseId::Neg02
        | CaseId::Neg03
        | CaseId::Neg04
        | CaseId::Neg05
        | CaseId::Neg06
        | CaseId::Neg07
        | CaseId::Neg08
        | CaseId::Neg09
        | CaseId::Neg10
        | CaseId::Neg11
        | CaseId::Neg12
        | CaseId::Neg13
        | CaseId::Neg14
        | CaseId::Rpl01
        | CaseId::Rpl03
        | CaseId::Res03 => vec![operations.len() - 1],
        _ => unreachable!("matrix validation prevents unknown case semantics"),
    }
}

fn mutation(
    kind: DependencyMutationKind,
    target: TaskReference,
    prerequisite: TaskReference,
) -> DependencyMutation {
    DependencyMutation {
        kind,
        target,
        prerequisite,
    }
}

fn edit(
    semantic: CaseId,
    shape: DependencyRequestShape,
    generation: GenerationReference,
    edits: Vec<DependencyMutation>,
    document: Option<DocumentMutation>,
) -> PublicRequestShape {
    PublicRequestShape::DependencyEdit(DependencyEditRequest {
        semantic,
        shape,
        generation,
        edits,
        document,
    })
}

fn publish(semantic: CaseId) -> PublicRequestShape {
    PublicRequestShape::PlanningPublication {
        semantic,
        accepted: SnapshotReference::Accepted,
        candidate: SnapshotReference::Candidate,
    }
}

fn next(semantic: CaseId) -> PublicRequestShape {
    PublicRequestShape::NextAction {
        semantic,
        generation: GenerationReference::Next,
    }
}

fn prompt(semantic: CaseId, assignment: AssignmentReference) -> PublicRequestShape {
    PublicRequestShape::RolePrompt {
        semantic,
        assignment,
        generation: GenerationReference::Observed,
    }
}

fn verify(semantic: CaseId, assignment: AssignmentReference) -> PublicRequestShape {
    PublicRequestShape::RoleVerification {
        semantic,
        assignment,
        generation: GenerationReference::Observed,
    }
}

fn submit(
    semantic: CaseId,
    assignment: AssignmentReference,
    outcome: SubmitOutcome,
) -> PublicRequestShape {
    PublicRequestShape::RoleSubmission {
        semantic,
        assignment,
        generation: GenerationReference::Observed,
        outcome,
    }
}

fn correct(
    semantic: CaseId,
    assignment: AssignmentReference,
    directive: CorrectionDirective,
) -> PublicRequestShape {
    PublicRequestShape::AssignmentCorrection {
        semantic,
        assignment,
        generation: GenerationReference::Observed,
        directive,
    }
}

fn status(semantic: CaseId) -> PublicRequestShape {
    PublicRequestShape::FullStatusReadback { semantic }
}

fn dependency_requests(semantic: CaseId) -> Vec<PublicRequestShape> {
    use DependencyMutationKind::{Add, Remove};
    use DependencyRequestShape as Shape;
    use TaskReference::{Cycle, ForeignOne, Four, One, Three, Two, Unknown};
    let requested = GenerationReference::Requested;
    match semantic {
        CaseId::Top02 => vec![edit(
            semantic,
            Shape::AddSingle,
            requested,
            vec![mutation(Add, Two, One)],
            None,
        )],
        CaseId::Top03 => vec![edit(
            semantic,
            Shape::AddChain,
            requested,
            vec![mutation(Add, Two, One), mutation(Add, Three, Two)],
            None,
        )],
        CaseId::Top04 => vec![edit(
            semantic,
            Shape::AddFanInReverse,
            requested,
            vec![mutation(Add, Three, Two), mutation(Add, Three, One)],
            None,
        )],
        CaseId::Top05 => vec![edit(
            semantic,
            Shape::AddFanOut,
            requested,
            vec![mutation(Add, Two, One), mutation(Add, Three, One)],
            None,
        )],
        CaseId::Top06 => vec![edit(
            semantic,
            Shape::AddIndependentBranches,
            requested,
            vec![mutation(Add, Two, One), mutation(Add, Four, Three)],
            None,
        )],
        CaseId::Top07 => vec![edit(
            semantic,
            Shape::RemoveSingle,
            requested,
            vec![mutation(Remove, Two, One)],
            None,
        )],
        CaseId::Top08 => vec![
            edit(
                semantic,
                Shape::AddSingle,
                requested,
                vec![mutation(Add, Two, One)],
                None,
            ),
            edit(
                semantic,
                Shape::RemoveSingle,
                requested,
                vec![mutation(Remove, Two, One)],
                None,
            ),
        ],
        CaseId::Top09 => vec![edit(
            semantic,
            Shape::AddThreeReverseOrder,
            requested,
            vec![
                mutation(Add, Four, Three),
                mutation(Add, Four, One),
                mutation(Add, Four, Two),
            ],
            None,
        )],
        CaseId::Neg01 => vec![edit(
            semantic,
            Shape::DuplicateAdd,
            requested,
            vec![mutation(Add, Two, One), mutation(Add, Two, One)],
            None,
        )],
        CaseId::Neg02 => vec![edit(
            semantic,
            Shape::RepeatedAdd,
            requested,
            vec![mutation(Add, Two, One)],
            None,
        )],
        CaseId::Neg03 => vec![edit(
            semantic,
            Shape::AbsentRemove,
            requested,
            vec![mutation(Remove, Two, One)],
            None,
        )],
        CaseId::Neg04 => vec![edit(
            semantic,
            Shape::SelfEdge,
            requested,
            vec![mutation(Add, One, One)],
            None,
        )],
        CaseId::Neg05 => vec![edit(
            semantic,
            Shape::TwoNodeCycle,
            requested,
            vec![mutation(Add, Two, One)],
            None,
        )],
        CaseId::Neg06 => vec![edit(
            semantic,
            Shape::LongCycle,
            requested,
            vec![mutation(Add, Three, One)],
            None,
        )],
        CaseId::Neg07 => vec![edit(
            semantic,
            Shape::UnknownTask,
            requested,
            vec![mutation(Add, Two, Unknown)],
            None,
        )],
        CaseId::Neg08 => vec![edit(
            semantic,
            Shape::NonTask,
            requested,
            vec![mutation(Add, Two, Cycle)],
            None,
        )],
        CaseId::Neg09 => vec![edit(
            semantic,
            Shape::CrossProject,
            requested,
            vec![mutation(Add, Two, ForeignOne)],
            None,
        )],
        CaseId::Neg10 => vec![edit(
            semantic,
            Shape::StaleGeneration,
            GenerationReference::Requested,
            vec![mutation(Add, Two, One)],
            None,
        )],
        CaseId::Neg11 => vec![edit(
            semantic,
            Shape::IneligibleTarget,
            requested,
            vec![mutation(Add, Two, One)],
            None,
        )],
        CaseId::Neg12 | CaseId::Rpl02 => vec![edit(
            semantic,
            Shape::CandidateFrozen,
            requested,
            vec![mutation(Add, Two, One)],
            None,
        )],
        CaseId::Neg13 => vec![edit(
            semantic,
            Shape::ValidDocumentWithInvalidDependency,
            requested,
            vec![mutation(Add, One, One)],
            Some(DocumentMutation::InsertValidSection),
        )],
        CaseId::Neg14 => vec![edit(
            semantic,
            Shape::InvalidDocumentWithValidDependency,
            requested,
            vec![mutation(Add, Two, One)],
            Some(DocumentMutation::ReplaceUnknownSection),
        )],
        _ => panic!("non-dependency semantic passed to dependency_requests: {semantic:?}"),
    }
}

fn requests_for_semantic(semantic: CaseId) -> Vec<PublicRequestShape> {
    let active = AssignmentReference::Active;
    match semantic {
        CaseId::Top01 => vec![next(semantic)],
        CaseId::Top02 => [
            dependency_requests(semantic),
            vec![
                next(semantic),
                prompt(semantic, active),
                submit(semantic, active, SubmitOutcome::Completed),
            ],
        ]
        .concat(),
        CaseId::Top03 => [
            dependency_requests(semantic),
            vec![
                next(semantic),
                prompt(semantic, active),
                submit(semantic, active, SubmitOutcome::Completed),
            ],
        ]
        .concat(),
        CaseId::Top04 => [
            dependency_requests(semantic),
            vec![
                next(semantic),
                prompt(semantic, active),
                submit(semantic, active, SubmitOutcome::Completed),
            ],
        ]
        .concat(),
        CaseId::Top05 => [
            dependency_requests(semantic),
            vec![
                next(semantic),
                prompt(semantic, active),
                submit(semantic, active, SubmitOutcome::Completed),
            ],
        ]
        .concat(),
        CaseId::Top06 => [
            dependency_requests(semantic),
            vec![
                next(semantic),
                prompt(semantic, active),
                submit(semantic, active, SubmitOutcome::Completed),
            ],
        ]
        .concat(),
        CaseId::Top07 => [dependency_requests(semantic), vec![next(semantic)]].concat(),
        CaseId::Top08 => [dependency_requests(semantic), vec![next(semantic)]].concat(),
        CaseId::Top09 => [
            dependency_requests(semantic),
            vec![
                next(semantic),
                prompt(semantic, active),
                submit(semantic, active, SubmitOutcome::Completed),
            ],
        ]
        .concat(),
        CaseId::Top10 => vec![next(semantic)],
        CaseId::Neg01 => dependency_requests(semantic),
        CaseId::Neg02 => dependency_requests(semantic),
        CaseId::Neg03 => dependency_requests(semantic),
        CaseId::Neg04 => dependency_requests(semantic),
        CaseId::Neg05 => dependency_requests(semantic),
        CaseId::Neg06 => dependency_requests(semantic),
        CaseId::Neg07 => dependency_requests(semantic),
        CaseId::Neg08 => dependency_requests(semantic),
        CaseId::Neg09 => dependency_requests(semantic),
        CaseId::Neg10 => dependency_requests(semantic),
        CaseId::Neg11 => dependency_requests(semantic),
        CaseId::Neg12 => dependency_requests(semantic),
        CaseId::Neg13 => dependency_requests(semantic),
        CaseId::Neg14 => dependency_requests(semantic),
        CaseId::Rpl01 => vec![publish(semantic), next(semantic)],
        CaseId::Rpl02 => vec![
            next(semantic),
            prompt(semantic, active),
            verify(semantic, active),
            submit(semantic, active, SubmitOutcome::Completed),
            correct(semantic, active, CorrectionDirective::AttemptFrozen),
            dependency_requests(semantic).remove(0),
        ],
        CaseId::Rpl03 => vec![publish(semantic), publish(semantic)],
        CaseId::Res03 => vec![publish(semantic)],
        _ => unreachable!("matrix validation prevents unknown case semantics"),
    }
}

fn lifecycle_for_semantic(
    semantic: CaseId,
) -> (LifecycleDescriptor, LifecycleDescriptor, TransitionEffect) {
    use AssignmentReference::{Active, PlanningReview};
    use BasisState::{AcceptedOnly, CandidateUnderReview};
    use DescriptorActionState::{Pending, Reserved};
    use DescriptorStage::{Implementation, ReplanningReview};
    use GenerationReference::{Next, Observed, Requested};
    use TaskReference::One;
    let lifecycle = |stage: DescriptorStage,
                     basis: BasisState,
                     action: DescriptorActionState,
                     assignment: AssignmentReference,
                     generation: GenerationReference,
                     reserved: &[TaskReference],
                     evidence: &[TaskReference],
                     cursor_delta: i8,
                     revision_delta: i8| {
        let context = match basis {
            BasisState::AcceptedOnly => ContextReference::Accepted,
            BasisState::CandidateUnderReview => ContextReference::Candidate,
        };
        let mut task_states = [
            TaskReference::One,
            TaskReference::Two,
            TaskReference::Three,
            TaskReference::Four,
        ]
        .into_iter()
        .map(|task| (task, TaskLifecycleState::Pending))
        .collect::<BTreeMap<_, _>>();
        let mut review_states = [
            TaskReference::One,
            TaskReference::Two,
            TaskReference::Three,
            TaskReference::Four,
        ]
        .into_iter()
        .map(|task| (task, ReviewLifecycleState::NotStarted))
        .collect::<BTreeMap<_, _>>();
        match action {
            DescriptorActionState::Pending => {}
            DescriptorActionState::Reserved => {
                task_states.insert(TaskReference::One, TaskLifecycleState::CheckedOut);
            }
        }
        if stage == DescriptorStage::ReplanningReview {
            review_states.insert(
                TaskReference::One,
                if action == DescriptorActionState::Reserved {
                    ReviewLifecycleState::CheckedOut
                } else {
                    ReviewLifecycleState::Pending
                },
            );
        }
        LifecycleDescriptor {
            stage,
            basis,
            action,
            assignment,
            generation,
            context,
            task_states,
            review_states,
            reservations: reserved.iter().copied().collect(),
            evidence: evidence.iter().copied().collect(),
            cursor_delta,
            revision_delta,
        }
    };
    let pending = || {
        lifecycle(
            Implementation,
            AcceptedOnly,
            Pending,
            Active,
            Requested,
            &[],
            &[],
            0,
            0,
        )
    };
    let graph = |effect| {
        let pre = pending();
        let mut post = pre.clone();
        post.revision_delta = 1;
        (pre, post, effect)
    };
    let no_effect = || {
        let pre = pending();
        (pre.clone(), pre, TransitionEffect::NoEffect)
    };
    match semantic {
        CaseId::Top01 => no_effect(),
        CaseId::Top02 => graph(TransitionEffect::ReadinessAdvance),
        CaseId::Top03 => graph(TransitionEffect::ReadinessAdvance),
        CaseId::Top04 => graph(TransitionEffect::GraphEdit),
        CaseId::Top05 => graph(TransitionEffect::ReadinessAdvance),
        CaseId::Top06 => graph(TransitionEffect::ReadinessAdvance),
        CaseId::Top07 => graph(TransitionEffect::ReadinessAdvance),
        CaseId::Top08 => no_effect(),
        CaseId::Top09 => graph(TransitionEffect::GraphEdit),
        CaseId::Top10 => no_effect(),
        CaseId::Neg01 => graph(TransitionEffect::GraphEdit),
        CaseId::Neg02 => no_effect(),
        CaseId::Neg03 => no_effect(),
        CaseId::Neg04 => no_effect(),
        CaseId::Neg05 => no_effect(),
        CaseId::Neg06 => no_effect(),
        CaseId::Neg07 => no_effect(),
        CaseId::Neg08 => no_effect(),
        CaseId::Neg09 => no_effect(),
        CaseId::Neg10 => {
            let mut pre = lifecycle(
                Implementation,
                AcceptedOnly,
                Pending,
                Active,
                Observed,
                &[],
                &[],
                0,
                0,
            );
            pre.context = ContextReference::Stale;
            (pre.clone(), pre, TransitionEffect::NoEffect)
        }
        CaseId::Neg11 => {
            let mut pre = lifecycle(
                Implementation,
                AcceptedOnly,
                Reserved,
                Active,
                Observed,
                &[One],
                &[],
                0,
                0,
            );
            pre.task_states
                .insert(TaskReference::Two, TaskLifecycleState::Accepted);
            pre.review_states
                .insert(TaskReference::Two, ReviewLifecycleState::Accepted);
            (pre.clone(), pre, TransitionEffect::NoEffect)
        }
        CaseId::Neg12 => {
            let pre = lifecycle(
                ReplanningReview,
                CandidateUnderReview,
                Reserved,
                PlanningReview,
                Observed,
                &[One],
                &[One],
                0,
                0,
            );
            (pre.clone(), pre, TransitionEffect::NoEffect)
        }
        CaseId::Neg13 => no_effect(),
        CaseId::Neg14 => no_effect(),
        CaseId::Rpl01 => {
            let pre = lifecycle(
                Implementation,
                AcceptedOnly,
                Reserved,
                Active,
                Observed,
                &[One],
                &[One],
                0,
                0,
            );
            let post = lifecycle(
                ReplanningReview,
                CandidateUnderReview,
                Pending,
                PlanningReview,
                Next,
                &[One],
                &[One],
                0,
                1,
            );
            (pre, post, TransitionEffect::CandidatePublished)
        }
        CaseId::Rpl02 => {
            let pre = lifecycle(
                ReplanningReview,
                CandidateUnderReview,
                Reserved,
                PlanningReview,
                Observed,
                &[One],
                &[One],
                0,
                0,
            );
            (pre.clone(), pre, TransitionEffect::NoEffect)
        }
        CaseId::Rpl03 => {
            let pre = lifecycle(
                ReplanningReview,
                CandidateUnderReview,
                Pending,
                PlanningReview,
                Observed,
                &[],
                &[One],
                0,
                0,
            );
            (pre.clone(), pre, TransitionEffect::NoEffect)
        }
        CaseId::Res03 => {
            let pre = lifecycle(
                Implementation,
                AcceptedOnly,
                Reserved,
                Active,
                Observed,
                &[One],
                &[One],
                0,
                0,
            );
            (pre.clone(), pre, TransitionEffect::TransactionRolledBack)
        }
        _ => unreachable!("matrix validation prevents unknown case semantics"),
    }
}

fn expected_results(semantic: CaseId, request_count: usize) -> Vec<ExpectedResult> {
    let result = match semantic {
        CaseId::Neg04
        | CaseId::Neg05
        | CaseId::Neg06
        | CaseId::Neg07
        | CaseId::Neg08
        | CaseId::Neg09
        | CaseId::Neg11
        | CaseId::Neg12
        | CaseId::Neg13
        | CaseId::Neg14
        | CaseId::Rpl02
        | CaseId::Rpl03 => ExpectedResult::CoordinationRejected,
        CaseId::Neg10 => ExpectedResult::StaleGeneration,
        CaseId::Res03 => ExpectedResult::RetryableBackendFailure,
        CaseId::Top01
        | CaseId::Top02
        | CaseId::Top03
        | CaseId::Top04
        | CaseId::Top05
        | CaseId::Top06
        | CaseId::Top07
        | CaseId::Top08
        | CaseId::Top09
        | CaseId::Top10
        | CaseId::Neg01
        | CaseId::Neg02
        | CaseId::Neg03
        | CaseId::Rpl01 => ExpectedResult::Success,
        _ => unreachable!("matrix validation prevents unknown case semantics"),
    };
    if semantic == CaseId::Rpl02 {
        vec![result; request_count]
    } else {
        vec![result]
    }
}

type TransitionSets = (
    BTreeSet<TaskReference>,
    BTreeSet<TaskReference>,
    BTreeSet<TaskReference>,
    BTreeSet<TaskReference>,
    BTreeSet<TaskReference>,
    BTreeSet<TaskReference>,
    BTreeSet<TaskReference>,
);

fn transition_sets(semantic: CaseId) -> TransitionSets {
    use TaskReference::{Four, One, Three, Two};
    let set = |tasks: &[TaskReference]| tasks.iter().copied().collect::<BTreeSet<_>>();
    let empty = || BTreeSet::new();
    match semantic {
        CaseId::Res03 => (
            set(&[One, Two, Three, Four]),
            empty(),
            empty(),
            empty(),
            empty(),
            empty(),
            empty(),
        ),
        CaseId::Top01
        | CaseId::Top02
        | CaseId::Top03
        | CaseId::Top04
        | CaseId::Top05
        | CaseId::Top06
        | CaseId::Top07
        | CaseId::Top08
        | CaseId::Top09
        | CaseId::Top10
        | CaseId::Neg01
        | CaseId::Neg02
        | CaseId::Neg03
        | CaseId::Neg04
        | CaseId::Neg05
        | CaseId::Neg06
        | CaseId::Neg07
        | CaseId::Neg08
        | CaseId::Neg09
        | CaseId::Neg10
        | CaseId::Neg11
        | CaseId::Neg12
        | CaseId::Neg13
        | CaseId::Neg14
        | CaseId::Rpl01
        | CaseId::Rpl02
        | CaseId::Rpl03 => (
            empty(),
            empty(),
            empty(),
            empty(),
            empty(),
            empty(),
            empty(),
        ),
        _ => unreachable!("matrix validation prevents unknown case semantics"),
    }
}

fn descriptor_for_case(case_id: CaseId) -> CaseDescriptor {
    let semantic = case_id;
    let requests = requests_for_semantic(semantic);
    let (pre, post, effect) = lifecycle_for_semantic(semantic);
    let (preserved, invalidated, released, evidence_invalidated, added, removed, reseeded) =
        transition_sets(semantic);
    CaseDescriptor {
        semantic,
        precondition: CasePrecondition {
            semantic,
            lifecycle: pre,
        },
        expected_results: expected_results(semantic, requests.len()),
        transition: ExpectedTransition {
            semantic,
            effect,
            post,
            preserved,
            invalidated,
            released,
            evidence_invalidated,
            added,
            removed,
            reseeded,
        },
        readback: ReadbackDescription {
            semantic,
            client: CaptureSlot::PrimaryClient,
            workspace: CaptureSlot::Workspace,
            target: CaptureSlot::PrimaryTarget,
            axes: ReadbackAxis::ALL.into_iter().collect(),
        },
        requests,
    }
}
