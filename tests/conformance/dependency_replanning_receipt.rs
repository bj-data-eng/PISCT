use std::collections::{BTreeMap, BTreeSet};

use super::{
    dependency_replanning_matrix::{DependencyEdge, TaskIdentity},
    dependency_replanning_program::{
        CleanupExpectation, ProgramId, ProgramToken, PublicOperation, ReadbackOwner,
        ReviewLifecycleState, TaskLifecycleState, ValidatedPublicProgram,
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PublicResultClass {
    Success,
    CoordinationRejected,
    StaleGeneration { expected: u64, observed: u64 },
    AuthorizationDenied,
    RetryableBackendFailure,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PublicResultEnvelope {
    pub(super) operations: Vec<PublicOperation>,
    pub(super) operation_names: Vec<String>,
    pub(super) target: String,
    pub(super) class: PublicResultClass,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CapturedTransportResult {
    pub(super) operation_names: Vec<String>,
    pub(super) target: String,
    pub(super) class: PublicResultClass,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NormalizedStage {
    Planning,
    Implementation,
    ImmediateReview,
    ReplanningReview,
    Interrupted,
    Complete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NormalizedActionState {
    Pending,
    CheckedOut,
    Completed,
    Accepted,
    Returned,
    Invalidated,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NormalizedAssignmentState {
    pub(super) assignment: Option<String>,
    pub(super) generation: u64,
    pub(super) context_key: String,
    pub(super) context_digest: Option<String>,
    pub(super) role: String,
    pub(super) action: String,
    pub(super) stage: NormalizedStage,
    pub(super) state: NormalizedActionState,
    pub(super) dependencies: Vec<String>,
    pub(super) reservation_owner: Option<String>,
    pub(super) persisted_gate_digest: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NormalizedPlanningState {
    pub(super) accepted_snapshot_id: Option<String>,
    pub(super) accepted_snapshot: String,
    pub(super) candidate_snapshot_id: Option<String>,
    pub(super) candidate_snapshot: Option<String>,
    pub(super) basis_digest: String,
    pub(super) interrupted_stage: Option<NormalizedStage>,
    pub(super) author_assignment: Option<NormalizedAssignmentState>,
    pub(super) review_assignment: Option<NormalizedAssignmentState>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NormalizedFindingState {
    pub(super) finding_id: String,
    pub(super) path: String,
    pub(super) kind: String,
    pub(super) severity: String,
    pub(super) summary: String,
    pub(super) disposition: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NormalizedGitEvidenceState {
    pub(super) repository_head: String,
    pub(super) status_digest: String,
    pub(super) commits: Vec<String>,
    pub(super) spans: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NormalizedGitOperationState {
    pub(super) kind: String,
    pub(super) state: String,
    pub(super) recovery: String,
    pub(super) prepared_digest: String,
    pub(super) expected_head: String,
    pub(super) resulting_commit: Option<String>,
    pub(super) snapshot_digest: String,
    pub(super) target: Option<String>,
    pub(super) failure: Option<String>,
    pub(super) attestation_state: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NormalizedPublicState {
    pub(super) registered: bool,
    pub(super) workspace: String,
    pub(super) project_paths: Vec<String>,
    pub(super) target: String,
    pub(super) allocation_cursor: u64,
    pub(super) lifecycle_revision: u64,
    pub(super) stage: NormalizedStage,
    pub(super) task_paths: BTreeMap<TaskIdentity, String>,
    pub(super) task_lifecycle: BTreeMap<TaskIdentity, TaskLifecycleState>,
    pub(super) immediate_review_lifecycle: BTreeMap<TaskIdentity, ReviewLifecycleState>,
    pub(super) dependencies: BTreeSet<DependencyEdge>,
    pub(super) eligible: Vec<TaskIdentity>,
    pub(super) assignments: BTreeMap<TaskIdentity, NormalizedAssignmentState>,
    pub(super) planning: NormalizedPlanningState,
    pub(super) reservations: BTreeSet<TaskIdentity>,
    pub(super) evidence_digests: BTreeMap<TaskIdentity, String>,
    pub(super) reconciliation: NormalizedReconciliationState,
    pub(super) findings: Vec<NormalizedFindingState>,
    pub(super) git_evidence: NormalizedGitEvidenceState,
    pub(super) generated_operation: Option<NormalizedGitOperationState>,
    pub(super) publication: Option<NormalizedGitOperationState>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NormalizedReconciliationState {
    pub(super) preserved: BTreeSet<TaskIdentity>,
    pub(super) invalidated: BTreeSet<TaskIdentity>,
    pub(super) released: BTreeSet<TaskIdentity>,
    pub(super) evidence_invalidated: BTreeSet<TaskIdentity>,
    pub(super) added: BTreeSet<TaskIdentity>,
    pub(super) removed: BTreeSet<TaskIdentity>,
    pub(super) reseeded: BTreeSet<TaskIdentity>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NormalizedPublicReadback {
    pub(super) owner: ReadbackOwner,
    pub(super) state: NormalizedPublicState,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CapturedAssignmentState {
    pub(super) assignment: Option<String>,
    pub(super) generation: u64,
    pub(super) context_key: String,
    pub(super) context_digest: Option<String>,
    pub(super) role: String,
    pub(super) action: String,
    pub(super) stage: String,
    pub(super) state: String,
    pub(super) dependencies: Vec<String>,
    pub(super) reservation_owner: Option<String>,
    pub(super) persisted_gate_digest: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CapturedPlanningState {
    pub(super) accepted_snapshot_id: Option<String>,
    pub(super) accepted_snapshot: String,
    pub(super) candidate_snapshot_id: Option<String>,
    pub(super) candidate_snapshot: Option<String>,
    pub(super) basis_digest: String,
    pub(super) interrupted_stage: Option<String>,
    pub(super) author_assignment: Option<CapturedAssignmentState>,
    pub(super) review_assignment: Option<CapturedAssignmentState>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CapturedPublicState {
    pub(super) registered: bool,
    pub(super) workspace: String,
    pub(super) project_paths: Vec<String>,
    pub(super) target: String,
    pub(super) allocation_cursor: u64,
    pub(super) lifecycle_revision: u64,
    pub(super) stage: String,
    pub(super) task_paths: BTreeMap<TaskIdentity, String>,
    pub(super) task_lifecycle: BTreeMap<TaskIdentity, String>,
    pub(super) immediate_review_lifecycle: BTreeMap<TaskIdentity, String>,
    pub(super) dependencies: BTreeSet<DependencyEdge>,
    pub(super) eligible: Vec<TaskIdentity>,
    pub(super) assignments: BTreeMap<TaskIdentity, CapturedAssignmentState>,
    pub(super) planning: CapturedPlanningState,
    pub(super) reservations: BTreeSet<TaskIdentity>,
    pub(super) evidence_digests: BTreeMap<TaskIdentity, String>,
    pub(super) reconciliation: CapturedReconciliationState,
    pub(super) findings: Vec<NormalizedFindingState>,
    pub(super) git_evidence: NormalizedGitEvidenceState,
    pub(super) generated_operation: Option<NormalizedGitOperationState>,
    pub(super) publication: Option<NormalizedGitOperationState>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CapturedReconciliationState {
    pub(super) preserved: BTreeSet<TaskIdentity>,
    pub(super) invalidated: BTreeSet<TaskIdentity>,
    pub(super) released: BTreeSet<TaskIdentity>,
    pub(super) evidence_invalidated: BTreeSet<TaskIdentity>,
    pub(super) added: BTreeSet<TaskIdentity>,
    pub(super) removed: BTreeSet<TaskIdentity>,
    pub(super) reseeded: BTreeSet<TaskIdentity>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CapturedPublicReadback {
    pub(super) client: String,
    pub(super) workspace: String,
    pub(super) target: String,
    pub(super) state: CapturedPublicState,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CleanupReport {
    pub(super) owner: String,
    pub(super) workspace: String,
    pub(super) spawned_processes: usize,
    pub(super) database_residue: usize,
}

impl CleanupReport {
    pub(super) fn expected(expectation: &CleanupExpectation) -> Self {
        Self {
            owner: expectation.owner.clone(),
            workspace: expectation.workspace.clone(),
            spawned_processes: expectation.expected_spawned_processes,
            database_residue: expectation.expected_database_residue,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ObservationEvidence {
    pub(super) execution_id: String,
    pub(super) case_id: String,
    pub(super) program_token: ProgramToken,
    pub(super) workspace: String,
    pub(super) client: String,
    pub(super) target: String,
    pub(super) result: CapturedTransportResult,
    pub(super) pre_readback: CapturedPublicReadback,
    pub(super) post_readback: CapturedPublicReadback,
    pub(super) cleanup: CleanupReport,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NormalizedObservationEvidence {
    pub(super) execution_id: String,
    pub(super) case_id: String,
    pub(super) program_token: ProgramToken,
    pub(super) workspace: String,
    pub(super) client: String,
    pub(super) target: String,
    pub(super) result: PublicResultEnvelope,
    pub(super) pre_readback: NormalizedPublicReadback,
    pub(super) post_readback: NormalizedPublicReadback,
    pub(super) cleanup: CleanupReport,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum CaptureNormalizationError {
    Operation(String),
    Stage(String),
    ActionState(String),
    TaskLifecycle(String),
    ReviewLifecycle(String),
}

impl ObservationEvidence {
    pub(super) fn normalize(
        self,
    ) -> Result<NormalizedObservationEvidence, CaptureNormalizationError> {
        let operations = self
            .result
            .operation_names
            .iter()
            .map(|name| {
                PublicOperation::from_tool(name)
                    .ok_or_else(|| CaptureNormalizationError::Operation(name.clone()))
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(NormalizedObservationEvidence {
            execution_id: self.execution_id,
            case_id: self.case_id,
            program_token: self.program_token,
            workspace: self.workspace,
            client: self.client,
            target: self.target,
            result: PublicResultEnvelope {
                operations,
                operation_names: self.result.operation_names,
                target: self.result.target,
                class: self.result.class,
            },
            pre_readback: self.pre_readback.normalize()?,
            post_readback: self.post_readback.normalize()?,
            cleanup: self.cleanup,
        })
    }
}

impl CapturedPublicReadback {
    pub(super) fn normalize(self) -> Result<NormalizedPublicReadback, CaptureNormalizationError> {
        let assignments = self
            .state
            .assignments
            .into_iter()
            .map(|(task, assignment)| {
                Ok((
                    task,
                    NormalizedAssignmentState {
                        assignment: assignment.assignment,
                        generation: assignment.generation,
                        context_key: assignment.context_key,
                        context_digest: assignment.context_digest,
                        role: assignment.role,
                        action: assignment.action,
                        stage: parse_stage(&assignment.stage)?,
                        state: parse_action_state(&assignment.state)?,
                        dependencies: assignment.dependencies,
                        reservation_owner: assignment.reservation_owner,
                        persisted_gate_digest: assignment.persisted_gate_digest,
                    },
                ))
            })
            .collect::<Result<BTreeMap<_, _>, CaptureNormalizationError>>()?;
        let task_lifecycle = self
            .state
            .task_lifecycle
            .into_iter()
            .map(|(task, state)| Ok((task, parse_task_lifecycle(&state)?)))
            .collect::<Result<BTreeMap<_, _>, CaptureNormalizationError>>()?;
        let immediate_review_lifecycle = self
            .state
            .immediate_review_lifecycle
            .into_iter()
            .map(|(task, state)| Ok((task, parse_review_lifecycle(&state)?)))
            .collect::<Result<BTreeMap<_, _>, CaptureNormalizationError>>()?;
        let normalize_assignment = |assignment: CapturedAssignmentState| {
            Ok(NormalizedAssignmentState {
                assignment: assignment.assignment,
                generation: assignment.generation,
                context_key: assignment.context_key,
                context_digest: assignment.context_digest,
                role: assignment.role,
                action: assignment.action,
                stage: parse_stage(&assignment.stage)?,
                state: parse_action_state(&assignment.state)?,
                dependencies: assignment.dependencies,
                reservation_owner: assignment.reservation_owner,
                persisted_gate_digest: assignment.persisted_gate_digest,
            })
        };
        let author_assignment = self
            .state
            .planning
            .author_assignment
            .map(&normalize_assignment)
            .transpose()?;
        let review_assignment = self
            .state
            .planning
            .review_assignment
            .map(normalize_assignment)
            .transpose()?;
        Ok(NormalizedPublicReadback {
            owner: ReadbackOwner {
                client: self.client,
                workspace: self.workspace,
                target: self.target,
            },
            state: NormalizedPublicState {
                registered: self.state.registered,
                workspace: self.state.workspace,
                project_paths: self.state.project_paths,
                target: self.state.target,
                allocation_cursor: self.state.allocation_cursor,
                lifecycle_revision: self.state.lifecycle_revision,
                stage: parse_stage(&self.state.stage)?,
                task_paths: self.state.task_paths,
                task_lifecycle,
                immediate_review_lifecycle,
                dependencies: self.state.dependencies,
                eligible: self.state.eligible,
                assignments,
                planning: NormalizedPlanningState {
                    accepted_snapshot_id: self.state.planning.accepted_snapshot_id,
                    accepted_snapshot: self.state.planning.accepted_snapshot,
                    candidate_snapshot_id: self.state.planning.candidate_snapshot_id,
                    candidate_snapshot: self.state.planning.candidate_snapshot,
                    basis_digest: self.state.planning.basis_digest,
                    interrupted_stage: self
                        .state
                        .planning
                        .interrupted_stage
                        .as_deref()
                        .map(parse_stage)
                        .transpose()?,
                    author_assignment,
                    review_assignment,
                },
                reservations: self.state.reservations,
                evidence_digests: self.state.evidence_digests,
                reconciliation: NormalizedReconciliationState {
                    preserved: self.state.reconciliation.preserved,
                    invalidated: self.state.reconciliation.invalidated,
                    released: self.state.reconciliation.released,
                    evidence_invalidated: self.state.reconciliation.evidence_invalidated,
                    added: self.state.reconciliation.added,
                    removed: self.state.reconciliation.removed,
                    reseeded: self.state.reconciliation.reseeded,
                },
                findings: self.state.findings,
                git_evidence: self.state.git_evidence,
                generated_operation: self.state.generated_operation,
                publication: self.state.publication,
            },
        })
    }
}

fn parse_stage(stage: &str) -> Result<NormalizedStage, CaptureNormalizationError> {
    match stage {
        "planning" => Ok(NormalizedStage::Planning),
        "implementation" => Ok(NormalizedStage::Implementation),
        "immediate_review" => Ok(NormalizedStage::ImmediateReview),
        "replanning_review" => Ok(NormalizedStage::ReplanningReview),
        "interrupted" => Ok(NormalizedStage::Interrupted),
        "complete" => Ok(NormalizedStage::Complete),
        _ => Err(CaptureNormalizationError::Stage(stage.to_owned())),
    }
}

fn parse_action_state(state: &str) -> Result<NormalizedActionState, CaptureNormalizationError> {
    match state {
        "pending" => Ok(NormalizedActionState::Pending),
        "checked_out" => Ok(NormalizedActionState::CheckedOut),
        "completed" => Ok(NormalizedActionState::Completed),
        "accepted" => Ok(NormalizedActionState::Accepted),
        "invalidated" => Ok(NormalizedActionState::Invalidated),
        "returned" => Ok(NormalizedActionState::Returned),
        _ => Err(CaptureNormalizationError::ActionState(state.to_owned())),
    }
}

fn parse_task_lifecycle(state: &str) -> Result<TaskLifecycleState, CaptureNormalizationError> {
    match state {
        "pending" => Ok(TaskLifecycleState::Pending),
        "checked_out" => Ok(TaskLifecycleState::CheckedOut),
        "completed" => Ok(TaskLifecycleState::Completed),
        "accepted" => Ok(TaskLifecycleState::Accepted),
        "returned" => Ok(TaskLifecycleState::Returned),
        "invalidated" => Ok(TaskLifecycleState::Invalidated),
        _ => Err(CaptureNormalizationError::TaskLifecycle(state.to_owned())),
    }
}

fn parse_review_lifecycle(state: &str) -> Result<ReviewLifecycleState, CaptureNormalizationError> {
    match state {
        "not_started" => Ok(ReviewLifecycleState::NotStarted),
        "pending" => Ok(ReviewLifecycleState::Pending),
        "checked_out" => Ok(ReviewLifecycleState::CheckedOut),
        "completed" => Ok(ReviewLifecycleState::Completed),
        "accepted" => Ok(ReviewLifecycleState::Accepted),
        "invalidated" => Ok(ReviewLifecycleState::Invalidated),
        _ => Err(CaptureNormalizationError::ReviewLifecycle(state.to_owned())),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct AuthoritativeTestReceipt {
    execution_id: String,
    case_id: String,
    program_id: ProgramId,
    program_token: ProgramToken,
    workspace: String,
    client: String,
    target: String,
    result: PublicResultEnvelope,
    pre_readback: NormalizedPublicReadback,
    post_readback: NormalizedPublicReadback,
    required_readback: String,
    cleanup: CleanupReport,
}

impl AuthoritativeTestReceipt {
    pub(super) fn commit(
        program: &ValidatedPublicProgram,
        evidence: NormalizedObservationEvidence,
    ) -> Self {
        Self {
            execution_id: evidence.execution_id,
            case_id: evidence.case_id,
            program_id: program.id().clone(),
            program_token: evidence.program_token,
            workspace: evidence.workspace,
            client: evidence.client,
            target: evidence.target,
            result: evidence.result,
            pre_readback: evidence.pre_readback,
            post_readback: evidence.post_readback,
            required_readback: program.required_readback().to_owned(),
            cleanup: evidence.cleanup,
        }
    }

    pub(super) fn execution_id(&self) -> &str {
        &self.execution_id
    }

    pub(super) fn case_id(&self) -> &str {
        &self.case_id
    }

    pub(super) fn program_id(&self) -> &ProgramId {
        &self.program_id
    }

    pub(super) const fn program_token(&self) -> &ProgramToken {
        &self.program_token
    }

    pub(super) fn workspace(&self) -> &str {
        &self.workspace
    }

    pub(super) fn client(&self) -> &str {
        &self.client
    }

    pub(super) fn target(&self) -> &str {
        &self.target
    }

    pub(super) const fn result(&self) -> &PublicResultEnvelope {
        &self.result
    }

    pub(super) const fn pre_readback(&self) -> &NormalizedPublicReadback {
        &self.pre_readback
    }

    pub(super) const fn post_readback(&self) -> &NormalizedPublicReadback {
        &self.post_readback
    }

    pub(super) fn required_readback(&self) -> &str {
        &self.required_readback
    }

    pub(super) const fn cleanup(&self) -> &CleanupReport {
        &self.cleanup
    }
}
