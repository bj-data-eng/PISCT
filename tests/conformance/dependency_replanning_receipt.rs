use std::collections::{BTreeMap, BTreeSet};

use super::{
    dependency_replanning_matrix::{DependencyEdge, ExpectedResult, TaskIdentity},
    dependency_replanning_program::{
        CaptureSlot, CapturedBindings, CleanupExpectation, ProgramId, ProgramToken,
        PublicOperation, ReadbackOwner, ValidatedPublicProgram,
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

impl PublicResultEnvelope {
    pub(super) fn expected(program: &ValidatedPublicProgram, bindings: &CapturedBindings) -> Self {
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
        Self {
            operation_names: operations
                .iter()
                .map(|operation| operation.tool().to_owned())
                .collect(),
            operations,
            target: bindings.text(CaptureSlot::PrimaryTarget).to_owned(),
            class,
        }
    }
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
    Reserved,
    Accepted,
    Invalidated,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NormalizedAssignmentState {
    pub(super) assignment: String,
    pub(super) generation: u64,
    pub(super) context_key: String,
    pub(super) context_digest: String,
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
    pub(super) accepted_snapshot: String,
    pub(super) candidate_snapshot: Option<String>,
    pub(super) basis_digest: String,
    pub(super) interrupted_stage: Option<NormalizedStage>,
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
    pub(super) dependencies: BTreeSet<DependencyEdge>,
    pub(super) eligible: Vec<TaskIdentity>,
    pub(super) assignments: BTreeMap<TaskIdentity, NormalizedAssignmentState>,
    pub(super) planning: NormalizedPlanningState,
    pub(super) reservations: BTreeSet<TaskIdentity>,
    pub(super) evidence_digests: BTreeMap<TaskIdentity, String>,
    pub(super) findings: Vec<NormalizedFindingState>,
    pub(super) git_evidence: NormalizedGitEvidenceState,
    pub(super) generated_operation: Option<NormalizedGitOperationState>,
    pub(super) publication: Option<NormalizedGitOperationState>,
}

impl NormalizedPublicState {
    pub(super) fn fixture(
        bindings: &CapturedBindings,
        tasks: [TaskIdentity; 4],
        dependencies: BTreeSet<DependencyEdge>,
        eligible: Vec<TaskIdentity>,
    ) -> Self {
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
            .collect::<BTreeMap<_, _>>();
        let assignment = NormalizedAssignmentState {
            assignment: bindings.text(CaptureSlot::Assignment).to_owned(),
            generation: bindings.number(CaptureSlot::ObservedGeneration),
            context_key: bindings.text(CaptureSlot::ContextKey).to_owned(),
            context_digest: bindings.text(CaptureSlot::ContextDigest).to_owned(),
            role: "worker".into(),
            action: "implement".into(),
            stage: NormalizedStage::Implementation,
            state: NormalizedActionState::Pending,
            dependencies: Vec::new(),
            reservation_owner: None,
            persisted_gate_digest: None,
        };
        Self {
            registered: true,
            workspace: bindings.text(CaptureSlot::Workspace).to_owned(),
            project_paths: vec!["P01".into()],
            target: bindings.text(CaptureSlot::PrimaryTarget).to_owned(),
            allocation_cursor: bindings.number(CaptureSlot::AllocationCursor),
            lifecycle_revision: bindings.number(CaptureSlot::LifecycleRevision),
            stage: NormalizedStage::Implementation,
            task_paths,
            dependencies,
            eligible,
            assignments: BTreeMap::from([(tasks[0], assignment)]),
            planning: NormalizedPlanningState {
                accepted_snapshot: bindings.text(CaptureSlot::AcceptedSnapshot).to_owned(),
                candidate_snapshot: Some(bindings.text(CaptureSlot::CandidateSnapshot).to_owned()),
                basis_digest: bindings.text(CaptureSlot::ContextDigest).to_owned(),
                interrupted_stage: None,
            },
            reservations: BTreeSet::new(),
            evidence_digests: BTreeMap::from([(
                tasks[0],
                bindings.text(CaptureSlot::ContextDigest).to_owned(),
            )]),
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
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NormalizedPublicReadback {
    pub(super) owner: ReadbackOwner,
    pub(super) state: NormalizedPublicState,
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
    pub(super) result: PublicResultEnvelope,
    pub(super) pre_readback: NormalizedPublicReadback,
    pub(super) post_readback: NormalizedPublicReadback,
    pub(super) cleanup: CleanupReport,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct AuthoritativeTestReceipt {
    execution_id: String,
    case_id: String,
    program_id: ProgramId,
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
    pub(super) fn commit(program: &ValidatedPublicProgram, evidence: ObservationEvidence) -> Self {
        Self {
            execution_id: evidence.execution_id,
            case_id: evidence.case_id,
            program_id: program.id().clone(),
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
