use super::{
    dependency_replanning_matrix::{
        CaseId, ExpectedResult, MatrixCase, OracleDependencyGraph, PreparedOracleExpectation,
        ProjectIdentity, TaskIdentity,
    },
    dependency_replanning_program::{
        AssignmentReference, BasisState, CaptureSlot, CapturedBindings, ContextReference,
        DescriptorActionState, DescriptorStage, ExpectedTransition, GenerationReference,
        LifecycleDescriptor, ProgramToken, ReviewLifecycleState, TaskLifecycleState, TaskReference,
        ValidatedPublicProgram,
    },
    dependency_replanning_receipt::{
        AuthoritativeTestReceipt, CaptureNormalizationError, CapturedPublicReadback, CleanupReport,
        FixtureProvenanceError, FixtureRuntimeProvenance, NormalizedActionState,
        NormalizedAssignmentState, NormalizedGitEvidenceState, NormalizedPlanningState,
        NormalizedPublicReadback, NormalizedPublicState, NormalizedReconciliationState,
        NormalizedStage, ObservationEvidence, PublicResultClass, PublicResultEnvelope,
    },
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex},
};

#[derive(Debug, Clone)]
pub(super) struct PreparedObservationExpectation {
    case_id: CaseId,
    expected_result: ExpectedResult,
    expected_edges: BTreeSet<super::dependency_replanning_matrix::DependencyEdge>,
    expected_eligible: Vec<TaskIdentity>,
}

impl PreparedObservationExpectation {
    pub(super) fn from_batch(expectation: PreparedOracleExpectation) -> Self {
        Self {
            case_id: expectation.case_id(),
            expected_result: expectation.expected_result(),
            expected_edges: expectation.expected_edges().clone(),
            expected_eligible: expectation.expected_eligible().to_vec(),
        }
    }

    pub(super) fn external_no_effect(
        case: &MatrixCase,
        oracle: &OracleDependencyGraph,
    ) -> Result<Self, ObservationError> {
        if case.expected_result() == ExpectedResult::Success {
            return Err(ObservationError::ResultMismatch);
        }
        Ok(Self {
            case_id: case.id(),
            expected_result: case.expected_result(),
            expected_edges: oracle.edges().clone(),
            expected_eligible: oracle.eligible_tasks(),
        })
    }

    pub(super) fn current(case: &MatrixCase, oracle: &OracleDependencyGraph) -> Self {
        Self {
            case_id: case.id(),
            expected_result: case.expected_result(),
            expected_edges: oracle.edges().clone(),
            expected_eligible: oracle.eligible_tasks(),
        }
    }

    const fn case_id(&self) -> CaseId {
        self.case_id
    }

    const fn expected_result(&self) -> ExpectedResult {
        self.expected_result
    }

    pub(super) fn expected_edges(
        &self,
    ) -> &BTreeSet<super::dependency_replanning_matrix::DependencyEdge> {
        &self.expected_edges
    }

    pub(super) fn expected_eligible(&self) -> &[TaskIdentity] {
        &self.expected_eligible
    }
}

#[derive(Debug, Clone)]
struct PendingObservation {
    program: ValidatedPublicProgram,
    token: ProgramToken,
    expected_workspace: Option<String>,
    expected_client: String,
    expected_target: String,
    expected_result: Option<PublicResultEnvelope>,
    expected_pre_readback: ExpectedPreReadback,
    expected_post_readback: ExpectedPostReadback,
    expected_cleanup: Option<CleanupReport>,
    fixture_provenance: Option<FixtureRuntimeProvenance>,
    oracle: PreparedObservationExpectation,
}

impl PendingObservation {
    fn capture_fixture_provenance(&mut self) -> Result<(), ObservationError> {
        if self.fixture_provenance.is_some() {
            return Err(ObservationError::RelationRebound);
        }
        let pre_readback = match &self.expected_pre_readback {
            ExpectedPreReadback::Exact(expected)
            | ExpectedPreReadback::DeferredExact {
                materialized: Some(expected),
            }
            | ExpectedPreReadback::Relational {
                materialized: Some(expected),
                ..
            } => expected.as_ref(),
            ExpectedPreReadback::DeferredExact { materialized: None }
            | ExpectedPreReadback::Relational {
                materialized: None, ..
            } => return Err(ObservationError::UnboundRelation),
        };
        let post_readback = match &self.expected_post_readback {
            ExpectedPostReadback::Exact(expected)
            | ExpectedPostReadback::DeferredExact {
                materialized: Some(expected),
            }
            | ExpectedPostReadback::Relational {
                materialized: Some(expected),
                ..
            }
            | ExpectedPostReadback::DeferredRelational {
                materialized: Some(expected),
                ..
            } => expected.as_ref(),
            ExpectedPostReadback::DeferredExact { materialized: None }
            | ExpectedPostReadback::Relational {
                materialized: None, ..
            }
            | ExpectedPostReadback::DeferredRelational {
                materialized: None, ..
            } => return Err(ObservationError::UnboundRelation),
        };
        self.fixture_provenance = Some(
            FixtureRuntimeProvenance::capture_independently(
                &self.token,
                self.expected_result
                    .as_ref()
                    .ok_or(ObservationError::UnboundRelation)?,
                pre_readback,
                post_readback,
                self.expected_cleanup
                    .as_ref()
                    .ok_or(ObservationError::UnboundRelation)?,
            )
            .map_err(ObservationError::FixtureProvenance)?,
        );
        Ok(())
    }
}

#[derive(Debug, Clone)]
enum ExpectedPreReadback {
    Exact(Box<NormalizedPublicReadback>),
    DeferredExact {
        materialized: Option<Box<NormalizedPublicReadback>>,
    },
    Relational {
        deterministic_schema: Box<NormalizedPublicReadback>,
        materialized: Option<Box<NormalizedPublicReadback>>,
    },
}

