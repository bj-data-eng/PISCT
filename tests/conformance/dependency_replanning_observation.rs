use super::{
    dependency_replanning_matrix::{
        ExpectedResult, OracleDependencyGraph, PreparedOracleExpectation, ProjectIdentity,
        TaskIdentity,
    },
    dependency_replanning_program::{
        AssignmentReference, BasisState, CaptureSlot, CapturedBindings, DescriptorActionState,
        DescriptorStage, GenerationReference, LifecycleDescriptor, ProgramToken, TaskReference,
        ValidatedPublicProgram,
    },
    dependency_replanning_receipt::{
        AuthoritativeTestReceipt, CaptureNormalizationError, CleanupReport, NormalizedActionState,
        NormalizedAssignmentState, NormalizedGitEvidenceState, NormalizedPlanningState,
        NormalizedPublicReadback, NormalizedPublicState, NormalizedStage, ObservationEvidence,
        PublicResultClass, PublicResultEnvelope,
    },
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone)]
struct PendingObservation {
    program: ValidatedPublicProgram,
    token: ProgramToken,
    expected_workspace: String,
    expected_client: String,
    expected_target: String,
    expected_result: PublicResultEnvelope,
    expected_pre_readback: NormalizedPublicReadback,
    expected_post_readback: NormalizedPublicReadback,
    expected_cleanup: CleanupReport,
    oracle: PreparedOracleExpectation,
}

#[derive(Debug, Clone)]
enum ClosureState {
    Vacant,
    Pending(Box<PendingObservation>),
    Committed(Box<AuthoritativeTestReceipt>),
}

#[derive(Debug, Clone)]
pub(super) struct PreparedObservationClosure {
    state: ClosureState,
}

impl PreparedObservationClosure {
    pub(super) const fn new() -> Self {
        Self {
            state: ClosureState::Vacant,
        }
    }

    pub(super) fn prepare(
        &mut self,
        program: &ValidatedPublicProgram,
        oracle_pre_state: &OracleDependencyGraph,
        oracle: PreparedOracleExpectation,
        bindings: &CapturedBindings,
    ) -> Result<(), ObservationError> {
        match self.state {
            ClosureState::Pending(_) => return Err(ObservationError::AlreadyPrepared),
            ClosureState::Committed(_) => return Err(ObservationError::IntentConsumed),
            ClosureState::Vacant => {}
        }
        if program.case_id() != oracle.case_id() {
            return Err(ObservationError::CaseMismatch);
        }
        if program.expected_result() != oracle.expected_result() {
            return Err(ObservationError::ResultMismatch);
        }
        let expected_pre_state = expected_state(
            bindings,
            &program.descriptor().precondition.lifecycle,
            oracle_pre_state.edges().clone(),
            oracle_pre_state.eligible_tasks(),
        );
        let expected_post_state = expected_state(
            bindings,
            &program.descriptor().transition.post,
            oracle.expected_edges().clone(),
            oracle.expected_eligible().to_vec(),
        );
        validate_pre_state_bindings(bindings, &expected_pre_state)?;
        validate_stable_post_bindings(bindings, &expected_post_state)?;
        if expected_post_state.dependencies != *oracle.expected_edges()
            || expected_post_state.eligible != oracle.expected_eligible()
        {
            return Err(ObservationError::OracleMismatch);
        }
        if program.expected_result() != ExpectedResult::Success
            && expected_post_state != expected_pre_state
        {
            return Err(ObservationError::RejectedEffect);
        }
        let owner = program.materialized_readback_owner(bindings);
        let expected_pre_readback = NormalizedPublicReadback {
            owner: owner.clone(),
            state: expected_pre_state,
        };
        let expected_post_readback = NormalizedPublicReadback {
            owner,
            state: expected_post_state,
        };
        let expected_cleanup =
            CleanupReport::expected(&program.materialized_cleanup_owner(bindings));
        self.state = ClosureState::Pending(Box::new(PendingObservation {
            program: program.clone(),
            token: program.token(),
            expected_workspace: bindings.text(CaptureSlot::Workspace).to_owned(),
            expected_client: bindings.text(CaptureSlot::PrimaryClient).to_owned(),
            expected_target: bindings.text(CaptureSlot::PrimaryTarget).to_owned(),
            expected_result: expected_result(program, bindings),
            expected_pre_readback,
            expected_post_readback,
            expected_cleanup,
            oracle,
        }));
        Ok(())
    }

