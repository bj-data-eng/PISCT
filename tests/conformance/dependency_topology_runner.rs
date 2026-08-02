use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use serde_json::{Value, json};

use super::{
    dependency_replanning_matrix::{
        CaseFamily, CoordinationIdentity, DependencyEdge, DependencyEdit,
        DependencyReplanningMatrix, MatrixCase, OracleDependencyGraph, ProjectIdentity,
        TaskIdentity, TaskReadiness,
    },
    dependency_replanning_observation::{
        ObservationError, PreparedObservationClosure, PreparedObservationExpectation,
    },
    dependency_replanning_program::{
        CaptureSlot, CapturedBindings, CapturedValue, CaseSemantic, DependencyMutation,
        DependencyMutationKind, DependencyReplanningPrograms, PublicOperation, PublicRequestShape,
        TaskReference, ValidatedPublicProgram,
    },
    dependency_replanning_receipt::{
        AuthoritativeTestReceipt, CapturedAssignmentState, CapturedPlanningState,
        CapturedPublicReadback, CapturedPublicState, CapturedReconciliationState,
        CapturedTransportResult, CleanupReport, NormalizedGitEvidenceState, ObservationEvidence,
        PublicResultClass,
    },
    error::HarnessError,
    lifecycle::{Action, LifecycleScenario, revision_paths},
};

const RERUN: &str =
    "cargo test --offline --locked --test mcp_conformance p04_c05_t03_ -- --nocapture";
const CLIENT: &str = "stdio:primary";
const MATRIX: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/plans/cycles/p04-server-owned-hierarchy-c05-topology-replanning-matrix.tsv"
));