#[derive(Debug, Clone)]
enum ExpectedPostReadback {
    Exact(Box<NormalizedPublicReadback>),
    DeferredExact {
        materialized: Option<Box<NormalizedPublicReadback>>,
    },
    Relational {
        deterministic_schema: Box<NormalizedPublicReadback>,
        required_relations: BTreeSet<ObservationRelation>,
        materialized: Option<Box<NormalizedPublicReadback>>,
    },
    DeferredRelational {
        deterministic_schema: Option<Box<NormalizedPublicReadback>>,
        required_relations: Option<BTreeSet<ObservationRelation>>,
        materialized: Option<Box<NormalizedPublicReadback>>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum ObservationRelation {
    Workspace,
    AcceptedSnapshotId,
    AcceptedSnapshotDigest,
    GitHead,
    GitStatus,
    AssignmentPath(TaskIdentity),
    AssignmentContext(TaskIdentity),
    ReservationRoot(TaskIdentity),
    GateBundle(TaskIdentity),
    GitCommit(TaskIdentity),
}

pub(super) struct RelationalObservationPreparation {
    pub(super) deterministic_pre_schema: CapturedPublicReadback,
    pub(super) deterministic_post_schema: CapturedPublicReadback,
    pub(super) required_relations: BTreeSet<ObservationRelation>,
}

#[derive(Debug, Clone)]
enum ClosureState {
    Vacant,
    Pending(Box<PendingObservation>),
    Committed(Box<AuthoritativeTestReceipt>),
    ConsumedForTransportTest,
}

#[derive(Debug)]
pub(super) struct PreparedObservationClosure {
    state: ClosureState,
    phase_gate: ObservationPhaseGate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ObservationClosurePhase {
    Vacant,
    Pending,
    Committed,
    Consumed,
}

#[derive(Debug, Clone)]
pub(super) struct ObservationPhaseGate {
    phase: Arc<Mutex<ObservationClosurePhase>>,
    #[cfg(test)]
    test_hook: Arc<Mutex<Option<ObservationGateTestHook>>>,
}

#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ObservationGateTestPoint {
    TransitionStateUpdated,
    AdmissionGranted,
}

#[cfg(test)]
#[derive(Clone)]
struct ObservationGateTestHook(Arc<dyn Fn(ObservationGateTestPoint) + Send + Sync + 'static>);

#[cfg(test)]
impl std::fmt::Debug for ObservationGateTestHook {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("ObservationGateTestHook(..)")
    }
}

impl ObservationPhaseGate {
    pub(super) fn phase(&self) -> ObservationClosurePhase {
        self.phase
            .lock()
            .map(|phase| *phase)
            .unwrap_or(ObservationClosurePhase::Consumed)
    }

    pub(super) fn with_pending_admission<T>(
        &self,
        admitted: impl FnOnce() -> T,
    ) -> Result<T, ObservationAdmissionError> {
        let phase = self
            .phase
            .lock()
            .map_err(|_| ObservationAdmissionError::Poisoned)?;
        if *phase != ObservationClosurePhase::Pending {
            return Err(ObservationAdmissionError::NotPending(*phase));
        }
        #[cfg(test)]
        self.notify_test_hook(ObservationGateTestPoint::AdmissionGranted);
        Ok(admitted())
    }

    #[cfg(test)]
    pub(super) fn install_test_hook(
        &self,
        hook: impl Fn(ObservationGateTestPoint) + Send + Sync + 'static,
    ) {
        *self.test_hook.lock().expect("observation test hook lock") =
            Some(ObservationGateTestHook(Arc::new(hook)));
    }

    #[cfg(test)]
    pub(super) fn notify_test_hook(&self, point: ObservationGateTestPoint) {
        let hook = self
            .test_hook
            .lock()
            .expect("observation test hook lock")
            .clone();
        if let Some(hook) = hook {
            (hook.0)(point);
        }
    }
}

impl PreparedObservationClosure {
    pub(super) fn new() -> Self {
        Self {
            state: ClosureState::Vacant,
            phase_gate: ObservationPhaseGate {
                phase: Arc::new(Mutex::new(ObservationClosurePhase::Vacant)),
                #[cfg(test)]
                test_hook: Arc::new(Mutex::new(None)),
            },
        }
    }

    pub(super) fn phase(&self) -> ObservationClosurePhase {
        self.phase_gate.phase()
    }

    pub(super) fn phase_gate(&self) -> ObservationPhaseGate {
        self.phase_gate.clone()
    }

    pub(super) fn consume_for_transport_test(&mut self) -> Result<(), ObservationError> {
        match self.state {
            ClosureState::Pending(_) => {
                let mut phase = self
                    .phase_gate
                    .phase
                    .lock()
                    .map_err(|_| ObservationError::GatePoisoned)?;
                self.state = ClosureState::ConsumedForTransportTest;
                #[cfg(test)]
                self.phase_gate
                    .notify_test_hook(ObservationGateTestPoint::TransitionStateUpdated);
                *phase = ObservationClosurePhase::Consumed;
                Ok(())
            }
            ClosureState::Vacant => Err(ObservationError::NotPrepared),
            ClosureState::Committed(_) | ClosureState::ConsumedForTransportTest => {
                Err(ObservationError::IntentConsumed)
            }
        }
    }

    pub(super) fn prepare(
        &mut self,
        program: &ValidatedPublicProgram,
        oracle_pre_state: &OracleDependencyGraph,
        oracle: PreparedObservationExpectation,
        bindings: &CapturedBindings,
    ) -> Result<(), ObservationError> {
        match self.state {
            ClosureState::Pending(_) => return Err(ObservationError::AlreadyPrepared),
            ClosureState::Committed(_) | ClosureState::ConsumedForTransportTest => {
                return Err(ObservationError::IntentConsumed);
            }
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
            Some(&program.descriptor().transition),
            None,
            false,
            oracle_pre_state.edges().clone(),
            oracle_pre_state.eligible_tasks(),
        );
        let expected_post_state = expected_state(
            bindings,
            &program.descriptor().transition.post,
            Some(&program.descriptor().transition),
            Some(&program.descriptor().precondition.lifecycle),
            true,
            oracle.expected_edges().clone(),
            oracle.expected_eligible().to_vec(),
        );
        validate_pre_state_bindings(bindings, &expected_pre_state)?;
        validate_stable_post_bindings(bindings, &expected_post_state)?;
        let expected_eligible_from_oracle = oracle
            .expected_eligible()
            .iter()
            .copied()
            .filter(|task| expected_post_state.task_paths.contains_key(task))
            .collect::<Vec<_>>();
        if expected_post_state.dependencies != *oracle.expected_edges()
            || expected_post_state.eligible != expected_eligible_from_oracle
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
        let mut pending = PendingObservation {
            program: program.clone(),
            token: program.token(),
            expected_workspace: Some(bindings.text(CaptureSlot::Workspace).to_owned()),
            expected_client: bindings.text(CaptureSlot::PrimaryClient).to_owned(),
            expected_target: bindings.text(CaptureSlot::PrimaryTarget).to_owned(),
            expected_result: Some(expected_result(program, bindings)),
            expected_pre_readback: ExpectedPreReadback::Exact(Box::new(expected_pre_readback)),
            expected_post_readback: ExpectedPostReadback::Exact(Box::new(expected_post_readback)),
            expected_cleanup: Some(expected_cleanup),
            fixture_provenance: None,
            oracle,
        };
        pending.capture_fixture_provenance()?;
        let mut phase = self
            .phase_gate
            .phase
            .lock()
            .map_err(|_| ObservationError::GatePoisoned)?;
        self.state = ClosureState::Pending(Box::new(pending));
        #[cfg(test)]
        self.phase_gate
            .notify_test_hook(ObservationGateTestPoint::TransitionStateUpdated);
        *phase = ObservationClosurePhase::Pending;
        Ok(())
    }

    pub(super) fn prepare_relational_schematic(
        &mut self,
        program: &ValidatedPublicProgram,
        oracle_pre_state: &OracleDependencyGraph,
        oracle: PreparedObservationExpectation,
        schematic_bindings: &CapturedBindings,
        preparation: RelationalObservationPreparation,
    ) -> Result<(), ObservationError> {
        let RelationalObservationPreparation {
            deterministic_pre_schema,
            deterministic_post_schema,
            required_relations,
        } = preparation;
        match self.state {
            ClosureState::Pending(_) => return Err(ObservationError::AlreadyPrepared),
            ClosureState::Committed(_) | ClosureState::ConsumedForTransportTest => {
                return Err(ObservationError::IntentConsumed);
            }
            ClosureState::Vacant => {}
        }
        if oracle.case_id() != program.case_id()
            || oracle.expected_result() != program.expected_result()
        {
            return Err(ObservationError::OracleMismatch);
        }
        if required_relations.is_empty() {
            return Err(ObservationError::UnboundRelation);
        }
        let deterministic_pre_schema = deterministic_pre_schema
            .normalize()
            .map_err(ObservationError::CaptureNormalization)?;
        let deterministic_post_schema = deterministic_post_schema
            .normalize()
            .map_err(ObservationError::CaptureNormalization)?;
        if deterministic_pre_schema.state.dependencies != *oracle_pre_state.edges()
            || deterministic_pre_schema.state.eligible != oracle_pre_state.eligible_tasks()
            || deterministic_pre_schema.owner
                != program.materialized_readback_owner(schematic_bindings)
        {
            return Err(ObservationError::OracleMismatch);
        }
        let pending = PendingObservation {
            program: program.clone(),
            token: program.token(),
            expected_workspace: None,
            expected_client: deterministic_pre_schema.owner.client.clone(),
            expected_target: deterministic_pre_schema.owner.target.clone(),
            expected_result: Some(expected_result(program, schematic_bindings)),
            expected_pre_readback: ExpectedPreReadback::Relational {
                deterministic_schema: Box::new(relational_projection(deterministic_pre_schema)),
                materialized: None,
            },
            expected_post_readback: ExpectedPostReadback::Relational {
                deterministic_schema: Box::new(relational_projection(deterministic_post_schema)),
                required_relations,
                materialized: None,
            },
            expected_cleanup: None,
            fixture_provenance: None,
            oracle,
        };
        let mut phase = self
            .phase_gate
            .phase
            .lock()
            .map_err(|_| ObservationError::GatePoisoned)?;
        self.state = ClosureState::Pending(Box::new(pending));
        #[cfg(test)]
        self.phase_gate
            .notify_test_hook(ObservationGateTestPoint::TransitionStateUpdated);
        *phase = ObservationClosurePhase::Pending;
        Ok(())
    }

    pub(super) fn prepare_deferred_exact(
        &mut self,
        program: &ValidatedPublicProgram,
        oracle: PreparedObservationExpectation,
        schematic_bindings: &CapturedBindings,
    ) -> Result<(), ObservationError> {
        match self.state {
            ClosureState::Pending(_) => return Err(ObservationError::AlreadyPrepared),
            ClosureState::Committed(_) | ClosureState::ConsumedForTransportTest => {
                return Err(ObservationError::IntentConsumed);
            }
            ClosureState::Vacant => {}
        }
        if oracle.case_id() != program.case_id()
            || oracle.expected_result() != program.expected_result()
        {
            return Err(ObservationError::OracleMismatch);
        }
        let pending = PendingObservation {
            program: program.clone(),
            token: program.token(),
            expected_workspace: None,
            expected_client: schematic_bindings
                .text(CaptureSlot::PrimaryClient)
                .to_owned(),
            expected_target: schematic_bindings
                .text(CaptureSlot::PrimaryTarget)
                .to_owned(),
            expected_result: Some(expected_result(program, schematic_bindings)),
            expected_pre_readback: ExpectedPreReadback::DeferredExact { materialized: None },
            expected_post_readback: ExpectedPostReadback::DeferredExact { materialized: None },
            expected_cleanup: None,
            fixture_provenance: None,
            oracle,
        };
        let mut phase = self
            .phase_gate
            .phase
            .lock()
            .map_err(|_| ObservationError::GatePoisoned)?;
        self.state = ClosureState::Pending(Box::new(pending));
        #[cfg(test)]
        self.phase_gate
            .notify_test_hook(ObservationGateTestPoint::TransitionStateUpdated);
        *phase = ObservationClosurePhase::Pending;
        Ok(())
    }

    pub(super) fn prepare_deferred_relational(
        &mut self,
        program: &ValidatedPublicProgram,
        oracle: PreparedObservationExpectation,
        schematic_bindings: &CapturedBindings,
    ) -> Result<(), ObservationError> {
        match self.state {
            ClosureState::Pending(_) => return Err(ObservationError::AlreadyPrepared),
            ClosureState::Committed(_) | ClosureState::ConsumedForTransportTest => {
                return Err(ObservationError::IntentConsumed);
            }
            ClosureState::Vacant => {}
        }
        if oracle.case_id() != program.case_id()
            || oracle.expected_result() != program.expected_result()
        {
            return Err(ObservationError::OracleMismatch);
        }
        let pending = PendingObservation {
            program: program.clone(),
            token: program.token(),
            expected_workspace: None,
            expected_client: schematic_bindings
                .text(CaptureSlot::PrimaryClient)
                .to_owned(),
            expected_target: schematic_bindings
                .text(CaptureSlot::PrimaryTarget)
                .to_owned(),
            expected_result: Some(expected_result(program, schematic_bindings)),
            expected_pre_readback: ExpectedPreReadback::DeferredExact { materialized: None },
            expected_post_readback: ExpectedPostReadback::DeferredRelational {
                deterministic_schema: None,
                required_relations: None,
                materialized: None,
            },
            expected_cleanup: None,
            fixture_provenance: None,
            oracle,
        };
        let mut phase = self
            .phase_gate
            .phase
            .lock()
            .map_err(|_| ObservationError::GatePoisoned)?;
        self.state = ClosureState::Pending(Box::new(pending));
        *phase = ObservationClosurePhase::Pending;
        Ok(())
    }

    pub(super) fn bind_deferred_relational(
        &mut self,
        bindings: &CapturedBindings,
        oracle_pre_state: &OracleDependencyGraph,
        expected_pre: CapturedPublicReadback,
        deterministic_post_schema: CapturedPublicReadback,
        required_relations: BTreeSet<ObservationRelation>,
    ) -> Result<(), ObservationError> {
        if required_relations.is_empty() {
            return Err(ObservationError::UnboundRelation);
        }
        let pending = match &mut self.state {
            ClosureState::Pending(pending) => pending,
            ClosureState::Vacant => return Err(ObservationError::NotPrepared),
            ClosureState::Committed(_) | ClosureState::ConsumedForTransportTest => {
                return Err(ObservationError::IntentConsumed);
            }
        };
        let expected_pre = expected_pre
            .normalize()
            .map_err(ObservationError::CaptureNormalization)?;
        let deterministic_post_schema = deterministic_post_schema
            .normalize()
            .map_err(ObservationError::CaptureNormalization)?;
        let ExpectedPreReadback::DeferredExact {
            materialized: pre_slot,
        } = &mut pending.expected_pre_readback
        else {
            return Err(ObservationError::RelationalSchemaMismatch);
        };
        let ExpectedPostReadback::DeferredRelational {
            deterministic_schema,
            required_relations: relation_slot,
            materialized,
        } = &mut pending.expected_post_readback
        else {
            return Err(ObservationError::RelationalSchemaMismatch);
        };
        if pre_slot.is_some()
            || deterministic_schema.is_some()
            || relation_slot.is_some()
            || materialized.is_some()
            || pending.expected_workspace.is_some()
            || pending.expected_cleanup.is_some()
            || expected_pre.owner != pending.program.materialized_readback_owner(bindings)
            || deterministic_post_schema.owner != expected_pre.owner
            || pending.expected_result.as_ref()
                != Some(&expected_result(&pending.program, bindings))
            || expected_pre.state.dependencies != *oracle_pre_state.edges()
            || expected_pre.state.eligible != oracle_pre_state.eligible_tasks()
            || deterministic_post_schema.state.dependencies != *pending.oracle.expected_edges()
            || deterministic_post_schema.state.eligible != pending.oracle.expected_eligible()
        {
            return Err(ObservationError::RelationalSchemaMismatch);
        }
        pending.expected_workspace = Some(bindings.text(CaptureSlot::Workspace).to_owned());
        pending.expected_cleanup = Some(CleanupReport::expected(
            &pending.program.materialized_cleanup_owner(bindings),
        ));
        *pre_slot = Some(Box::new(expected_pre));
        *deterministic_schema = Some(Box::new(relational_projection(deterministic_post_schema)));
        *relation_slot = Some(required_relations);
        Ok(())
    }

    pub(super) fn bind_deferred_exact(
        &mut self,
        bindings: &CapturedBindings,
        oracle_pre_state: &OracleDependencyGraph,
        expected_pre: CapturedPublicReadback,
        expected_post: CapturedPublicReadback,
    ) -> Result<(), ObservationError> {
        let pending = match &mut self.state {
            ClosureState::Pending(pending) => pending,
            ClosureState::Vacant => return Err(ObservationError::NotPrepared),
            ClosureState::Committed(_) | ClosureState::ConsumedForTransportTest => {
                return Err(ObservationError::IntentConsumed);
            }
        };
        let expected_pre = expected_pre
            .normalize()
            .map_err(ObservationError::CaptureNormalization)?;
        let expected_post = expected_post
            .normalize()
            .map_err(ObservationError::CaptureNormalization)?;
        let ExpectedPreReadback::DeferredExact {
            materialized: pre_slot,
        } = &mut pending.expected_pre_readback
        else {
            return Err(ObservationError::RelationalSchemaMismatch);
        };
        let ExpectedPostReadback::DeferredExact {
            materialized: post_slot,
        } = &mut pending.expected_post_readback
        else {
            return Err(ObservationError::RelationalSchemaMismatch);
        };
        if pre_slot.is_some()
            || post_slot.is_some()
            || pending.expected_workspace.is_some()
            || pending.expected_cleanup.is_some()
            || expected_pre.owner != pending.program.materialized_readback_owner(bindings)
            || expected_post.owner != expected_pre.owner
            || pending.expected_result.as_ref()
                != Some(&expected_result(&pending.program, bindings))
            || expected_pre.state.dependencies != *oracle_pre_state.edges()
            || expected_pre.state.eligible != oracle_pre_state.eligible_tasks()
            || expected_post.state.dependencies != *pending.oracle.expected_edges()
            || expected_post.state.eligible != pending.oracle.expected_eligible()
        {
            return Err(ObservationError::RelationalSchemaMismatch);
        }
        if pending.program.expected_result() != ExpectedResult::Success
            && expected_pre != expected_post
        {
            return Err(ObservationError::RejectedEffect);
        }
        pending.expected_workspace = Some(bindings.text(CaptureSlot::Workspace).to_owned());
        pending.expected_cleanup = Some(CleanupReport::expected(
            &pending.program.materialized_cleanup_owner(bindings),
        ));
        *pre_slot = Some(Box::new(expected_pre));
        *post_slot = Some(Box::new(expected_post));
        pending.capture_fixture_provenance()?;
        Ok(())
    }

    pub(super) fn bind_relational_pre(
        &mut self,
        bindings: &CapturedBindings,
        expected_pre: CapturedPublicReadback,
    ) -> Result<(), ObservationError> {
        let pending = match &mut self.state {
            ClosureState::Pending(pending) => pending,
            ClosureState::Vacant => return Err(ObservationError::NotPrepared),
            ClosureState::Committed(_) | ClosureState::ConsumedForTransportTest => {
                return Err(ObservationError::IntentConsumed);
            }
        };
        let expected_pre = expected_pre
            .normalize()
            .map_err(ObservationError::CaptureNormalization)?;
        let ExpectedPreReadback::Relational {
            deterministic_schema,
            materialized,
        } = &mut pending.expected_pre_readback
        else {
            return Err(ObservationError::RelationalSchemaMismatch);
        };
        if materialized.is_some()
            || pending.expected_workspace.is_some()
            || pending.expected_cleanup.is_some()
        {
            return Err(ObservationError::RelationRebound);
        }
        if relational_projection(expected_pre.clone()) != **deterministic_schema
            || expected_pre.owner != pending.program.materialized_readback_owner(bindings)
            || pending.expected_result.as_ref()
                != Some(&expected_result(&pending.program, bindings))
        {
            return Err(ObservationError::RelationalSchemaMismatch);
        }
        validate_pre_state_bindings(bindings, &expected_pre.state)?;
        pending.expected_workspace = Some(bindings.text(CaptureSlot::Workspace).to_owned());
        pending.expected_cleanup = Some(CleanupReport::expected(
            &pending.program.materialized_cleanup_owner(bindings),
        ));
        *materialized = Some(Box::new(expected_pre));
        Ok(())
    }

    pub(super) fn materialize_relational_post(
        &mut self,
        expected_post: CapturedPublicReadback,
        bound_relations: BTreeSet<ObservationRelation>,
    ) -> Result<(), ObservationError> {
        let pending = match &mut self.state {
            ClosureState::Pending(pending) => pending,
            ClosureState::Vacant => return Err(ObservationError::NotPrepared),
            ClosureState::Committed(_) | ClosureState::ConsumedForTransportTest => {
                return Err(ObservationError::IntentConsumed);
            }
        };
        let expected_post = expected_post
            .normalize()
            .map_err(ObservationError::CaptureNormalization)?;
        let (deterministic_schema, required_relations, materialized) =
            match &mut pending.expected_post_readback {
                ExpectedPostReadback::Relational {
                    deterministic_schema,
                    required_relations,
                    materialized,
                } => (deterministic_schema, required_relations, materialized),
                ExpectedPostReadback::DeferredRelational {
                    deterministic_schema: Some(deterministic_schema),
                    required_relations: Some(required_relations),
                    materialized,
                } => (deterministic_schema, required_relations, materialized),
                _ => return Err(ObservationError::RelationalSchemaMismatch),
            };
        if &bound_relations != required_relations {
            return Err(ObservationError::UnboundRelation);
        }
        if relational_projection(expected_post.clone()) != **deterministic_schema {
            return Err(ObservationError::RelationalSchemaMismatch);
        }
        if materialized.is_some() {
            return Err(ObservationError::RelationRebound);
        }
        *materialized = Some(Box::new(expected_post));
        pending.capture_fixture_provenance()?;
        Ok(())
    }

    pub(super) fn observe(
        &mut self,
        evidence: ObservationEvidence,
    ) -> Result<&AuthoritativeTestReceipt, ObservationError> {
        let pending = match &self.state {
            ClosureState::Vacant => return Err(ObservationError::NotPrepared),
            ClosureState::Committed(_) | ClosureState::ConsumedForTransportTest => {
                return Err(ObservationError::SecondCommit);
            }
            ClosureState::Pending(pending) => pending,
        };
        let fixture_provenance = pending
            .fixture_provenance
            .clone()
            .ok_or(ObservationError::UnboundRelation)?;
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
        if pending.expected_workspace.as_deref() != Some(evidence.workspace.as_str()) {
            return Err(ObservationError::WorkspaceMismatch);
        }
        if evidence.client != pending.expected_client {
            return Err(ObservationError::ClientMismatch);
        }
        if evidence.target != pending.expected_target {
            return Err(ObservationError::TargetMismatch);
        }
        if pending.expected_result.as_ref() != Some(&evidence.result) {
            return Err(ObservationError::ResultMismatch);
        }
        match &pending.expected_pre_readback {
            ExpectedPreReadback::Exact(expected) if evidence.pre_readback != **expected => {
                return Err(ObservationError::ReadbackMismatch);
            }
            ExpectedPreReadback::Relational {
                materialized: Some(expected),
                ..
            } if evidence.pre_readback != **expected => {
                return Err(ObservationError::ReadbackMismatch);
            }
            ExpectedPreReadback::Relational {
                materialized: None, ..
            } => return Err(ObservationError::UnboundRelation),
            ExpectedPreReadback::DeferredExact {
                materialized: Some(expected),
            } if evidence.pre_readback != **expected => {
                return Err(ObservationError::ReadbackMismatch);
            }
            ExpectedPreReadback::DeferredExact { materialized: None } => {
                return Err(ObservationError::UnboundRelation);
            }
            ExpectedPreReadback::Exact(_)
            | ExpectedPreReadback::DeferredExact {
                materialized: Some(_),
            }
            | ExpectedPreReadback::Relational {
                materialized: Some(_),
                ..
            } => {}
        }
        match &pending.expected_post_readback {
            ExpectedPostReadback::Exact(expected) if evidence.post_readback != **expected => {
                return Err(ObservationError::ReadbackMismatch);
            }
            ExpectedPostReadback::Relational {
                materialized: Some(expected),
                ..
            } if evidence.post_readback != **expected => {
                return Err(ObservationError::ReadbackMismatch);
            }
            ExpectedPostReadback::Relational {
                materialized: None, ..
            }
            | ExpectedPostReadback::DeferredRelational {
                materialized: None, ..
            } => return Err(ObservationError::UnboundRelation),
            ExpectedPostReadback::DeferredRelational {
                materialized: Some(expected),
                ..
            } if evidence.post_readback != **expected => {
                return Err(ObservationError::ReadbackMismatch);
            }
            ExpectedPostReadback::DeferredExact {
                materialized: Some(expected),
            } if evidence.post_readback != **expected => {
                return Err(ObservationError::ReadbackMismatch);
            }
            ExpectedPostReadback::DeferredExact { materialized: None } => {
                return Err(ObservationError::UnboundRelation);
            }
            ExpectedPostReadback::Exact(_)
            | ExpectedPostReadback::DeferredExact {
                materialized: Some(_),
            }
            | ExpectedPostReadback::Relational {
                materialized: Some(_),
                ..
            }
            | ExpectedPostReadback::DeferredRelational {
                materialized: Some(_),
                ..
            } => {}
        }
        if pending.expected_cleanup.as_ref() != Some(&evidence.cleanup) {
            return Err(ObservationError::CleanupMismatch);
        }
        let _committed_oracle_case = pending.oracle.case_id();
        let receipt =
            AuthoritativeTestReceipt::commit(&pending.program, evidence, fixture_provenance)
                .map_err(ObservationError::FixtureProvenance)?;
        let mut phase = self
            .phase_gate
            .phase
            .lock()
            .map_err(|_| ObservationError::GatePoisoned)?;
        self.state = ClosureState::Committed(Box::new(receipt));
        #[cfg(test)]
        self.phase_gate
            .notify_test_hook(ObservationGateTestPoint::TransitionStateUpdated);
        *phase = ObservationClosurePhase::Committed;
        match &self.state {
            ClosureState::Committed(receipt) => Ok(receipt),
            _ => unreachable!("observation just committed"),
        }
    }

    pub(super) fn committed_receipt(&self) -> Option<&AuthoritativeTestReceipt> {
        match &self.state {
            ClosureState::Committed(receipt) => Some(receipt),
            ClosureState::Vacant
            | ClosureState::Pending(_)
            | ClosureState::ConsumedForTransportTest => None,
        }
    }
}

fn relational_projection(mut readback: NormalizedPublicReadback) -> NormalizedPublicReadback {
    readback.owner.workspace.clear();
    readback.state.workspace.clear();
    if let Some(snapshot_id) = &mut readback.state.planning.accepted_snapshot_id {
        snapshot_id.clear();
    }
    readback.state.planning.accepted_snapshot.clear();
    readback.state.planning.basis_digest.clear();
    if let Some(snapshot_id) = &mut readback.state.planning.candidate_snapshot_id {
        snapshot_id.clear();
    }
    if let Some(snapshot) = &mut readback.state.planning.candidate_snapshot {
        snapshot.clear();
    }
    for assignment in [
        readback.state.planning.author_assignment.as_mut(),
        readback.state.planning.review_assignment.as_mut(),
    ]
    .into_iter()
    .flatten()
    {
        assignment.assignment = assignment.assignment.as_ref().map(|_| String::new());
        assignment.context_key.clear();
        if let Some(context) = &mut assignment.context_digest {
            context.clear();
        }
        if let Some(owner) = &mut assignment.reservation_owner {
            owner.clear();
        }
        if let Some(gate) = &mut assignment.persisted_gate_digest {
            gate.clear();
        }
    }
    for assignment in readback.state.assignments.values_mut() {
        assignment.context_key.clear();
        if let Some(context) = &mut assignment.context_digest {
            context.clear();
        }
        if let Some(owner) = &mut assignment.reservation_owner {
            owner.clear();
        }
        if let Some(gate) = &mut assignment.persisted_gate_digest {
            gate.clear();
        }
    }
    for digest in readback.state.evidence_digests.values_mut() {
        digest.clear();
    }
    readback.state.git_evidence.repository_head.clear();
    readback.state.git_evidence.status_digest.clear();
    for commit in &mut readback.state.git_evidence.commits {
        commit.clear();
    }
    for span in &mut readback.state.git_evidence.spans {
        span.clear();
    }
    readback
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
    transition: Option<&ExpectedTransition>,
    pre_lifecycle: Option<&LifecycleDescriptor>,
    post: bool,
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
    let all_references = [
        TaskReference::One,
        TaskReference::Two,
        TaskReference::Three,
        TaskReference::Four,
    ];
    let mut members = all_references.into_iter().collect::<BTreeSet<_>>();
    if let Some(transition) = transition {
        if post {
            members.retain(|reference| !transition.removed.contains(reference));
        } else {
            members.retain(|reference| !transition.added.contains(reference));
        }
    }
    let task_paths = all_references
        .into_iter()
        .zip(tasks)
        .zip(task_slots)
        .filter(|((reference, _), _)| members.contains(reference))
        .map(|((_, task), slot)| (task, bindings.text(slot).to_owned()))
        .collect::<BTreeMap<_, _>>();
    let stage = normalized_stage(lifecycle.stage);
    let mut task_lifecycle = lifecycle
        .task_states
        .iter()
        .filter(|(reference, _)| members.contains(reference))
        .filter_map(|(reference, state)| {
            task_for_reference(*reference, tasks).map(|task| (task, *state))
        })
        .collect::<BTreeMap<_, _>>();
    let mut immediate_review_lifecycle = lifecycle
        .review_states
        .iter()
        .filter(|(reference, _)| members.contains(reference))
        .filter_map(|(reference, state)| {
            task_for_reference(*reference, tasks).map(|task| (task, *state))
        })
        .collect::<BTreeMap<_, _>>();
    if post && let Some(transition) = transition {
        for reference in &transition.invalidated {
            let Some(task) = task_for_reference(*reference, tasks) else {
                continue;
            };
            if transition.removed.contains(reference) {
                task_lifecycle.remove(&task);
                immediate_review_lifecycle.remove(&task);
            } else if transition.reseeded.contains(reference) {
                task_lifecycle.insert(task, TaskLifecycleState::Pending);
                immediate_review_lifecycle.insert(task, ReviewLifecycleState::NotStarted);
            } else {
                task_lifecycle.insert(task, TaskLifecycleState::Invalidated);
                immediate_review_lifecycle.insert(task, ReviewLifecycleState::Invalidated);
            }
        }
        for reference in &transition.added {
            if let Some(task) = task_for_reference(*reference, tasks) {
                task_lifecycle.insert(task, TaskLifecycleState::Pending);
                immediate_review_lifecycle.insert(task, ReviewLifecycleState::NotStarted);
            }
        }
        if let Some(pre_lifecycle) = pre_lifecycle {
            for reference in &transition.preserved {
                if let Some(task) = task_for_reference(*reference, tasks) {
                    task_lifecycle.insert(task, pre_lifecycle.task_states[reference]);
                    immediate_review_lifecycle.insert(task, pre_lifecycle.review_states[reference]);
                }
            }
        }
    }
    let assignments = members
        .iter()
        .filter_map(|reference| {
            let task = task_for_reference(*reference, tasks)?;
            let source = if post
                && transition.is_some_and(|transition| transition.preserved.contains(reference))
            {
                pre_lifecycle.unwrap_or(lifecycle)
            } else {
                lifecycle
            };
            Some((
                task,
                expected_assignment(
                    *reference,
                    task,
                    source,
                    ExpectedAssignmentContext {
                        transition,
                        post,
                        dependencies: &dependencies,
                        task_paths: &task_paths,
                        bindings,
                    },
                ),
            ))
        })
        .collect::<BTreeMap<_, _>>();
    let mut reservations = lifecycle
        .reservations
        .iter()
        .filter_map(|reference| task_for_reference(*reference, tasks))
        .collect::<BTreeSet<_>>();
    let mut evidence_digests = lifecycle
        .evidence
        .iter()
        .filter_map(|reference| task_for_reference(*reference, tasks))
        .map(|task| (task, bindings.text(CaptureSlot::ContextDigest).to_owned()))
        .collect::<BTreeMap<_, _>>();
    if post && let Some(transition) = transition {
        for reference in transition.released.iter().chain(&transition.invalidated) {
            if let Some(task) = task_for_reference(*reference, tasks) {
                reservations.remove(&task);
            }
        }
        for reference in transition
            .evidence_invalidated
            .iter()
            .chain(&transition.invalidated)
        {
            if let Some(task) = task_for_reference(*reference, tasks) {
                evidence_digests.remove(&task);
            }
        }
        for reference in &transition.removed {
            if let Some(task) = task_for_reference(*reference, tasks) {
                reservations.remove(&task);
                evidence_digests.remove(&task);
            }
        }
    }
    let candidate_snapshot = match lifecycle.basis {
        BasisState::AcceptedOnly | BasisState::Promoted => None,
        BasisState::CandidateUnderReview
        | BasisState::CandidateReturned
        | BasisState::CorrectedCandidate => {
            Some(bindings.text(CaptureSlot::CandidateSnapshot).to_owned())
        }
    };
    let eligible = eligible
        .into_iter()
        .filter(|task| task_paths.contains_key(task))
        .collect();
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
        task_lifecycle,
        immediate_review_lifecycle,
        dependencies,
        eligible,
        assignments,
        planning: NormalizedPlanningState {
            accepted_snapshot_id: None,
            accepted_snapshot: bindings.text(CaptureSlot::AcceptedSnapshot).to_owned(),
            candidate_snapshot_id: None,
            candidate_snapshot,
            basis_digest: bindings.text(CaptureSlot::ContextDigest).to_owned(),
            interrupted_stage: (stage == NormalizedStage::Interrupted)
                .then_some(NormalizedStage::Implementation),
            author_assignment: None,
            review_assignment: None,
        },
        reservations,
        evidence_digests,
        reconciliation: expected_reconciliation(transition, tasks),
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

struct ExpectedAssignmentContext<'a> {
    transition: Option<&'a ExpectedTransition>,
    post: bool,
    dependencies: &'a BTreeSet<super::dependency_replanning_matrix::DependencyEdge>,
    task_paths: &'a BTreeMap<TaskIdentity, String>,
    bindings: &'a CapturedBindings,
}

fn expected_assignment(
    reference: TaskReference,
    task: TaskIdentity,
    lifecycle: &LifecycleDescriptor,
    context: ExpectedAssignmentContext<'_>,
) -> NormalizedAssignmentState {
    let ExpectedAssignmentContext {
        transition,
        post,
        dependencies,
        task_paths,
        bindings,
    } = context;
    let reseeded =
        post && transition.is_some_and(|transition| transition.reseeded.contains(&reference));
    let replacement = reseeded
        && transition.is_some_and(|transition| {
            transition.invalidated.contains(&reference) || transition.added.contains(&reference)
        });
    let invalidated = post
        && transition.is_some_and(|transition| {
            transition.invalidated.contains(&reference) && !transition.reseeded.contains(&reference)
        });
    let generation = if reseeded {
        bindings.number(CaptureSlot::ObservedGeneration) + 1
    } else {
        generation_value(lifecycle.generation, bindings)
    };
    let (role, action, assignment_stage, state, context) = if replacement {
        (
            "worker",
            "implement",
            NormalizedStage::Implementation,
            NormalizedActionState::Pending,
            ContextReference::Promoted,
        )
    } else if invalidated {
        (
            "worker",
            "invalidated_implementation",
            NormalizedStage::Implementation,
            NormalizedActionState::Invalidated,
            ContextReference::Stale,
        )
    } else if reference == TaskReference::One {
        let (role, action) = match lifecycle.assignment {
            AssignmentReference::Active => ("worker", "implement"),
            AssignmentReference::ReturnedAuthor => ("author", "revise_planning"),
            AssignmentReference::PlanningReview => ("reviewer", "review_planning"),
            AssignmentReference::Invalidated => ("worker", "invalidated_implementation"),
        };
        (
            role,
            action,
            normalized_stage(lifecycle.stage),
            normalized_action(lifecycle.action),
            lifecycle.context,
        )
    } else {
        (
            "worker",
            "implement",
            NormalizedStage::Implementation,
            task_action_state(lifecycle.task_states[&reference]),
            lifecycle.context,
        )
    };
    let suffix = task_suffix(reference);
    let context = context_label(context);
    let dependency_paths = dependencies
        .iter()
        .filter(|edge| edge.target() == task)
        .filter_map(|edge| task_paths.get(&edge.prerequisite()).cloned())
        .collect();
    NormalizedAssignmentState {
        assignment: Some(format!(
            "{}:{suffix}:g{generation}",
            bindings.text(CaptureSlot::Assignment)
        )),
        generation,
        context_key: format!(
            "{}:{suffix}:{context}",
            bindings.text(CaptureSlot::ContextKey)
        ),
        context_digest: Some(format!(
            "{}:{suffix}:{context}",
            bindings.text(CaptureSlot::ContextDigest)
        )),
        role: role.into(),
        action: action.into(),
        stage: assignment_stage,
        state,
        dependencies: dependency_paths,
        reservation_owner: (state == NormalizedActionState::CheckedOut)
            .then(|| bindings.text(CaptureSlot::PrimaryClient).to_owned()),
        persisted_gate_digest: None,
    }
}

fn expected_reconciliation(
    transition: Option<&ExpectedTransition>,
    tasks: [TaskIdentity; 4],
) -> NormalizedReconciliationState {
    let map = |references: Option<&BTreeSet<TaskReference>>| {
        references
            .into_iter()
            .flatten()
            .filter_map(|reference| task_for_reference(*reference, tasks))
            .collect::<BTreeSet<_>>()
    };
    NormalizedReconciliationState {
        preserved: map(transition.map(|value| &value.preserved)),
        invalidated: map(transition.map(|value| &value.invalidated)),
        released: map(transition.map(|value| &value.released)),
        evidence_invalidated: map(transition.map(|value| &value.evidence_invalidated)),
        added: map(transition.map(|value| &value.added)),
        removed: map(transition.map(|value| &value.removed)),
        reseeded: map(transition.map(|value| &value.reseeded)),
    }
}

fn generation_value(reference: GenerationReference, bindings: &CapturedBindings) -> u64 {
    match reference {
        GenerationReference::Requested => bindings.number(CaptureSlot::RequestedGeneration),
        GenerationReference::Observed => bindings.number(CaptureSlot::ObservedGeneration),
        GenerationReference::Next => bindings.number(CaptureSlot::ObservedGeneration) + 1,
    }
}

fn normalized_action(action: DescriptorActionState) -> NormalizedActionState {
    match action {
        DescriptorActionState::Pending => NormalizedActionState::Pending,
        DescriptorActionState::Returned => NormalizedActionState::Returned,
        DescriptorActionState::Reserved => NormalizedActionState::CheckedOut,
        DescriptorActionState::Accepted => NormalizedActionState::Accepted,
        DescriptorActionState::Invalidated => NormalizedActionState::Invalidated,
    }
}

fn task_action_state(state: TaskLifecycleState) -> NormalizedActionState {
    match state {
        TaskLifecycleState::Pending => NormalizedActionState::Pending,
        TaskLifecycleState::Returned => NormalizedActionState::Returned,
        TaskLifecycleState::CheckedOut => NormalizedActionState::CheckedOut,
        TaskLifecycleState::Completed => NormalizedActionState::Completed,
        TaskLifecycleState::Accepted => NormalizedActionState::Accepted,
        TaskLifecycleState::Invalidated => NormalizedActionState::Invalidated,
    }
}

const fn task_suffix(reference: TaskReference) -> &'static str {
    match reference {
        TaskReference::One => "T01",
        TaskReference::Two => "T02",
        TaskReference::Three => "T03",
        TaskReference::Four => "T04",
        TaskReference::Unknown | TaskReference::ForeignOne | TaskReference::Cycle => "invalid",
    }
}

const fn context_label(context: ContextReference) -> &'static str {
    match context {
        ContextReference::Accepted => "accepted",
        ContextReference::Candidate => "candidate",
        ContextReference::Returned => "returned",
        ContextReference::Promoted => "promoted",
        ContextReference::Stale => "stale",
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
    if !task_paths_match_bindings(bindings, &state.task_paths)
        || state.assignments.keys().ne(state.task_paths.keys())
        || state.task_lifecycle.keys().ne(state.task_paths.keys())
        || state
            .immediate_review_lifecycle
            .keys()
            .ne(state.task_paths.keys())
    {
        return Err(ObservationError::CaptureBindingMismatch);
    }
    for assignment in state.assignments.values() {
        if assignment
            .assignment
            .as_deref()
            .is_some_and(|value| !value.starts_with(bindings.text(CaptureSlot::Assignment)))
            || ![
                bindings.number(CaptureSlot::RequestedGeneration),
                bindings.number(CaptureSlot::ObservedGeneration),
                bindings.number(CaptureSlot::ObservedGeneration) + 1,
            ]
            .contains(&assignment.generation)
            || !assignment
                .context_key
                .starts_with(bindings.text(CaptureSlot::ContextKey))
            || assignment.context_digest.as_deref().is_some_and(|digest| {
                !digest.starts_with(bindings.text(CaptureSlot::ContextDigest))
            })
        {
            return Err(ObservationError::CaptureBindingMismatch);
        }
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
    if !task_paths_match_bindings(bindings, &state.task_paths)
        || state.assignments.keys().ne(state.task_paths.keys())
        || state.task_lifecycle.keys().ne(state.task_paths.keys())
        || state
            .immediate_review_lifecycle
            .keys()
            .ne(state.task_paths.keys())
    {
        return Err(ObservationError::CaptureBindingMismatch);
    }
    Ok(())
}

fn task_paths_match_bindings(
    bindings: &CapturedBindings,
    task_paths: &BTreeMap<TaskIdentity, String>,
) -> bool {
    let tasks = [1_u16, 2, 3, 4].map(|number| {
        TaskIdentity::new(
            ProjectIdentity::new(1).expect("positive fixture project"),
            1,
            2,
            5,
            number,
        )
        .expect("positive fixture task")
    });
    let slots = [
        CaptureSlot::TaskOnePath,
        CaptureSlot::TaskTwoPath,
        CaptureSlot::TaskThreePath,
        CaptureSlot::TaskFourPath,
    ];
    task_paths.iter().all(|(task, path)| {
        tasks
            .iter()
            .position(|candidate| candidate == task)
            .is_some_and(|index| path == bindings.text(slots[index]))
    })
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
    UnboundRelation,
    RelationRebound,
    RelationalSchemaMismatch,
    CaptureNormalization(CaptureNormalizationError),
    FixtureProvenance(FixtureProvenanceError),
    GatePoisoned,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ObservationAdmissionError {
    NotPending(ObservationClosurePhase),
    Poisoned,
}
