use std::collections::{BTreeMap, BTreeSet};

use super::{
    dependency_replanning_matrix::{DependencyEdge, TaskIdentity},
    dependency_replanning_program::{
        CleanupExpectation, FixtureDefinitionIdentity, ProgramId, ProgramToken, PublicOperation,
        ReadbackOwner, ReviewLifecycleState, TaskLifecycleState, ValidatedPublicProgram,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum FixtureReadbackPhase {
    Pre,
    Post,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum FixtureAssignmentOwner {
    Task(TaskIdentity),
    PlanningAuthor,
    PlanningReview,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum FixtureAssignmentField {
    Assignment,
    ContextKey,
    ContextDigest,
    ReservationOwner,
    PersistedGateDigest,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum FixtureVolatileSlot {
    ResultTarget,
    CleanupOwner,
    CleanupWorkspace,
    OwnerClient(FixtureReadbackPhase),
    OwnerWorkspace(FixtureReadbackPhase),
    OwnerTarget(FixtureReadbackPhase),
    StateWorkspace(FixtureReadbackPhase),
    StateTarget(FixtureReadbackPhase),
    GitRepositoryHead(FixtureReadbackPhase),
    GitStatusDigest(FixtureReadbackPhase),
    GitCommit(FixtureReadbackPhase, usize),
    GitSpan(FixtureReadbackPhase, usize),
    AcceptedSnapshotId(FixtureReadbackPhase),
    CandidateSnapshotId(FixtureReadbackPhase),
    Assignment(
        FixtureReadbackPhase,
        FixtureAssignmentOwner,
        FixtureAssignmentField,
    ),
    EvidenceDigest(FixtureReadbackPhase, TaskIdentity),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FixtureIdentity {
    program_id: ProgramId,
    fixture_definition: FixtureDefinitionIdentity,
    workspace: String,
    initial_repository_head: String,
    initial_status_digest: String,
}

impl FixtureIdentity {
    fn capture(
        program_token: &ProgramToken,
        pre_readback: &NormalizedPublicReadback,
    ) -> Result<Self, FixtureProvenanceError> {
        let identity = Self {
            program_id: program_token.id().clone(),
            fixture_definition: program_token.fixture_definition().clone(),
            workspace: pre_readback.owner.workspace.clone(),
            initial_repository_head: pre_readback.state.git_evidence.repository_head.clone(),
            initial_status_digest: pre_readback.state.git_evidence.status_digest.clone(),
        };
        if identity.workspace.is_empty()
            || identity.initial_repository_head.is_empty()
            || identity.initial_status_digest.is_empty()
        {
            return Err(FixtureProvenanceError::MissingIdentityAnchor);
        }
        Ok(identity)
    }

    pub(super) const fn program_id(&self) -> &ProgramId {
        &self.program_id
    }

    pub(super) const fn fixture_definition(&self) -> &FixtureDefinitionIdentity {
        &self.fixture_definition
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FixtureRuntimeProvenance {
    fixture_identity: FixtureIdentity,
    program_token: ProgramToken,
    admitted_values: BTreeMap<FixtureVolatileSlot, String>,
    integrity_seal: String,
}

impl FixtureRuntimeProvenance {
    pub(super) fn capture_independently(
        program_token: &ProgramToken,
        expected_result: &PublicResultEnvelope,
        expected_pre_readback: &NormalizedPublicReadback,
        expected_post_readback: &NormalizedPublicReadback,
        expected_cleanup: &CleanupReport,
    ) -> Result<Self, FixtureProvenanceError> {
        let mut provenance = Self {
            fixture_identity: FixtureIdentity::capture(program_token, expected_pre_readback)?,
            program_token: program_token.clone(),
            admitted_values: BTreeMap::new(),
            integrity_seal: String::new(),
        };
        provenance.admit(FixtureVolatileSlot::ResultTarget, &expected_result.target)?;
        provenance.admit(FixtureVolatileSlot::CleanupOwner, &expected_cleanup.owner)?;
        provenance.admit(
            FixtureVolatileSlot::CleanupWorkspace,
            &expected_cleanup.workspace,
        )?;
        provenance.admit_readback(FixtureReadbackPhase::Pre, expected_pre_readback)?;
        provenance.admit_readback(FixtureReadbackPhase::Post, expected_post_readback)?;
        provenance.integrity_seal = provenance.recomputed_integrity_seal();
        provenance.validate_integrity()?;
        Ok(provenance)
    }

    fn admit_readback(
        &mut self,
        phase: FixtureReadbackPhase,
        readback: &NormalizedPublicReadback,
    ) -> Result<(), FixtureProvenanceError> {
        self.admit(
            FixtureVolatileSlot::OwnerClient(phase),
            &readback.owner.client,
        )?;
        self.admit(
            FixtureVolatileSlot::OwnerWorkspace(phase),
            &readback.owner.workspace,
        )?;
        self.admit(
            FixtureVolatileSlot::OwnerTarget(phase),
            &readback.owner.target,
        )?;
        self.admit(
            FixtureVolatileSlot::StateWorkspace(phase),
            &readback.state.workspace,
        )?;
        self.admit(
            FixtureVolatileSlot::StateTarget(phase),
            &readback.state.target,
        )?;
        self.admit(
            FixtureVolatileSlot::GitRepositoryHead(phase),
            &readback.state.git_evidence.repository_head,
        )?;
        self.admit(
            FixtureVolatileSlot::GitStatusDigest(phase),
            &readback.state.git_evidence.status_digest,
        )?;
        for (index, commit) in readback.state.git_evidence.commits.iter().enumerate() {
            self.admit(FixtureVolatileSlot::GitCommit(phase, index), commit)?;
        }
        for (index, span) in readback.state.git_evidence.spans.iter().enumerate() {
            self.admit(FixtureVolatileSlot::GitSpan(phase, index), span)?;
        }
        if let Some(snapshot_id) = &readback.state.planning.accepted_snapshot_id {
            self.admit(FixtureVolatileSlot::AcceptedSnapshotId(phase), snapshot_id)?;
        }
        if let Some(snapshot_id) = &readback.state.planning.candidate_snapshot_id {
            self.admit(FixtureVolatileSlot::CandidateSnapshotId(phase), snapshot_id)?;
        }
        for (task, assignment) in &readback.state.assignments {
            self.admit_assignment(phase, FixtureAssignmentOwner::Task(*task), assignment)?;
        }
        if let Some(assignment) = &readback.state.planning.author_assignment {
            self.admit_assignment(phase, FixtureAssignmentOwner::PlanningAuthor, assignment)?;
        }
        if let Some(assignment) = &readback.state.planning.review_assignment {
            self.admit_assignment(phase, FixtureAssignmentOwner::PlanningReview, assignment)?;
        }
        for (task, digest) in &readback.state.evidence_digests {
            self.admit(FixtureVolatileSlot::EvidenceDigest(phase, *task), digest)?;
        }
        Ok(())
    }

    fn admit_assignment(
        &mut self,
        phase: FixtureReadbackPhase,
        owner: FixtureAssignmentOwner,
        assignment: &NormalizedAssignmentState,
    ) -> Result<(), FixtureProvenanceError> {
        if let Some(value) = &assignment.assignment {
            self.admit(
                FixtureVolatileSlot::Assignment(phase, owner, FixtureAssignmentField::Assignment),
                value,
            )?;
        }
        self.admit(
            FixtureVolatileSlot::Assignment(phase, owner, FixtureAssignmentField::ContextKey),
            &assignment.context_key,
        )?;
        if let Some(value) = &assignment.context_digest {
            self.admit(
                FixtureVolatileSlot::Assignment(
                    phase,
                    owner,
                    FixtureAssignmentField::ContextDigest,
                ),
                value,
            )?;
        }
        if let Some(value) = &assignment.reservation_owner {
            self.admit(
                FixtureVolatileSlot::Assignment(
                    phase,
                    owner,
                    FixtureAssignmentField::ReservationOwner,
                ),
                value,
            )?;
        }
        if let Some(value) = &assignment.persisted_gate_digest {
            self.admit(
                FixtureVolatileSlot::Assignment(
                    phase,
                    owner,
                    FixtureAssignmentField::PersistedGateDigest,
                ),
                value,
            )?;
        }
        Ok(())
    }

    fn admit(
        &mut self,
        slot: FixtureVolatileSlot,
        value: &str,
    ) -> Result<(), FixtureProvenanceError> {
        if value.is_empty() {
            return Err(FixtureProvenanceError::MissingFact);
        }
        let previous = self.admitted_values.insert(slot, value.to_owned());
        if previous.is_some() {
            return Err(FixtureProvenanceError::DuplicateFact);
        }
        Ok(())
    }

    pub(super) fn proves(&self, slot: &FixtureVolatileSlot, value: &str) -> bool {
        self.admitted_values
            .get(slot)
            .is_some_and(|admitted| admitted == value)
    }

    pub(super) const fn fixture_identity(&self) -> &FixtureIdentity {
        &self.fixture_identity
    }

    fn validate_for_receipt(
        &self,
        program: &ValidatedPublicProgram,
        evidence: &NormalizedObservationEvidence,
    ) -> Result<(), FixtureProvenanceError> {
        self.validate_integrity()?;
        let program_token = program.token();
        if self.program_token != program_token
            || evidence.program_token != program_token
            || self.fixture_identity.program_id() != program.id()
            || self.fixture_identity.fixture_definition() != program_token.fixture_definition()
        {
            return Err(FixtureProvenanceError::ProgramIdentityMismatch);
        }
        if self.fixture_identity.workspace != evidence.workspace
            || self
                .admitted_values
                .get(&FixtureVolatileSlot::OwnerWorkspace(
                    FixtureReadbackPhase::Pre,
                ))
                != Some(&self.fixture_identity.workspace)
            || self
                .admitted_values
                .get(&FixtureVolatileSlot::GitRepositoryHead(
                    FixtureReadbackPhase::Pre,
                ))
                != Some(&self.fixture_identity.initial_repository_head)
            || self
                .admitted_values
                .get(&FixtureVolatileSlot::GitStatusDigest(
                    FixtureReadbackPhase::Pre,
                ))
                != Some(&self.fixture_identity.initial_status_digest)
        {
            return Err(FixtureProvenanceError::RuntimeIdentityMismatch);
        }
        Ok(())
    }

    fn validate_integrity(&self) -> Result<(), FixtureProvenanceError> {
        if self.admitted_values.is_empty()
            || self.integrity_seal != self.recomputed_integrity_seal()
        {
            return Err(FixtureProvenanceError::IntegrityMismatch);
        }
        Ok(())
    }

    fn recomputed_integrity_seal(&self) -> String {
        let mut material = format!(
            "program={:?}\ndefinition={:?}\nworkspace={:?}\nhead={:?}\nstatus={:?}\n",
            self.fixture_identity.program_id,
            self.fixture_identity.fixture_definition,
            self.fixture_identity.workspace,
            self.fixture_identity.initial_repository_head,
            self.fixture_identity.initial_status_digest,
        );
        for (slot, value) in &self.admitted_values {
            material.push_str(&format!("{slot:?}={value:?}\n"));
        }
        format!(
            "sha256:{}",
            super::test_digest::digest_hex(material.as_bytes())
        )
    }

    #[cfg(test)]
    fn remove_fact_for_test(&mut self) {
        if let Some(slot) = self.admitted_values.keys().next().cloned() {
            self.admitted_values.remove(&slot);
        }
    }

    #[cfg(test)]
    fn tamper_fact_for_test(&mut self) {
        if let Some(value) = self.admitted_values.values_mut().next() {
            value.push_str("-tampered");
        }
    }

    #[cfg(test)]
    fn make_stale_for_test(&mut self) {
        self.fixture_identity.workspace.push_str("-stale");
        self.integrity_seal = self.recomputed_integrity_seal();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FixtureProvenanceError {
    MissingIdentityAnchor,
    MissingFact,
    DuplicateFact,
    IntegrityMismatch,
    ProgramIdentityMismatch,
    RuntimeIdentityMismatch,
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
    fixture_provenance: FixtureRuntimeProvenance,
}

impl AuthoritativeTestReceipt {
    pub(super) fn commit(
        program: &ValidatedPublicProgram,
        evidence: NormalizedObservationEvidence,
        fixture_provenance: FixtureRuntimeProvenance,
    ) -> Result<Self, FixtureProvenanceError> {
        fixture_provenance.validate_for_receipt(program, &evidence)?;
        Ok(Self {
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
            fixture_provenance,
        })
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

    pub(super) const fn fixture_provenance(&self) -> &FixtureRuntimeProvenance {
        &self.fixture_provenance
    }

    #[cfg(test)]
    pub(super) fn reconstruct_with_pre_readback_repository_head_before_receipt_for_test(
        &self,
        program: &ValidatedPublicProgram,
        repository_head: &str,
    ) -> Result<Self, FixtureProvenanceError> {
        let mut evidence = self.observation_evidence();
        evidence.pre_readback.state.git_evidence.repository_head = repository_head.to_owned();
        Self::commit(program, evidence, self.fixture_provenance.clone())
    }

    #[cfg(test)]
    pub(super) fn reconstruct_with_pre_readback_status_digest_before_receipt_for_test(
        &self,
        program: &ValidatedPublicProgram,
        status_digest: &str,
    ) -> Result<Self, FixtureProvenanceError> {
        let mut evidence = self.observation_evidence();
        evidence.pre_readback.state.git_evidence.status_digest = status_digest.to_owned();
        Self::commit(program, evidence, self.fixture_provenance.clone())
    }

    #[cfg(test)]
    pub(super) fn fixture_provenance_mismatch_probes_fail_for_test(
        &self,
        program: &ValidatedPublicProgram,
        other_program: &ValidatedPublicProgram,
    ) -> bool {
        let evidence = self.observation_evidence();
        let mut missing = self.fixture_provenance.clone();
        missing.remove_fact_for_test();
        let mut tampered = self.fixture_provenance.clone();
        tampered.tamper_fact_for_test();
        let mut stale = self.fixture_provenance.clone();
        stale.make_stale_for_test();
        Self::commit(program, evidence.clone(), missing).is_err()
            && Self::commit(program, evidence.clone(), tampered).is_err()
            && Self::commit(program, evidence.clone(), stale).is_err()
            && Self::commit(other_program, evidence, self.fixture_provenance.clone()).is_err()
    }

    #[cfg(test)]
    fn observation_evidence(&self) -> NormalizedObservationEvidence {
        NormalizedObservationEvidence {
            execution_id: self.execution_id.clone(),
            case_id: self.case_id.clone(),
            program_token: self.program_token.clone(),
            workspace: self.workspace.clone(),
            client: self.client.clone(),
            target: self.target.clone(),
            result: self.result.clone(),
            pre_readback: self.pre_readback.clone(),
            post_readback: self.post_readback.clone(),
            cleanup: self.cleanup.clone(),
        }
    }
}