#[derive(Debug, Clone, Copy)]
pub(super) enum TopologyExpectationMutation {
    Stage,
    Review,
    Assignment,
    PlanningGit,
    Result,
    ResultClass,
    ResultOperation,
    ResultTarget,
    Generation,
    Cursor,
    ReadbackOwner,
    LifecycleRevision,
    AssignmentContext,
    AssignmentGate,
    GitEvidence,
    Cleanup,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum TopologyExecutionError {
    MissingExecutionEvidence,
    Matrix(String),
    Program(String),
    Fixture(String),
    PublicReadback(String),
    Oracle(String),
    Selection { expected: String, observed: String },
    Receipt(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CapturedPublicSuccess {
    result: CapturedTransportResult,
    path: String,
    generation: Option<u64>,
    context_digest: Option<String>,
    role: Option<String>,
    action: Option<String>,
    stage: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PreparedTransportExpectation {
    operation: PublicOperation,
    target: String,
    path: Option<String>,
    generation: Option<u64>,
    context_digest: Option<String>,
    role: Option<String>,
    action: Option<String>,
    stage: Option<String>,
    class: PublicResultClass,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PreparedFailureExpectation {
    operation: PublicOperation,
    target: String,
    class: PublicResultClass,
}

impl PreparedFailureExpectation {
    fn observe(
        &self,
        error: &HarnessError,
    ) -> Result<CapturedTransportResult, TopologyExecutionError> {
        let actual = captured_failure_result(error)?;
        if actual.operation_names != [self.operation.tool()]
            || actual.target != self.target
            || actual.class != self.class
        {
            return Err(TopologyExecutionError::PublicReadback(format!(
                "actual public failure did not match prepared expectation: expected={self:?} actual={actual:?}"
            )));
        }
        Ok(actual)
    }
}

impl PreparedTransportExpectation {
    fn success(operation: PublicOperation, target: &str) -> Self {
        Self {
            operation,
            target: target.into(),
            path: None,
            generation: None,
            context_digest: None,
            role: None,
            action: None,
            stage: None,
            class: PublicResultClass::Success,
        }
    }

    fn for_action(operation: PublicOperation, target: &str, action: &Action) -> Self {
        Self {
            path: Some(action.path.clone()),
            generation: Some(action.generation),
            context_digest: Some(action.context_digest.clone()),
            role: Some(action.role.clone()),
            action: Some(action.action.clone()),
            stage: Some(action.stage.clone()),
            ..Self::success(operation, target)
        }
    }

    fn for_verification(target: &str, action: &Action) -> Self {
        Self {
            action: None,
            ..Self::for_action(PublicOperation::CoordinatorVerify, target, action)
        }
    }

    fn for_submission(target: &str, action: &Action) -> Self {
        Self {
            path: Some(action.path.clone()),
            context_digest: Some(action.context_digest.clone()),
            ..Self::success(PublicOperation::CoordinatorSubmit, target)
        }
    }

    fn observe_success(
        &self,
        response: &Value,
    ) -> Result<CapturedTransportResult, TopologyExecutionError> {
        let actual = capture_public_success(response)?;
        if actual.result.class != self.class
            || actual.result.operation_names != [self.operation.tool()]
            || actual.result.target != self.target
            || self
                .path
                .as_ref()
                .is_some_and(|value| value != &actual.path)
            || self
                .generation
                .is_some_and(|value| Some(value) != actual.generation)
            || self
                .context_digest
                .as_ref()
                .is_some_and(|value| Some(value.as_str()) != actual.context_digest.as_deref())
            || self
                .role
                .as_ref()
                .is_some_and(|value| Some(value.as_str()) != actual.role.as_deref())
            || self
                .action
                .as_ref()
                .is_some_and(|value| Some(value.as_str()) != actual.action.as_deref())
            || self
                .stage
                .as_ref()
                .is_some_and(|value| Some(value.as_str()) != actual.stage.as_deref())
        {
            return Err(TopologyExecutionError::PublicReadback(format!(
                "actual public success did not match prepared expectation: expected={self:?} actual={actual:?}"
            )));
        }
        Ok(actual.result)
    }
}

#[derive(Debug, Clone)]
struct TopologyTasks {
    project: ProjectIdentity,
    identities: [TaskIdentity; 4],
    paths: [String; 4],
}

impl TopologyTasks {
    fn new() -> Self {
        let project = ProjectIdentity::new(1).expect("positive project identity");
        let identities = [1_u16, 2, 3, 4].map(|number| {
            TaskIdentity::new(project, 1, 2, 5, number).expect("positive task identity")
        });
        let paths = [1_u16, 2, 3, 4].map(|number| format!("P01/I01/S01/C01/T{number:02}"));
        Self {
            project,
            identities,
            paths,
        }
    }

    fn identity(&self, reference: TaskReference) -> Result<TaskIdentity, TopologyExecutionError> {
        let index = match reference {
            TaskReference::One => 0,
            TaskReference::Two => 1,
            TaskReference::Three => 2,
            TaskReference::Four => 3,
            TaskReference::Unknown | TaskReference::ForeignOne | TaskReference::Cycle => {
                return Err(TopologyExecutionError::Program(format!(
                    "non-task reference {reference:?} in valid topology program"
                )));
            }
        };
        Ok(self.identities[index])
    }

    fn path(&self, identity: TaskIdentity) -> Result<&str, TopologyExecutionError> {
        self.identities
            .iter()
            .position(|candidate| *candidate == identity)
            .map(|index| self.paths[index].as_str())
            .ok_or_else(|| TopologyExecutionError::Oracle(format!("unknown task {identity:?}")))
    }

    fn identity_for_path(&self, path: &str) -> Option<TaskIdentity> {
        self.paths
            .iter()
            .position(|candidate| candidate == path)
            .map(|index| self.identities[index])
    }
}

struct TopologyCaseExecution<'a> {
    case: &'a MatrixCase,
    program: &'a ValidatedPublicProgram,
    scenario: LifecycleScenario,
    tasks: TopologyTasks,
    pre_oracle: OracleDependencyGraph,
    oracle: OracleDependencyGraph,
    bindings: CapturedBindings,
    pre_readback: CapturedPublicReadback,
    expected_readback: CapturedPublicReadback,
    reserved: BTreeSet<TaskIdentity>,
    final_oracle: OracleDependencyGraph,
    last_transport_result: Option<CapturedTransportResult>,
    evidence_mutation: Option<TopologyExpectationMutation>,
    lifecycle_revision: u64,
}

pub(super) fn execute_valid_topology(
    matrix: &DependencyReplanningMatrix,
    programs: &DependencyReplanningPrograms,
) -> Result<Vec<AuthoritativeTestReceipt>, TopologyExecutionError> {
    let topology = matrix
        .cases()
        .iter()
        .filter(|case| case.family() == CaseFamily::Topology)
        .collect::<Vec<_>>();
    if topology.len() != 10 {
        return Err(TopologyExecutionError::Matrix(format!(
            "expected ten topology rows, found {}",
            topology.len()
        )));
    }
    let mut receipts = Vec::with_capacity(topology.len());
    for case in topology {
        let program = programs.program(&case.id().as_str()).ok_or_else(|| {
            TopologyExecutionError::Program(format!("missing program for {}", case.id().as_str()))
        })?;
        receipts.push(TopologyCaseExecution::start(case, program, None)?.execute()?);
    }
    if receipts.len() != 10 {
        return Err(TopologyExecutionError::MissingExecutionEvidence);
    }
    Ok(receipts)
}

pub(super) fn execute_reviewed_topology()
-> Result<Vec<AuthoritativeTestReceipt>, TopologyExecutionError> {
    let matrix = DependencyReplanningMatrix::parse(MATRIX)
        .map_err(|error| TopologyExecutionError::Matrix(format!("{error:?}")))?;
    let programs = DependencyReplanningPrograms::lower(&matrix)
        .map_err(|error| TopologyExecutionError::Program(format!("{error:?}")))?;
    execute_valid_topology(&matrix, &programs)
}

#[cfg(test)]
pub(super) fn execute_topology_with_actual_mutation_for_test(
    mutation: TopologyExpectationMutation,
) -> Result<(), TopologyExecutionError> {
    let matrix = DependencyReplanningMatrix::parse(MATRIX)
        .map_err(|error| TopologyExecutionError::Matrix(format!("{error:?}")))?;
    let programs = DependencyReplanningPrograms::lower(&matrix)
        .map_err(|error| TopologyExecutionError::Program(format!("{error:?}")))?;
    let case = matrix
        .cases()
        .iter()
        .find(|case| case.id().as_str() == "TOP-02")
        .ok_or_else(|| TopologyExecutionError::Matrix("TOP-02 is absent".into()))?;
    let program = programs
        .program(&case.id().as_str())
        .ok_or_else(|| TopologyExecutionError::Program("TOP-02 program is absent".into()))?;
    TopologyCaseExecution::start(case, program, Some(mutation))?
        .execute()
        .map(|_| ())
}

impl<'a> TopologyCaseExecution<'a> {
    fn start(
        case: &'a MatrixCase,
        program: &'a ValidatedPublicProgram,
        evidence_mutation: Option<TopologyExpectationMutation>,
    ) -> Result<Self, TopologyExecutionError> {
        let label = format!("p04-c05-t03-{}", case.id().as_str().to_lowercase());
        let mut scenario = LifecycleScenario::new(&label, RERUN).map_err(fixture)?;
        let author = scenario
            .start("P01", &format!("{} topology fixture", case.id().as_str()))
            .map_err(fixture)?;
        author_four_task_project(&mut scenario).map_err(fixture)?;
        scenario.submit(&author, "completed").map_err(fixture)?;
        scenario.submit(&author, "accepted").map_err(fixture)?;
        let planning_review = scenario.next("P01").map_err(fixture)?;
        require_action(
            &planning_review,
            "P01",
            "reviewer",
            "review",
            "planning_review",
        )?;
        scenario.prompt(&planning_review).map_err(fixture)?;
        scenario
            .submit(&planning_review, "completed")
            .map_err(fixture)?;
        scenario
            .submit(&planning_review, "accepted")
            .map_err(fixture)?;

        let tasks = TopologyTasks::new();
        let mut oracle = OracleDependencyGraph::try_new(tasks.project, tasks.identities)
            .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
        if program.descriptor().semantic == CaseSemantic::Top07 {
            let seed = DependencyEdit::add(
                CoordinationIdentity::Task(tasks.identities[1]),
                CoordinationIdentity::Task(tasks.identities[0]),
            );
            oracle
                .validate_proposed_batch(std::slice::from_ref(&seed))
                .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
            apply_public_edits(
                &mut scenario,
                &tasks,
                &[DependencyMutation {
                    kind: DependencyMutationKind::Add,
                    target: TaskReference::Two,
                    prerequisite: TaskReference::One,
                }],
            )?;
            oracle
                .apply_proposed_batch(&[seed])
                .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
        }
        let status_expectation =
            PreparedTransportExpectation::success(PublicOperation::CoordinatorStatus, "P01");
        let initial_status = scenario.status("P01").map_err(fixture)?;
        status_expectation.observe_success(&initial_status)?;
        let pre_readback = captured_readback(&initial_status, &tasks, 0)?;
        let bindings = captured_bindings(program, &pre_readback, &tasks, &label)?;
        let pre_oracle = oracle.clone();
        let final_oracle = predicted_final_oracle(program, &tasks, &pre_oracle)?;
        Ok(Self {
            case,
            program,
            scenario,
            tasks,
            pre_oracle,
            oracle,
            bindings,
            expected_readback: pre_readback.clone(),
            pre_readback,
            reserved: BTreeSet::new(),
            final_oracle,
            last_transport_result: None,
            evidence_mutation,
            lifecycle_revision: 0,
        })
    }

    fn execute(mut self) -> Result<AuthoritativeTestReceipt, TopologyExecutionError> {
        let requests = self.program.requests().collect::<Vec<_>>();
        for request in requests {
            if let PublicRequestShape::DependencyEdit(edit) = request {
                let oracle_edits = edit
                    .edits
                    .iter()
                    .map(|mutation| self.oracle_edit(*mutation))
                    .collect::<Result<Vec<_>, _>>()?;
                let prepared = self
                    .oracle
                    .prepare_batch_expectation(self.case, &oracle_edits)
                    .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
                self.oracle
                    .apply_proposed_batch(&oracle_edits)
                    .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
                if prepared.expected_edges() != self.oracle.edges()
                    || prepared.expected_eligible() != self.oracle.eligible_tasks()
                {
                    return Err(TopologyExecutionError::Oracle(
                        "prepared edit expectation diverged after transport".into(),
                    ));
                }
                let edit_transition_count = edit
                    .edits
                    .iter()
                    .map(|mutation| mutation.target)
                    .collect::<BTreeSet<_>>()
                    .len();
                for _ in 0..edit_transition_count {
                    self.prepare_state_changing_checkpoint("implementation")?;
                }
                self.last_transport_result = Some(apply_public_edits(
                    &mut self.scenario,
                    &self.tasks,
                    &edit.edits,
                )?);
                self.checkpoint("dependency edit")?;
            }
        }

        match self.program.descriptor().semantic {
            CaseSemantic::Top01 | CaseSemantic::Top10 => {
                self.reserve_expected_implementation()?;
            }
            CaseSemantic::Top02 => self.accept_next_task()?,
            CaseSemantic::Top03 | CaseSemantic::Top04 => {
                self.accept_next_task()?;
                self.accept_next_task()?;
            }
            CaseSemantic::Top05 | CaseSemantic::Top06 | CaseSemantic::Top09 => {
                self.accept_next_task()?;
            }
            CaseSemantic::Top07 | CaseSemantic::Top08 => {
                self.reserve_expected_implementation()?;
            }
            semantic => {
                return Err(TopologyExecutionError::Program(format!(
                    "non-T03 semantic {semantic:?} reached topology execution"
                )));
            }
        }

        self.prepare_expected_checkpoint("implementation")?;
        if self.oracle != self.final_oracle {
            return Err(TopologyExecutionError::Oracle(
                "executed topology oracle diverged from its pre-transport final expectation".into(),
            ));
        }
        let final_expected = self.expected_readback.clone();
        let oracle_expectation =
            PreparedObservationExpectation::current(self.case, &self.final_oracle);
        let mut receipt_closure = PreparedObservationClosure::new();
        receipt_closure
            .prepare_exact(
                self.program,
                &self.pre_oracle,
                oracle_expectation,
                &self.bindings,
                self.pre_readback.clone(),
                final_expected.clone(),
            )
            .map_err(|error| TopologyExecutionError::Receipt(format!("{error:?}")))?;
        let observed_post = self.checkpoint("final prepared topology")?;
        if self.pre_readback.state.dependencies != *self.pre_oracle.edges()
            || self.pre_readback.state.eligible != self.pre_oracle.eligible_tasks()
        {
            return Err(TopologyExecutionError::Oracle(format!(
                "receipt pre-state edges={:?} eligible={:?} no longer match edges={:?} eligible={:?}",
                self.pre_readback.state.dependencies,
                self.pre_readback.state.eligible,
                self.pre_oracle.edges(),
                self.pre_oracle.eligible_tasks()
            )));
        }
        let status_expectation =
            PreparedTransportExpectation::success(PublicOperation::CoordinatorStatus, "P01");
        let repeated_status = self.scenario.status("P01").map_err(fixture)?;
        status_expectation.observe_success(&repeated_status)?;
        let repeated_post =
            captured_readback(&repeated_status, &self.tasks, self.lifecycle_revision)?;
        if repeated_post != final_expected {
            return Err(TopologyExecutionError::PublicReadback(
                "repeated final normalized public status was not byte-stable".into(),
            ));
        }
        let workspace = self.bindings.text(CaptureSlot::Workspace).to_owned();
        let execution_id = format!("stdio:{}:{workspace}", self.case.id().as_str());
        let result = self
            .last_transport_result
            .clone()
            .ok_or(TopologyExecutionError::MissingExecutionEvidence)?;
        let cleanup = self
            .scenario
            .finish_with_cleanup_report()
            .map_err(fixture)?;
        let mut evidence = ObservationEvidence {
            execution_id,
            case_id: self.case.id().as_str(),
            program_token: self.program.token(),
            workspace: workspace.clone(),
            client: CLIENT.into(),
            target: "P01".into(),
            result,
            pre_readback: self.pre_readback.clone(),
            post_readback: observed_post.clone(),
            cleanup: CleanupReport {
                owner: self.bindings.text(CaptureSlot::CleanupOwner).to_owned(),
                workspace,
                spawned_processes: cleanup.spawned_processes,
                database_residue: cleanup.database_residue,
            },
        };
        if let Some(mutation) = self.evidence_mutation {
            mutate_actual_evidence(&mut evidence, mutation)?;
        }
        let receipt = match receipt_closure.observe(evidence.clone()).cloned() {
            Ok(receipt) => receipt,
            Err(error) => {
                if receipt_closure.committed_receipt().is_some() {
                    return Err(TopologyExecutionError::Receipt(
                        "mutated evidence committed a receipt before failure".into(),
                    ));
                }
                return Err(TopologyExecutionError::Receipt(format!("{error:?}")));
            }
        };
        if receipt_closure.observe(evidence) != Err(ObservationError::SecondCommit)
            || receipt_closure.committed_receipt() != Some(&receipt)
        {
            return Err(TopologyExecutionError::Receipt(
                "a committed execution receipt was reusable or replaceable".into(),
            ));
        }
        Ok(receipt)
    }

    fn oracle_edit(
        &self,
        mutation: DependencyMutation,
    ) -> Result<DependencyEdit, TopologyExecutionError> {
        let target = CoordinationIdentity::Task(self.tasks.identity(mutation.target)?);
        let prerequisite = CoordinationIdentity::Task(self.tasks.identity(mutation.prerequisite)?);
        Ok(match mutation.kind {
            DependencyMutationKind::Add => DependencyEdit::add(target, prerequisite),
            DependencyMutationKind::Remove => DependencyEdit::remove(target, prerequisite),
        })
    }

    fn checkpoint(
        &mut self,
        label: &str,
    ) -> Result<CapturedPublicReadback, TopologyExecutionError> {
        let expectation =
            PreparedTransportExpectation::success(PublicOperation::CoordinatorStatus, "P01");
        let status = self.scenario.status("P01").map_err(fixture)?;
        expectation.observe_success(&status)?;
        let readback = captured_readback(&status, &self.tasks, self.lifecycle_revision)?;
        if readback != self.expected_readback {
            return Err(TopologyExecutionError::PublicReadback(format!(
                "{label} did not match the full expectation prepared before transport: expected={:?} observed={readback:?}",
                self.expected_readback
            )));
        }
        Ok(readback)
    }

    fn prepare_expected_checkpoint(&mut self, stage: &str) -> Result<(), TopologyExecutionError> {
        synchronize_expected_readback(
            &mut self.expected_readback,
            &self.tasks,
            &self.oracle,
            &self.reserved,
            stage,
        )
    }

    fn prepare_state_changing_checkpoint(
        &mut self,
        stage: &str,
    ) -> Result<(), TopologyExecutionError> {
        self.lifecycle_revision = self
            .lifecycle_revision
            .checked_add(1)
            .ok_or_else(|| TopologyExecutionError::Oracle("lifecycle revision overflow".into()))?;
        self.prepare_expected_checkpoint(stage)?;
        self.expected_readback.state.lifecycle_revision = self.lifecycle_revision;
        Ok(())
    }

    fn reserve_expected_implementation(&mut self) -> Result<Action, TopologyExecutionError> {
        let expected = self
            .oracle
            .eligible_tasks()
            .into_iter()
            .next()
            .ok_or_else(|| TopologyExecutionError::Oracle("no eligible task".into()))?;
        let expected_path = self.tasks.path(expected)?.to_owned();
        self.reserved.insert(expected);
        self.prepare_state_changing_checkpoint("implementation")?;
        let expectation = PreparedTransportExpectation {
            path: Some(expected_path.clone()),
            generation: self
                .expected_readback
                .state
                .assignments
                .get(&expected)
                .map(|assignment| assignment.generation),
            role: Some("worker".into()),
            action: Some("implement".into()),
            stage: Some("implementation".into()),
            ..PreparedTransportExpectation::success(PublicOperation::CoordinatorNext, "P01")
        };
        let (response, action) = self.scenario.next_with_response("P01").map_err(fixture)?;
        if action.path != expected_path {
            return Err(TopologyExecutionError::Selection {
                expected: expected_path,
                observed: action.path,
            });
        }
        require_action(
            &action,
            &action.path,
            "worker",
            "implement",
            "implementation",
        )?;
        self.last_transport_result =
            Some(captured_action_result(&expectation, &response, &action)?);
        self.bind_assignment_evidence(expected, &action, &response)?;
        self.checkpoint("numeric implementation selection")?;
        Ok(action)
    }

    fn accept_next_task(&mut self) -> Result<(), TopologyExecutionError> {
        let worker = self.reserve_expected_implementation()?;
        let task = self.tasks.identity_for_path(&worker.path).ok_or_else(|| {
            TopologyExecutionError::Selection {
                expected: "known numeric task".into(),
                observed: worker.path.clone(),
            }
        })?;
        let prompt_expectation = PreparedTransportExpectation::for_action(
            PublicOperation::CoordinatorPrompt,
            "P01",
            &worker,
        );
        let prompt = self.scenario.prompt(&worker).map_err(fixture)?;
        captured_success_result(&prompt_expectation, &prompt)?;
        self.checkpoint("worker prompt leaves full status unchanged")?;
        let task_name = worker.path.rsplit('/').next().unwrap_or("task");
        let relative = Path::new("tests")
            .join("conformance-fixture")
            .join(format!("{}-{task_name}.txt", self.case.id().as_str()));
        let implementation_commit = self
            .scenario
            .commit_implementation(
                &relative,
                &format!("{} implementation\n", self.case.id().as_str()),
                &format!("implement {} {task_name}", self.case.id().as_str()),
            )
            .map_err(fixture)?;
        self.prepare_state_changing_checkpoint("implementation")?;
        let verify_expectation = PreparedTransportExpectation::for_verification("P01", &worker);
        let verification = self.scenario.verify(&worker).map_err(fixture)?;
        captured_success_result(&verify_expectation, &verification)?;
        self.bind_verification_evidence(task, &verification, &implementation_commit)?;
        self.checkpoint("worker verification persists exact public gate")?;
        self.bind_committed_git_evidence(&implementation_commit);
        self.oracle
            .accept_implementation(task)
            .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
        self.reserved.remove(&task);
        self.prepare_state_changing_checkpoint("implementation")?;
        let completion_expectation = PreparedTransportExpectation::for_submission("P01", &worker);
        let completion = self
            .scenario
            .submit(&worker, "completed")
            .map_err(fixture)?;
        self.last_transport_result = Some(captured_success_result(
            &completion_expectation,
            &completion,
        )?);
        self.checkpoint("implementation completed before immediate review")?;

        self.prepare_expected_review_checkpoint(task, "checked_out", true)?;
        let review_expectation = PreparedTransportExpectation {
            path: Some(worker.path.clone()),
            generation: Some(worker.generation),
            role: Some("reviewer".into()),
            action: Some("review".into()),
            stage: Some("task_review".into()),
            ..PreparedTransportExpectation::success(PublicOperation::CoordinatorNext, "P01")
        };
        let (review_response, review) = self.scenario.next_with_response("P01").map_err(fixture)?;
        require_action(&review, &worker.path, "reviewer", "review", "task_review")?;
        self.last_transport_result = Some(captured_action_result(
            &review_expectation,
            &review_response,
            &review,
        )?);
        self.checkpoint("immediate review selection")?;
        let prompt_expectation = PreparedTransportExpectation::for_action(
            PublicOperation::CoordinatorPrompt,
            "P01",
            &review,
        );
        let prompt = self.scenario.prompt(&review).map_err(fixture)?;
        captured_success_result(&prompt_expectation, &prompt)?;
        self.checkpoint("review prompt leaves full status unchanged")?;
        self.prepare_expected_review_checkpoint(task, "checked_out", true)?;
        let verify_expectation = PreparedTransportExpectation::for_verification("P01", &review);
        let verification = self.scenario.verify(&review).map_err(fixture)?;
        captured_success_result(&verify_expectation, &verification)?;
        self.checkpoint("review verification preserves full checked-out status")?;
        self.prepare_expected_review_checkpoint(task, "completed", true)?;
        let review_completion_expectation =
            PreparedTransportExpectation::for_submission("P01", &review);
        let review_completion = self
            .scenario
            .submit(&review, "completed")
            .map_err(fixture)?;
        self.last_transport_result = Some(captured_success_result(
            &review_completion_expectation,
            &review_completion,
        )?);
        let before_acceptance = self.oracle.eligible_tasks();
        self.checkpoint("immediate review completed but not accepted")?;
        let rejection_expectation = PreparedFailureExpectation {
            operation: PublicOperation::CoordinatorNext,
            target: "P01".into(),
            class: PublicResultClass::CoordinationRejected,
        };
        let rejection = self
            .scenario
            .call_rejected("coordinator_next", json!({"path": "P01"}))
            .map_err(fixture)?;
        rejection_expectation.observe(&rejection)?;
        self.checkpoint("rejected next leaves completed review unchanged")?;
        if self.oracle.eligible_tasks() != before_acceptance {
            return Err(TopologyExecutionError::Oracle(
                "rejected selection changed oracle readiness".into(),
            ));
        }
        self.oracle
            .accept_immediate_review(task)
            .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
        self.prepare_state_changing_checkpoint("implementation")?;
        let review_acceptance_expectation =
            PreparedTransportExpectation::for_submission("P01", &review);
        let review_acceptance = self.scenario.submit(&review, "accepted").map_err(fixture)?;
        self.last_transport_result = Some(captured_success_result(
            &review_acceptance_expectation,
            &review_acceptance,
        )?);
        self.checkpoint("accepted immediate review releases dependents")?;
        Ok(())
    }

    fn bind_assignment_evidence(
        &mut self,
        task: TaskIdentity,
        action: &Action,
        response: &Value,
    ) -> Result<(), TopologyExecutionError> {
        let assignment = self
            .expected_readback
            .state
            .assignments
            .get_mut(&task)
            .ok_or_else(|| {
                TopologyExecutionError::Oracle("expected assignment disappeared".into())
            })?;
        assignment.generation = action.generation;
        assignment.context_digest = action.context_digest.clone();
        assignment.role = action.role.clone();
        assignment.action = action.action.clone();
        assignment.stage = action.stage.clone();
        assignment.state = "checked_out".into();
        assignment.reservation_owner =
            Some(required_str(response, "/structuredContent/repository/worktree_root")?.to_owned());
        self.expected_readback.state.git_evidence.repository_head = action.base_commit.clone();
        self.expected_readback.state.git_evidence.status_digest =
            required_str(response, "/structuredContent/repository/status_digest")?.to_owned();
        Ok(())
    }

    fn bind_verification_evidence(
        &mut self,
        task: TaskIdentity,
        response: &Value,
        implementation_commit: &str,
    ) -> Result<(), TopologyExecutionError> {
        let bundle_digest = required_str(response, "/structuredContent/bundle_digest")?.to_owned();
        let assignment = self
            .expected_readback
            .state
            .assignments
            .get_mut(&task)
            .ok_or_else(|| {
                TopologyExecutionError::Oracle("expected assignment disappeared".into())
            })?;
        assignment.persisted_gate_digest = Some(bundle_digest.clone());
        self.expected_readback
            .state
            .evidence_digests
            .insert(task, bundle_digest);
        self.expected_readback.state.git_evidence.repository_head =
            required_str(response, "/structuredContent/repository_basis/base_commit")?.to_owned();
        self.expected_readback.state.git_evidence.status_digest = required_str(
            response,
            "/structuredContent/repository_basis/status_digest",
        )?
        .to_owned();
        if implementation_commit.is_empty() {
            return Err(TopologyExecutionError::PublicReadback(
                "verification followed an empty implementation commit".into(),
            ));
        }
        Ok(())
    }

    fn bind_committed_git_evidence(&mut self, implementation_commit: &str) {
        self.expected_readback.state.git_evidence.repository_head = implementation_commit.into();
        self.expected_readback
            .state
            .git_evidence
            .commits
            .push(implementation_commit.into());
        self.expected_readback
            .state
            .git_evidence
            .spans
            .push(implementation_commit.into());
    }

    fn prepare_expected_review_checkpoint(
        &mut self,
        task: TaskIdentity,
        state: &str,
        advances_revision: bool,
    ) -> Result<(), TopologyExecutionError> {
        if advances_revision {
            self.prepare_state_changing_checkpoint("implementation")?;
        } else {
            self.prepare_expected_checkpoint("implementation")?;
        }
        self.expected_readback
            .state
            .immediate_review_lifecycle
            .insert(task, state.to_owned());
        Ok(())
    }
}

fn predicted_final_oracle(
    program: &ValidatedPublicProgram,
    tasks: &TopologyTasks,
    pre_oracle: &OracleDependencyGraph,
) -> Result<OracleDependencyGraph, TopologyExecutionError> {
    let mut oracle = pre_oracle.clone();
    for request in program.requests() {
        if let PublicRequestShape::DependencyEdit(edit) = request {
            let edits = edit
                .edits
                .iter()
                .map(|mutation| oracle_edit_for(tasks, *mutation))
                .collect::<Result<Vec<_>, _>>()?;
            oracle
                .apply_proposed_batch(&edits)
                .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
        }
    }
    let accepted = match program.descriptor().semantic {
        CaseSemantic::Top01 | CaseSemantic::Top10 | CaseSemantic::Top07 | CaseSemantic::Top08 => 0,
        CaseSemantic::Top02 | CaseSemantic::Top05 | CaseSemantic::Top06 | CaseSemantic::Top09 => 1,
        CaseSemantic::Top03 | CaseSemantic::Top04 => 2,
        semantic => {
            return Err(TopologyExecutionError::Program(format!(
                "non-T03 semantic {semantic:?} reached topology prediction"
            )));
        }
    };
    for _ in 0..accepted {
        let task =
            oracle.eligible_tasks().into_iter().next().ok_or_else(|| {
                TopologyExecutionError::Oracle("no predicted eligible task".into())
            })?;
        oracle
            .accept_implementation(task)
            .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
        oracle
            .accept_immediate_review(task)
            .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
    }
    Ok(oracle)
}

fn oracle_edit_for(
    tasks: &TopologyTasks,
    mutation: DependencyMutation,
) -> Result<DependencyEdit, TopologyExecutionError> {
    let target = CoordinationIdentity::Task(tasks.identity(mutation.target)?);
    let prerequisite = CoordinationIdentity::Task(tasks.identity(mutation.prerequisite)?);
    Ok(match mutation.kind {
        DependencyMutationKind::Add => DependencyEdit::add(target, prerequisite),
        DependencyMutationKind::Remove => DependencyEdit::remove(target, prerequisite),
    })
}

fn synchronize_expected_readback(
    readback: &mut CapturedPublicReadback,
    tasks: &TopologyTasks,
    oracle: &OracleDependencyGraph,
    reserved: &BTreeSet<TaskIdentity>,
    stage: &str,
) -> Result<(), TopologyExecutionError> {
    readback.state.stage = stage.to_owned();
    readback.state.dependencies = oracle.edges().clone();
    readback.state.eligible = oracle.eligible_tasks();
    readback.state.reservations = reserved.clone();
    readback.state.evidence_digests.clear();
    for task in tasks.identities {
        let readiness = oracle
            .readiness(task)
            .ok_or_else(|| TopologyExecutionError::Oracle("expected task disappeared".into()))?;
        let is_reserved = reserved.contains(&task);
        let (task_state, review_state, action_state) = match readiness {
            TaskReadiness::Eligible | TaskReadiness::Blocked if is_reserved => {
                ("checked_out", "not_started", "checked_out")
            }
            TaskReadiness::Eligible | TaskReadiness::Blocked => {
                ("pending", "not_started", "pending")
            }
            TaskReadiness::AwaitingImmediateReview => ("completed", "pending", "completed"),
            TaskReadiness::Complete => ("accepted", "accepted", "accepted"),
        };
        readback
            .state
            .task_lifecycle
            .insert(task, task_state.to_owned());
        readback
            .state
            .immediate_review_lifecycle
            .insert(task, review_state.to_owned());
        let dependency_paths = oracle
            .dependencies(task)
            .ok_or_else(|| TopologyExecutionError::Oracle("expected task disappeared".into()))?
            .into_iter()
            .map(|dependency| tasks.path(dependency).map(str::to_owned))
            .collect::<Result<Vec<_>, _>>()?;
        let assignment = readback.state.assignments.get_mut(&task).ok_or_else(|| {
            TopologyExecutionError::Oracle("expected assignment disappeared".into())
        })?;
        assignment.state = action_state.to_owned();
        assignment.dependencies = dependency_paths;
        if !is_reserved {
            assignment.reservation_owner = None;
        }
        if let Some(gate_digest) = &assignment.persisted_gate_digest {
            readback
                .state
                .evidence_digests
                .insert(task, gate_digest.clone());
        }
    }
    Ok(())
}

fn mutate_actual_evidence(
    evidence: &mut ObservationEvidence,
    mutation: TopologyExpectationMutation,
) -> Result<(), TopologyExecutionError> {
    let state = &mut evidence.post_readback.state;
    match mutation {
        TopologyExpectationMutation::Stage => state.stage = "immediate_review".into(),
        TopologyExpectationMutation::Review => {
            *state
                .immediate_review_lifecycle
                .values_mut()
                .next()
                .ok_or_else(|| {
                    TopologyExecutionError::PublicReadback("no review state".into())
                })? = "pending".into();
        }
        TopologyExpectationMutation::Assignment => {
            state
                .assignments
                .values_mut()
                .next()
                .ok_or_else(|| TopologyExecutionError::PublicReadback("no assignment".into()))?
                .state = "reserved".into();
        }
        TopologyExpectationMutation::PlanningGit => {
            state.planning.accepted_snapshot = "sha256:wrong-planning".into();
            state.git_evidence.repository_head = "commit:wrong-head".into();
        }
        TopologyExpectationMutation::Result | TopologyExpectationMutation::ResultOperation => {
            evidence.result.operation_names = vec!["coordinator_next".into()];
        }
        TopologyExpectationMutation::ResultClass => {
            evidence.result.class = PublicResultClass::CoordinationRejected;
        }
        TopologyExpectationMutation::ResultTarget => evidence.result.target = "P99".into(),
        TopologyExpectationMutation::Generation => {
            state
                .assignments
                .values_mut()
                .next()
                .ok_or_else(|| TopologyExecutionError::PublicReadback("no assignment".into()))?
                .generation += 1;
        }
        TopologyExpectationMutation::Cursor => state.allocation_cursor += 1,
        TopologyExpectationMutation::ReadbackOwner => {
            evidence.post_readback.client = "stdio:wrong".into();
        }
        TopologyExpectationMutation::LifecycleRevision => state.lifecycle_revision += 1,
        TopologyExpectationMutation::AssignmentContext => {
            state
                .assignments
                .values_mut()
                .next()
                .ok_or_else(|| TopologyExecutionError::PublicReadback("no assignment".into()))?
                .context_digest = "sha256:wrong-context".into();
        }
        TopologyExpectationMutation::AssignmentGate => {
            state
                .assignments
                .values_mut()
                .next()
                .ok_or_else(|| TopologyExecutionError::PublicReadback("no assignment".into()))?
                .persisted_gate_digest = Some("sha256:wrong-gate".into());
        }
        TopologyExpectationMutation::GitEvidence => {
            state.git_evidence.status_digest = "sha256:wrong-status".into();
        }
        TopologyExpectationMutation::Cleanup => evidence.cleanup.database_residue += 1,
    }
    Ok(())
}

fn captured_success_result(
    expectation: &PreparedTransportExpectation,
    response: &Value,
) -> Result<CapturedTransportResult, TopologyExecutionError> {
    expectation.observe_success(response)
}

fn captured_action_result(
    expectation: &PreparedTransportExpectation,
    response: &Value,
    action: &Action,
) -> Result<CapturedTransportResult, TopologyExecutionError> {
    if action.path.is_empty()
        || action.role.is_empty()
        || action.action.is_empty()
        || action.stage.is_empty()
    {
        return Err(TopologyExecutionError::PublicReadback(format!(
            "{} success omitted its assignment envelope",
            expectation.operation.tool()
        )));
    }
    expectation.observe_success(response)
}

fn capture_public_success(
    response: &Value,
) -> Result<CapturedPublicSuccess, TopologyExecutionError> {
    if response.get("isError").and_then(Value::as_bool) != Some(false) {
        return Err(TopologyExecutionError::PublicReadback(
            "public success did not carry isError=false".into(),
        ));
    }
    let structured = response.get("structuredContent").ok_or_else(|| {
        TopologyExecutionError::PublicReadback("public success omitted structuredContent".into())
    })?;
    let operation = if let Some(name) = structured.get("operation").and_then(Value::as_str) {
        PublicOperation::from_tool(name).ok_or_else(|| {
            TopologyExecutionError::PublicReadback(format!(
                "public operation result used unknown operation {name:?}"
            ))
        })?
    } else if structured.get("workspace").is_some() {
        PublicOperation::CoordinatorStatus
    } else if structured.get("repository").is_some()
        && structured.get("action").is_some()
        && structured.get("generation").is_some()
    {
        PublicOperation::CoordinatorNext
    } else if structured.get("return_contract").is_some()
        || structured
            .get("prompt")
            .is_some_and(|prompt| prompt.get("return_contract").is_some())
    {
        PublicOperation::CoordinatorPrompt
    } else if structured.get("bundle_digest").is_some()
        && structured.get("results").is_some()
        && structured.get("required_gate").is_some()
    {
        PublicOperation::CoordinatorVerify
    } else {
        return Err(TopologyExecutionError::PublicReadback(format!(
            "could not classify public success from its real envelope: {structured}"
        )));
    };
    let envelope = structured.get("prompt").unwrap_or(structured);
    let path = if operation == PublicOperation::CoordinatorStatus {
        required_str(structured, "/scope/scope")?.to_owned()
    } else {
        required_str(envelope, "/path")?.to_owned()
    };
    let target = path
        .split('/')
        .next()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            TopologyExecutionError::PublicReadback("public result path is empty".into())
        })?
        .to_owned();
    Ok(CapturedPublicSuccess {
        result: CapturedTransportResult {
            operation_names: vec![operation.tool().into()],
            target,
            class: PublicResultClass::Success,
        },
        path,
        generation: envelope
            .get("generation")
            .and_then(Value::as_u64)
            .or_else(|| {
                envelope
                    .pointer("/return_contract/exact_generation")
                    .and_then(Value::as_u64)
            }),
        context_digest: envelope
            .get("context_digest")
            .and_then(Value::as_str)
            .map(str::to_owned),
        role: envelope
            .get("role")
            .and_then(Value::as_str)
            .map(str::to_owned),
        action: envelope
            .get("action")
            .and_then(Value::as_str)
            .map(str::to_owned),
        stage: envelope
            .get("stage")
            .and_then(Value::as_str)
            .map(str::to_owned),
    })
}

fn captured_failure_result(
    error: &HarnessError,
) -> Result<CapturedTransportResult, TopologyExecutionError> {
    let failure = error
        .structured_tool_failure()
        .map_err(TopologyExecutionError::PublicReadback)?;
    let operation_name = error
        .detail
        .split_whitespace()
        .next()
        .and_then(PublicOperation::from_tool)
        .ok_or_else(|| {
            TopologyExecutionError::PublicReadback(format!(
                "could not classify rejected operation from {:?}",
                error.detail
            ))
        })?;
    let target_path = failure
        .get("path")
        .and_then(Value::as_str)
        .or_else(|| {
            failure
                .get("message")
                .and_then(Value::as_str)
                .and_then(canonical_path_from_message)
        })
        .ok_or_else(|| {
            TopologyExecutionError::PublicReadback(
                "public failure omitted target path evidence".into(),
            )
        })?;
    let target = target_path
        .split('/')
        .next()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| TopologyExecutionError::PublicReadback("failure path is empty".into()))?;
    let code = required_str(failure, "/code")?;
    let class = match code {
        "coordination_rejected" => PublicResultClass::CoordinationRejected,
        "stale_generation" => PublicResultClass::StaleGeneration {
            expected: required_u64(failure, "/expected_generation")?,
            observed: required_u64(failure, "/observed_generation")?,
        },
        "authorization_denied" => PublicResultClass::AuthorizationDenied,
        "backend_error" => PublicResultClass::RetryableBackendFailure,
        other => {
            return Err(TopologyExecutionError::PublicReadback(format!(
                "unsupported public failure class {other:?}"
            )));
        }
    };
    Ok(CapturedTransportResult {
        operation_names: vec![operation_name.tool().into()],
        target: target.into(),
        class,
    })
}

fn canonical_path_from_message(message: &str) -> Option<&str> {
    message.split_whitespace().find_map(|word| {
        let candidate = word
            .trim_matches(|character: char| !character.is_ascii_alphanumeric() && character != '/');
        candidate
            .split('/')
            .all(|segment| {
                let mut bytes = segment.bytes();
                matches!(bytes.next(), Some(b'P' | b'I' | b'S' | b'C' | b'T'))
                    && bytes.clone().count() >= 2
                    && bytes.all(|byte| byte.is_ascii_digit())
            })
            .then_some(candidate)
    })
}

fn author_four_task_project(scenario: &mut LifecycleScenario) -> Result<(), String> {
    scenario.insert_objective("P01", "Prove dependency topology through public stdio.")?;
    for (path, title) in [
        ("P01/I01", "Topology Initiative"),
        ("P01/I01/S01", "Topology Sequence"),
        ("P01/I01/S01/C01", "Topology Cycle"),
    ] {
        scenario.create_document(path, title)?;
        scenario.insert_objective(path, &format!("Complete {path}."))?;
    }
    for task in 1..=4 {
        let path = format!("P01/I01/S01/C01/T{task:02}");
        scenario.create_document(&path, &format!("Topology Task {task:02}"))?;
        scenario.insert_objective(&path, &format!("Complete {path}."))?;
    }
    for path in [
        "P01",
        "P01/I01",
        "P01/I01/S01",
        "P01/I01/S01/C01",
        "P01/I01/S01/C01/T01",
        "P01/I01/S01/C01/T02",
        "P01/I01/S01/C01/T03",
        "P01/I01/S01/C01/T04",
    ] {
        scenario.publish_revision(path, 1)?;
    }
    scenario.publish_snapshot("P01", &revision_paths("P01", 4, 1))
}

fn apply_public_edits(
    scenario: &mut LifecycleScenario,
    tasks: &TopologyTasks,
    edits: &[DependencyMutation],
) -> Result<CapturedTransportResult, TopologyExecutionError> {
    let target = edits
        .first()
        .ok_or_else(|| TopologyExecutionError::Program("empty dependency edit".into()))?
        .target;
    if edits.iter().any(|edit| edit.target != target) {
        let mut last_result = None;
        for target in edits
            .iter()
            .map(|edit| edit.target)
            .collect::<BTreeSet<_>>()
        {
            let grouped = edits
                .iter()
                .copied()
                .filter(|edit| edit.target == target)
                .collect::<Vec<_>>();
            last_result = Some(apply_public_edits(scenario, tasks, &grouped)?);
        }
        return last_result.ok_or_else(|| {
            TopologyExecutionError::Program("grouped dependency edit was empty".into())
        });
    }
    let target_identity = tasks.identity(target)?;
    let target_path = tasks.path(target_identity)?;
    let status_expectation =
        PreparedTransportExpectation::success(PublicOperation::CoordinatorStatus, "P01");
    let status = scenario.status("P01").map_err(fixture)?;
    status_expectation.observe_success(&status)?;
    let generation = implementation_action(&status, target_path)?
        .get("generation")
        .and_then(Value::as_u64)
        .ok_or_else(|| {
            TopologyExecutionError::PublicReadback("action generation missing".into())
        })?;
    let operations = edits
        .iter()
        .map(|edit| {
            let dependency = tasks.identity(edit.prerequisite)?;
            Ok(json!({
                "operation": match edit.kind {
                    DependencyMutationKind::Add => "add",
                    DependencyMutationKind::Remove => "remove",
                },
                "depends_on": tasks.path(dependency)?,
            }))
        })
        .collect::<Result<Vec<_>, TopologyExecutionError>>()?;
    let expectation = PreparedTransportExpectation {
        path: Some(target_path.to_owned()),
        ..PreparedTransportExpectation::success(PublicOperation::CoordinatorEdit, "P01")
    };
    let response = scenario
        .call(
            "coordinator_edit",
            json!({
                "path": target_path,
                "expected_generation": generation,
                "document_operations": [],
                "dependency_operations": operations,
            }),
        )
        .map_err(fixture)?;
    captured_success_result(&expectation, &response)
}

fn captured_bindings(
    program: &ValidatedPublicProgram,
    pre: &CapturedPublicReadback,
    tasks: &TopologyTasks,
    label: &str,
) -> Result<CapturedBindings, TopologyExecutionError> {
    let accepted = pre.state.planning.accepted_snapshot.clone();
    let assignment = pre
        .state
        .assignments
        .get(&tasks.identities[0])
        .ok_or_else(|| TopologyExecutionError::Program("primary assignment is absent".into()))?
        .assignment
        .clone();
    CapturedBindings::try_new(
        program,
        [
            (
                CaptureSlot::Workspace,
                CapturedValue::Text(pre.workspace.clone()),
            ),
            (
                CaptureSlot::PrimaryClient,
                CapturedValue::Text(CLIENT.into()),
            ),
            (
                CaptureSlot::PrimaryTarget,
                CapturedValue::Text("P01".into()),
            ),
            (
                CaptureSlot::TaskOnePath,
                CapturedValue::Text(tasks.paths[0].clone()),
            ),
            (
                CaptureSlot::TaskTwoPath,
                CapturedValue::Text(tasks.paths[1].clone()),
            ),
            (
                CaptureSlot::TaskThreePath,
                CapturedValue::Text(tasks.paths[2].clone()),
            ),
            (
                CaptureSlot::TaskFourPath,
                CapturedValue::Text(tasks.paths[3].clone()),
            ),
            (CaptureSlot::RequestedGeneration, CapturedValue::Number(1)),
            (CaptureSlot::ObservedGeneration, CapturedValue::Number(1)),
            (
                CaptureSlot::ContextKey,
                CapturedValue::Text(accepted.clone()),
            ),
            (
                CaptureSlot::ContextDigest,
                CapturedValue::Text(accepted.clone()),
            ),
            (CaptureSlot::AcceptedSnapshot, CapturedValue::Text(accepted)),
            (
                CaptureSlot::CandidateSnapshot,
                CapturedValue::Text("none".into()),
            ),
            (CaptureSlot::Assignment, CapturedValue::Text(assignment)),
            (
                CaptureSlot::AllocationCursor,
                CapturedValue::Number(pre.state.allocation_cursor),
            ),
            (CaptureSlot::LifecycleRevision, CapturedValue::Number(0)),
            (CaptureSlot::CleanupOwner, CapturedValue::Text(label.into())),
        ],
    )
    .map_err(|error| TopologyExecutionError::Program(format!("capture binding: {error:?}")))
}

fn captured_readback(
    status: &Value,
    tasks: &TopologyTasks,
    lifecycle_revision: u64,
) -> Result<CapturedPublicReadback, TopologyExecutionError> {
    let structured = status.get("structuredContent").ok_or_else(|| {
        TopologyExecutionError::PublicReadback("status omitted structuredContent".into())
    })?;
    let workspace = required_str(structured, "/workspace/workspace_key")?.to_owned();
    let cursor = required_u64(structured, "/workspace/cursor")?;
    let project_paths = required_array(structured, "/workspace/project_paths")?
        .iter()
        .map(|value| {
            value.as_str().map(str::to_owned).ok_or_else(|| {
                TopologyExecutionError::PublicReadback("project path is not text".into())
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let scope = structured
        .get("scope")
        .ok_or_else(|| TopologyExecutionError::PublicReadback("status omitted scope".into()))?;
    let actions = required_array(scope, "/actions")?;
    let accepted_snapshot = required_str(scope, "/planning/accepted/snapshot_digest")?.to_owned();
    let candidate_snapshot = scope
        .pointer("/planning/candidate/snapshot_digest")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let mut task_lifecycle = BTreeMap::new();
    let mut review_lifecycle = BTreeMap::new();
    let mut dependencies = BTreeSet::new();
    let mut assignments = BTreeMap::new();
    let mut reservations = BTreeSet::new();
    let mut evidence_digests = BTreeMap::new();
    let mut public_states = BTreeMap::<TaskIdentity, String>::new();
    for (index, task) in tasks.identities.iter().copied().enumerate() {
        let path = &tasks.paths[index];
        let implement = unique_action(actions, path, "implement")?;
        let implementation_state = required_field_str(implement, "state")?.to_owned();
        public_states.insert(task, implementation_state.clone());
        task_lifecycle.insert(task, implementation_state.clone());
        let review = optional_unique_action(actions, path, "review")?;
        let review_state = review
            .map(|action| required_field_str(action, "state"))
            .transpose()?
            .unwrap_or("not_started")
            .to_owned();
        review_lifecycle.insert(task, review_state);
        let dependency_paths = required_field_array(implement, "dependencies")?
            .iter()
            .map(|value| {
                value.as_str().map(str::to_owned).ok_or_else(|| {
                    TopologyExecutionError::PublicReadback("dependency path is not text".into())
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut sorted_dependencies = dependency_paths.clone();
        sorted_dependencies.sort_by_key(|path| numeric_task(path).unwrap_or(u16::MAX));
        if dependency_paths != sorted_dependencies {
            return Err(TopologyExecutionError::PublicReadback(format!(
                "{path} dependencies are not in canonical numeric order"
            )));
        }
        for dependency_path in &dependency_paths {
            let prerequisite = tasks.identity_for_path(dependency_path).ok_or_else(|| {
                TopologyExecutionError::PublicReadback(format!(
                    "unknown dependency {dependency_path}"
                ))
            })?;
            dependencies.insert(DependencyEdge::new(task, prerequisite));
        }
        let generation = required_field_u64(implement, "generation")?;
        let assignment = implement.get("assignment").filter(|value| !value.is_null());
        let context_digest = assignment
            .and_then(|value| value.get("context_digest"))
            .and_then(Value::as_str)
            .unwrap_or(&accepted_snapshot)
            .to_owned();
        if !matches!(
            implementation_state.as_str(),
            "pending" | "returned" | "checked_out" | "completed" | "accepted" | "invalidated"
        ) {
            return Err(TopologyExecutionError::PublicReadback(format!(
                "unsupported implementation state {implementation_state}"
            )));
        }
        let reservation_active = implement
            .pointer("/reservation/active")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let reservation_owner = if reservation_active {
            Some(required_str(implement, "/reservation/worktree_root")?.to_owned())
        } else {
            None
        };
        if reservation_active {
            reservations.insert(task);
        }
        let gate_digest = implement
            .pointer("/persisted_gate/bundle_digest")
            .and_then(Value::as_str)
            .map(str::to_owned);
        if let Some(gate_digest) = &gate_digest {
            evidence_digests.insert(task, gate_digest.clone());
        }
        assignments.insert(
            task,
            CapturedAssignmentState {
                assignment: format!("{path}:g{generation}"),
                generation,
                context_key: implement
                    .pointer("/selected_snapshot/snapshot_digest")
                    .and_then(Value::as_str)
                    .ok_or_else(|| {
                        TopologyExecutionError::PublicReadback(format!(
                            "{path} omitted selected snapshot digest"
                        ))
                    })?
                    .to_owned(),
                context_digest,
                role: required_field_str(implement, "role")?.to_owned(),
                action: required_field_str(implement, "action")?.to_owned(),
                stage: required_field_str(implement, "stage")?.to_owned(),
                state: implementation_state,
                dependencies: dependency_paths,
                reservation_owner,
                persisted_gate_digest: gate_digest,
            },
        );
    }
    let eligible = tasks
        .identities
        .iter()
        .copied()
        .filter(|task| {
            public_states
                .get(task)
                .is_some_and(|state| matches!(state.as_str(), "pending" | "checked_out"))
        })
        .filter(|task| {
            dependencies
                .iter()
                .filter(|edge| edge.target() == *task)
                .all(|edge| {
                    public_states
                        .get(&edge.prerequisite())
                        .is_some_and(|state| state == "accepted")
                })
        })
        .collect::<Vec<_>>();
    let task_paths = tasks
        .identities
        .into_iter()
        .zip(tasks.paths.iter().cloned())
        .collect();
    let commits = required_array(scope, "/git_evidence/recursive/commits")?
        .iter()
        .map(|commit| required_field_str(commit, "commit_id").map(str::to_owned))
        .collect::<Result<Vec<_>, _>>()?;
    let spans = required_array(scope, "/git_evidence/recursive/spans")?
        .iter()
        .map(|span| required_field_str(span, "head_commit").map(str::to_owned))
        .collect::<Result<Vec<_>, _>>()?;
    let repository_head = spans
        .last()
        .cloned()
        .or_else(|| commits.last().cloned())
        .or_else(|| {
            actions.iter().find_map(|action| {
                action
                    .pointer("/assignment/repository/base_commit")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
        })
        .ok_or_else(|| {
            TopologyExecutionError::PublicReadback("status omitted repository head evidence".into())
        })?;
    let status_digest = actions
        .iter()
        .find_map(|action| {
            action
                .pointer("/assignment/repository/status_digest")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .or_else(|| {
            scope
                .pointer("/git_evidence/recursive/spans/0/repository_basis/status_digest")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .ok_or_else(|| {
            TopologyExecutionError::PublicReadback(
                "status omitted repository status digest evidence".into(),
            )
        })?;
    if !required_array(scope, "/findings")?.is_empty()
        || !scope.get("generated_operation").is_some_and(Value::is_null)
        || !scope.get("publication").is_some_and(Value::is_null)
    {
        return Err(TopologyExecutionError::PublicReadback(
            "topology status carried unmodeled findings, generation, or publication state".into(),
        ));
    }
    Ok(CapturedPublicReadback {
        client: CLIENT.into(),
        workspace: workspace.clone(),
        target: "P01".into(),
        state: CapturedPublicState {
            registered: structured
                .pointer("/workspace/registered")
                .and_then(Value::as_bool)
                == Some(true),
            workspace,
            project_paths,
            target: "P01".into(),
            allocation_cursor: cursor,
            // Public status has no server revision member. T03 therefore records the
            // exact ordinal of an observed, status-changing public transition. The
            // runner advances this independently before transport and never derives
            // it from the following status response.
            lifecycle_revision,
            stage: required_str(scope, "/lifecycle_stage")?.to_owned(),
            task_paths,
            task_lifecycle,
            immediate_review_lifecycle: review_lifecycle,
            dependencies,
            eligible,
            assignments,
            planning: CapturedPlanningState {
                accepted_snapshot: accepted_snapshot.clone(),
                candidate_snapshot,
                basis_digest: accepted_snapshot,
                interrupted_stage: scope
                    .pointer("/planning/interrupted_stage")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            },
            reservations,
            evidence_digests,
            reconciliation: CapturedReconciliationState {
                preserved: BTreeSet::new(),
                invalidated: BTreeSet::new(),
                released: BTreeSet::new(),
                evidence_invalidated: BTreeSet::new(),
                added: BTreeSet::new(),
                removed: BTreeSet::new(),
                reseeded: BTreeSet::new(),
            },
            findings: Vec::new(),
            git_evidence: NormalizedGitEvidenceState {
                repository_head,
                status_digest,
                commits,
                spans,
            },
            generated_operation: None,
            publication: None,
        },
    })
}

fn implementation_action<'a>(
    status: &'a Value,
    path: &str,
) -> Result<&'a Value, TopologyExecutionError> {
    let actions = required_array(status, "/structuredContent/scope/actions")?;
    unique_action(actions, path, "implement")
}

fn unique_action<'a>(
    actions: &'a [Value],
    path: &str,
    action: &str,
) -> Result<&'a Value, TopologyExecutionError> {
    optional_unique_action(actions, path, action)?.ok_or_else(|| {
        TopologyExecutionError::PublicReadback(format!("missing {action} action for {path}"))
    })
}

fn optional_unique_action<'a>(
    actions: &'a [Value],
    path: &str,
    action: &str,
) -> Result<Option<&'a Value>, TopologyExecutionError> {
    let mut matches = actions.iter().filter(|entry| {
        entry.get("path").and_then(Value::as_str) == Some(path)
            && entry.get("action").and_then(Value::as_str) == Some(action)
    });
    let value = matches.next();
    if matches.next().is_some() {
        return Err(TopologyExecutionError::PublicReadback(format!(
            "duplicate {action} action for {path}"
        )));
    }
    Ok(value)
}

fn require_action(
    action: &Action,
    path: &str,
    role: &str,
    kind: &str,
    stage: &str,
) -> Result<(), TopologyExecutionError> {
    if action.path != path || action.role != role || action.action != kind || action.stage != stage
    {
        return Err(TopologyExecutionError::Selection {
            expected: format!("{path} {role}/{kind}/{stage}"),
            observed: format!(
                "{} {}/{}/{}",
                action.path, action.role, action.action, action.stage
            ),
        });
    }
    Ok(())
}

fn required_str<'a>(value: &'a Value, pointer: &str) -> Result<&'a str, TopologyExecutionError> {
    value
        .pointer(pointer)
        .and_then(Value::as_str)
        .ok_or_else(|| TopologyExecutionError::PublicReadback(format!("missing text at {pointer}")))
}

fn required_u64(value: &Value, pointer: &str) -> Result<u64, TopologyExecutionError> {
    value
        .pointer(pointer)
        .and_then(Value::as_u64)
        .ok_or_else(|| {
            TopologyExecutionError::PublicReadback(format!("missing number at {pointer}"))
        })
}

fn required_array<'a>(
    value: &'a Value,
    pointer: &str,
) -> Result<&'a [Value], TopologyExecutionError> {
    value
        .pointer(pointer)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(|| {
            TopologyExecutionError::PublicReadback(format!("missing array at {pointer}"))
        })
}

fn required_field_str<'a>(
    value: &'a Value,
    field: &str,
) -> Result<&'a str, TopologyExecutionError> {
    value.get(field).and_then(Value::as_str).ok_or_else(|| {
        TopologyExecutionError::PublicReadback(format!("missing text field {field}"))
    })
}

fn required_field_u64(value: &Value, field: &str) -> Result<u64, TopologyExecutionError> {
    value.get(field).and_then(Value::as_u64).ok_or_else(|| {
        TopologyExecutionError::PublicReadback(format!("missing number field {field}"))
    })
}

fn required_field_array<'a>(
    value: &'a Value,
    field: &str,
) -> Result<&'a [Value], TopologyExecutionError> {
    value
        .get(field)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(|| {
            TopologyExecutionError::PublicReadback(format!("missing array field {field}"))
        })
}

fn numeric_task(path: &str) -> Option<u16> {
    path.rsplit('/').next()?.strip_prefix('T')?.parse().ok()
}

fn fixture(error: impl ToString) -> TopologyExecutionError {
    TopologyExecutionError::Fixture(error.to_string())
}