    pub(super) fn observe(
        &mut self,
        evidence: ObservationEvidence,
    ) -> Result<&AuthoritativeTestReceipt, ObservationError> {
        let pending = match &self.state {
            ClosureState::Vacant => return Err(ObservationError::NotPrepared),
            ClosureState::Committed(_) => return Err(ObservationError::SecondCommit),
            ClosureState::Pending(pending) => pending,
        };
        let evidence = evidence
            .normalize()
            .map_err(ObservationError::CaptureNormalization)?;
        if evidence.execution_id.is_empty() {
            return Err(ObservationError::MissingExecutionIdentity);
        }
        if evidence.case_id != pending.program.case_id().as_str() {
            return Err(ObservationError::CaseMismatch);
        }
        if evidence.program_token != pending.token {
            return Err(ObservationError::ProgramMismatch);
        }
        if evidence.workspace != pending.expected_workspace {
            return Err(ObservationError::WorkspaceMismatch);
        }
        if evidence.client != pending.expected_client {
            return Err(ObservationError::ClientMismatch);
        }
        if evidence.target != pending.expected_target {
            return Err(ObservationError::TargetMismatch);
        }
        if evidence.result != pending.expected_result {
            return Err(ObservationError::ResultMismatch);
        }
        if evidence.pre_readback != pending.expected_pre_readback
            || evidence.post_readback != pending.expected_post_readback
        {
            return Err(ObservationError::ReadbackMismatch);
        }
        if evidence.cleanup != pending.expected_cleanup {
            return Err(ObservationError::CleanupMismatch);
        }
        let _committed_oracle_case = pending.oracle.case_id();
        let receipt = AuthoritativeTestReceipt::commit(&pending.program, evidence);
        self.state = ClosureState::Committed(Box::new(receipt));
        match &self.state {
            ClosureState::Committed(receipt) => Ok(receipt),
            _ => unreachable!("observation just committed"),
        }
    }

    pub(super) fn committed_receipt(&self) -> Option<&AuthoritativeTestReceipt> {
        match &self.state {
            ClosureState::Committed(receipt) => Some(receipt),
            ClosureState::Vacant | ClosureState::Pending(_) => None,
        }
    }
}

fn expected_result(
    program: &ValidatedPublicProgram,
    bindings: &CapturedBindings,
) -> PublicResultEnvelope {
    let operations = program.result_operations();
    let class = match program.expected_result() {
        ExpectedResult::Success => PublicResultClass::Success,
        ExpectedResult::CoordinationRejected => PublicResultClass::CoordinationRejected,
        ExpectedResult::StaleGeneration => PublicResultClass::StaleGeneration {
            expected: bindings.number(CaptureSlot::RequestedGeneration),
            observed: bindings.number(CaptureSlot::ObservedGeneration),
        },
        ExpectedResult::AuthorizationDenied => PublicResultClass::AuthorizationDenied,
        ExpectedResult::RetryableBackendFailure => PublicResultClass::RetryableBackendFailure,
    };
    PublicResultEnvelope {
        operation_names: operations
            .iter()
            .map(|operation| operation.tool().to_owned())
            .collect(),
        operations,
        target: bindings.text(CaptureSlot::PrimaryTarget).to_owned(),
        class,
    }
}

