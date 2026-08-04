use super::{
    dependency_replanning_program::{
        CaptureSlot, CapturedBindings, ProgramToken, ValidatedPublicProgram,
    },
    dependency_replanning_receipt::{
        CaptureNormalizationError, CapturedPublicReadback, CleanupReport, FixtureProvenanceError,
        FixtureRuntimeProvenance, LegacyExecutionOutput, NormalizedPublicReadback,
        NormalizedPublicState, ObservationEvidence, PublicResultClass, PublicResultEnvelope,
    },
    dependency_topology_model::{
        CaseId, ExpectedResult, OracleDependencyGraph, PreparedOracleExpectation,
        ProductExpectationDefinition, ProjectIdentity, TaskIdentity,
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
    expected_edges: BTreeSet<super::dependency_topology_model::DependencyEdge>,
    expected_eligible: Vec<TaskIdentity>,
}

impl PreparedObservationExpectation {
    pub(super) fn successful(case_id: CaseId, oracle: &OracleDependencyGraph) -> Self {
        Self {
            case_id,
            expected_result: ExpectedResult::Success,
            expected_edges: oracle.edges().clone(),
            expected_eligible: oracle.eligible_tasks(),
        }
    }

    pub(super) fn from_batch(expectation: PreparedOracleExpectation) -> Self {
        Self {
            case_id: expectation.case_id(),
            expected_result: expectation.expected_result(),
            expected_edges: expectation.expected_edges().clone(),
            expected_eligible: expectation.expected_eligible().to_vec(),
        }
    }

    pub(super) fn external_no_effect(
        case: &ProductExpectationDefinition,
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

    pub(super) fn current(
        case: &ProductExpectationDefinition,
        oracle: &OracleDependencyGraph,
    ) -> Self {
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
    ) -> &BTreeSet<super::dependency_topology_model::DependencyEdge> {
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
            ExpectedPreReadback::DeferredExact {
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
            ExpectedPostReadback::DeferredExact {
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
enum LegacyCaptureState {
    Vacant,
    Pending(Box<PendingObservation>),
}

#[derive(Debug)]
pub(super) struct LegacyObservationCapture {
    state: LegacyCaptureState,
    phase_gate: ObservationPhaseGate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LegacyCapturePhase {
    Vacant,
    Pending,
    Consumed,
}

#[derive(Debug, Clone)]
pub(super) struct ObservationPhaseGate {
    phase: Arc<Mutex<LegacyCapturePhase>>,
}

impl ObservationPhaseGate {
    pub(super) fn phase(&self) -> LegacyCapturePhase {
        self.phase
            .lock()
            .map(|phase| *phase)
            .unwrap_or(LegacyCapturePhase::Consumed)
    }

    pub(super) fn with_pending_admission<T>(
        &self,
        admitted: impl FnOnce() -> T,
    ) -> Result<T, ObservationAdmissionError> {
        let phase = self
            .phase
            .lock()
            .map_err(|_| ObservationAdmissionError::Poisoned)?;
        if *phase != LegacyCapturePhase::Pending {
            return Err(ObservationAdmissionError::NotPending(*phase));
        }
        Ok(admitted())
    }
}

impl LegacyObservationCapture {
    pub(super) fn new() -> Self {
        Self {
            state: LegacyCaptureState::Vacant,
            phase_gate: ObservationPhaseGate {
                phase: Arc::new(Mutex::new(LegacyCapturePhase::Vacant)),
            },
        }
    }

    pub(super) fn phase(&self) -> LegacyCapturePhase {
        self.phase_gate.phase()
    }

    pub(super) fn phase_gate(&self) -> ObservationPhaseGate {
        self.phase_gate.clone()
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
            LegacyCaptureState::Pending(_) => return Err(ObservationError::AlreadyPrepared),
            LegacyCaptureState::Vacant => {}
        }
        if oracle.case_id() != program.case_id() {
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
            expected_result: Some(expected_result(
                program,
                oracle.expected_result(),
                schematic_bindings,
            )),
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
        self.state = LegacyCaptureState::Pending(Box::new(pending));
        *phase = LegacyCapturePhase::Pending;
        Ok(())
    }

    pub(super) fn prepare_deferred_exact(
        &mut self,
        program: &ValidatedPublicProgram,
        oracle: PreparedObservationExpectation,
        schematic_bindings: &CapturedBindings,
    ) -> Result<(), ObservationError> {
        match self.state {
            LegacyCaptureState::Pending(_) => return Err(ObservationError::AlreadyPrepared),
            LegacyCaptureState::Vacant => {}
        }
        if oracle.case_id() != program.case_id() {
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
            expected_result: Some(expected_result(
                program,
                oracle.expected_result(),
                schematic_bindings,
            )),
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
        self.state = LegacyCaptureState::Pending(Box::new(pending));
        *phase = LegacyCapturePhase::Pending;
        Ok(())
    }

    pub(super) fn prepare_deferred_relational(
        &mut self,
        program: &ValidatedPublicProgram,
        oracle: PreparedObservationExpectation,
        schematic_bindings: &CapturedBindings,
    ) -> Result<(), ObservationError> {
        match self.state {
            LegacyCaptureState::Pending(_) => return Err(ObservationError::AlreadyPrepared),
            LegacyCaptureState::Vacant => {}
        }
        if oracle.case_id() != program.case_id() {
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
            expected_result: Some(expected_result(
                program,
                oracle.expected_result(),
                schematic_bindings,
            )),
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
        self.state = LegacyCaptureState::Pending(Box::new(pending));
        *phase = LegacyCapturePhase::Pending;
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
            LegacyCaptureState::Pending(pending) => pending,
            LegacyCaptureState::Vacant => return Err(ObservationError::NotPrepared),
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
                != Some(&expected_result(
                    &pending.program,
                    pending.oracle.expected_result(),
                    bindings,
                ))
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
            LegacyCaptureState::Pending(pending) => pending,
            LegacyCaptureState::Vacant => return Err(ObservationError::NotPrepared),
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
                != Some(&expected_result(
                    &pending.program,
                    pending.oracle.expected_result(),
                    bindings,
                ))
            || expected_pre.state.dependencies != *oracle_pre_state.edges()
            || expected_pre.state.eligible != oracle_pre_state.eligible_tasks()
            || expected_post.state.dependencies != *pending.oracle.expected_edges()
            || expected_post.state.eligible != pending.oracle.expected_eligible()
        {
            return Err(ObservationError::RelationalSchemaMismatch);
        }
        if pending.oracle.expected_result() != ExpectedResult::Success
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
            LegacyCaptureState::Pending(pending) => pending,
            LegacyCaptureState::Vacant => return Err(ObservationError::NotPrepared),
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
                != Some(&expected_result(
                    &pending.program,
                    pending.oracle.expected_result(),
                    bindings,
                ))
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
            LegacyCaptureState::Pending(pending) => pending,
            LegacyCaptureState::Vacant => return Err(ObservationError::NotPrepared),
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
    ) -> Result<LegacyExecutionOutput, ObservationError> {
        let pending = match &self.state {
            LegacyCaptureState::Vacant => return Err(ObservationError::NotPrepared),
            LegacyCaptureState::Pending(pending) => pending,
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
            ExpectedPreReadback::DeferredExact {
                materialized: Some(_),
            }
            | ExpectedPreReadback::Relational {
                materialized: Some(_),
                ..
            } => {}
        }
        match &pending.expected_post_readback {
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
            ExpectedPostReadback::DeferredExact {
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
        let _characterized_oracle_case = pending.oracle.case_id();
        let observation = LegacyExecutionOutput::from_characterized_observation(
            &pending.program,
            evidence,
            fixture_provenance,
        )
        .map_err(ObservationError::FixtureProvenance)?;
        let mut phase = self
            .phase_gate
            .phase
            .lock()
            .map_err(|_| ObservationError::GatePoisoned)?;
        self.state = LegacyCaptureState::Vacant;
        *phase = LegacyCapturePhase::Vacant;
        Ok(observation)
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
    expected_result: ExpectedResult,
    bindings: &CapturedBindings,
) -> PublicResultEnvelope {
    let operations = program.result_operations();
    let class = match expected_result {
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
    UnboundRelation,
    RelationRebound,
    RelationalSchemaMismatch,
    CaptureNormalization(CaptureNormalizationError),
    FixtureProvenance(FixtureProvenanceError),
    GatePoisoned,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ObservationAdmissionError {
    NotPending(LegacyCapturePhase),
    Poisoned,
}
