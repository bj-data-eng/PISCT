use super::{
    dependency_replanning_matrix::{ExpectedResult, PreparedOracleExpectation},
    dependency_replanning_program::{
        CaptureSlot, CapturedBindings, ProgramToken, ValidatedPublicProgram,
    },
    dependency_replanning_receipt::{
        AuthoritativeTestReceipt, CleanupReport, NormalizedPublicReadback, NormalizedPublicState,
        ObservationEvidence, PublicResultEnvelope,
    },
};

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
        oracle: PreparedOracleExpectation,
        bindings: &CapturedBindings,
        expected_pre_state: NormalizedPublicState,
        expected_post_state: NormalizedPublicState,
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
            expected_result: PublicResultEnvelope::expected(program, bindings),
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

fn validate_pre_state_bindings(
    bindings: &CapturedBindings,
    state: &NormalizedPublicState,
) -> Result<(), ObservationError> {
    if state.workspace != bindings.text(CaptureSlot::Workspace)
        || state.target != bindings.text(CaptureSlot::PrimaryTarget)
        || state.allocation_cursor != bindings.number(CaptureSlot::AllocationCursor)
        || state.lifecycle_revision != bindings.number(CaptureSlot::LifecycleRevision)
        || state.planning.accepted_snapshot != bindings.text(CaptureSlot::AcceptedSnapshot)
        || state.planning.candidate_snapshot.as_deref()
            != Some(bindings.text(CaptureSlot::CandidateSnapshot))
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
        || assignment.generation != bindings.number(CaptureSlot::ObservedGeneration)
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
}