fn expected_state(
    bindings: &CapturedBindings,
    lifecycle: &LifecycleDescriptor,
    dependencies: BTreeSet<super::dependency_replanning_matrix::DependencyEdge>,
    eligible: Vec<TaskIdentity>,
) -> NormalizedPublicState {
    let project = ProjectIdentity::new(1).expect("positive fixture project");
    let tasks = [1_u16, 2, 3, 4]
        .map(|number| TaskIdentity::new(project, 1, 2, 5, number).expect("positive fixture task"));
    let task_slots = [
        CaptureSlot::TaskOnePath,
        CaptureSlot::TaskTwoPath,
        CaptureSlot::TaskThreePath,
        CaptureSlot::TaskFourPath,
    ];
    let task_paths = tasks
        .into_iter()
        .zip(task_slots)
        .map(|(task, slot)| (task, bindings.text(slot).to_owned()))
        .collect();
    let generation = match lifecycle.generation {
        GenerationReference::Requested => bindings.number(CaptureSlot::RequestedGeneration),
        GenerationReference::Observed => bindings.number(CaptureSlot::ObservedGeneration),
        GenerationReference::Next => bindings.number(CaptureSlot::ObservedGeneration) + 1,
    };
    let stage = normalized_stage(lifecycle.stage);
    let assignment_state = match lifecycle.action {
        DescriptorActionState::Pending | DescriptorActionState::Returned => {
            NormalizedActionState::Pending
        }
        DescriptorActionState::Reserved => NormalizedActionState::Reserved,
        DescriptorActionState::Accepted => NormalizedActionState::Accepted,
        DescriptorActionState::Invalidated => NormalizedActionState::Invalidated,
    };
    let (role, action) = match lifecycle.assignment {
        AssignmentReference::Active => ("worker", "implement"),
        AssignmentReference::ReturnedAuthor => ("author", "revise_planning"),
        AssignmentReference::PlanningReview => ("reviewer", "review_planning"),
        AssignmentReference::Invalidated => ("worker", "invalidated_implementation"),
    };
    let assignment = NormalizedAssignmentState {
        assignment: bindings.text(CaptureSlot::Assignment).to_owned(),
        generation,
        context_key: bindings.text(CaptureSlot::ContextKey).to_owned(),
        context_digest: bindings.text(CaptureSlot::ContextDigest).to_owned(),
        role: role.into(),
        action: action.into(),
        stage,
        state: assignment_state,
        dependencies: Vec::new(),
        reservation_owner: (assignment_state == NormalizedActionState::Reserved)
            .then(|| bindings.text(CaptureSlot::PrimaryClient).to_owned()),
        persisted_gate_digest: None,
    };
    let reservations = lifecycle
        .reservations
        .iter()
        .filter_map(|reference| task_for_reference(*reference, tasks))
        .collect();
    let evidence_digests = lifecycle
        .evidence
        .iter()
        .filter_map(|reference| task_for_reference(*reference, tasks))
        .map(|task| (task, bindings.text(CaptureSlot::ContextDigest).to_owned()))
        .collect();
    let candidate_snapshot = match lifecycle.basis {
        BasisState::AcceptedOnly | BasisState::Promoted => None,
        BasisState::CandidateUnderReview
        | BasisState::CandidateReturned
        | BasisState::CorrectedCandidate => {
            Some(bindings.text(CaptureSlot::CandidateSnapshot).to_owned())
        }
    };
    NormalizedPublicState {
        registered: true,
        workspace: bindings.text(CaptureSlot::Workspace).to_owned(),
        project_paths: vec!["P01".into()],
        target: bindings.text(CaptureSlot::PrimaryTarget).to_owned(),
        allocation_cursor: bindings
            .number(CaptureSlot::AllocationCursor)
            .checked_add_signed(i64::from(lifecycle.cursor_delta))
            .expect("bounded cursor delta"),
        lifecycle_revision: bindings
            .number(CaptureSlot::LifecycleRevision)
            .checked_add_signed(i64::from(lifecycle.revision_delta))
            .expect("bounded revision delta"),
        stage,
        task_paths,
        dependencies,
        eligible,
        assignments: BTreeMap::from([(tasks[0], assignment)]),
        planning: NormalizedPlanningState {
            accepted_snapshot: bindings.text(CaptureSlot::AcceptedSnapshot).to_owned(),
            candidate_snapshot,
            basis_digest: bindings.text(CaptureSlot::ContextDigest).to_owned(),
            interrupted_stage: (stage == NormalizedStage::Interrupted)
                .then_some(NormalizedStage::Implementation),
        },
        reservations,
        evidence_digests,
        findings: Vec::new(),
        git_evidence: NormalizedGitEvidenceState {
            repository_head: "commit:fixture-head".into(),
            status_digest: "sha256:fixture-status".into(),
            commits: Vec::new(),
            spans: Vec::new(),
        },
        generated_operation: None,
        publication: None,
    }
}

fn normalized_stage(stage: DescriptorStage) -> NormalizedStage {
    match stage {
        DescriptorStage::Planning => NormalizedStage::Planning,
        DescriptorStage::Implementation => NormalizedStage::Implementation,
        DescriptorStage::ReplanningReview => NormalizedStage::ReplanningReview,
        DescriptorStage::Interrupted => NormalizedStage::Interrupted,
        DescriptorStage::Complete => NormalizedStage::Complete,
    }
}

fn task_for_reference(reference: TaskReference, tasks: [TaskIdentity; 4]) -> Option<TaskIdentity> {
    match reference {
        TaskReference::One => Some(tasks[0]),
        TaskReference::Two => Some(tasks[1]),
        TaskReference::Three => Some(tasks[2]),
        TaskReference::Four => Some(tasks[3]),
        TaskReference::Unknown | TaskReference::ForeignOne | TaskReference::Cycle => None,
    }
}

fn validate_pre_state_bindings(
    bindings: &CapturedBindings,
    state: &NormalizedPublicState,
) -> Result<(), ObservationError> {
    if state.workspace != bindings.text(CaptureSlot::Workspace)
        || state.target != bindings.text(CaptureSlot::PrimaryTarget)
        || state.allocation_cursor != bindings.number(CaptureSlot::AllocationCursor)
        || state.lifecycle_revision != bindings.number(CaptureSlot::LifecycleRevision)
        || state.planning.accepted_snapshot != bindings.text(CaptureSlot::AcceptedSnapshot)
        || state
            .planning
            .candidate_snapshot
            .as_deref()
            .is_some_and(|snapshot| snapshot != bindings.text(CaptureSlot::CandidateSnapshot))
        || state.planning.basis_digest != bindings.text(CaptureSlot::ContextDigest)
    {
        return Err(ObservationError::CaptureBindingMismatch);
    }
    let task_slots = [
        CaptureSlot::TaskOnePath,
        CaptureSlot::TaskTwoPath,
        CaptureSlot::TaskThreePath,
        CaptureSlot::TaskFourPath,
    ];
    if state.task_paths.len() != task_slots.len()
        || !state
            .task_paths
            .values()
            .zip(task_slots)
            .all(|(path, slot)| path == bindings.text(slot))
    {
        return Err(ObservationError::CaptureBindingMismatch);
    }
    let assignment = state
        .assignments
        .values()
        .next()
        .ok_or(ObservationError::CaptureBindingMismatch)?;
    if assignment.assignment != bindings.text(CaptureSlot::Assignment)
        || ![
            bindings.number(CaptureSlot::RequestedGeneration),
            bindings.number(CaptureSlot::ObservedGeneration),
            bindings.number(CaptureSlot::ObservedGeneration) + 1,
        ]
        .contains(&assignment.generation)
        || assignment.context_key != bindings.text(CaptureSlot::ContextKey)
        || assignment.context_digest != bindings.text(CaptureSlot::ContextDigest)
    {
        return Err(ObservationError::CaptureBindingMismatch);
    }
    Ok(())
}

fn validate_stable_post_bindings(
    bindings: &CapturedBindings,
    state: &NormalizedPublicState,
) -> Result<(), ObservationError> {
    if state.workspace != bindings.text(CaptureSlot::Workspace)
        || state.target != bindings.text(CaptureSlot::PrimaryTarget)
    {
        return Err(ObservationError::CaptureBindingMismatch);
    }
    let expected_paths = [
        CaptureSlot::TaskOnePath,
        CaptureSlot::TaskTwoPath,
        CaptureSlot::TaskThreePath,
        CaptureSlot::TaskFourPath,
    ]
    .into_iter()
    .map(|slot| bindings.text(slot))
    .collect::<Vec<_>>();
    if state.task_paths.len() != expected_paths.len()
        || state
            .task_paths
            .values()
            .map(String::as_str)
            .ne(expected_paths)
    {
        return Err(ObservationError::CaptureBindingMismatch);
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ObservationError {
    NotPrepared,
    AlreadyPrepared,
    IntentConsumed,
    MissingExecutionIdentity,
    ProgramMismatch,
    CaseMismatch,
    WorkspaceMismatch,
    ClientMismatch,
    TargetMismatch,
    ResultMismatch,
    CaptureBindingMismatch,
    OracleMismatch,
    RejectedEffect,
    ReadbackMismatch,
    CleanupMismatch,
    SecondCommit,
    CaptureNormalization(CaptureNormalizationError),
}
