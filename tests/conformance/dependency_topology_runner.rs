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
    lifecycle::{Action, LifecycleScenario, revision_paths},
};

const RERUN: &str =
    "cargo test --offline --locked --test mcp_conformance p04_c05_t03_ -- --nocapture";
const CLIENT: &str = "stdio:primary";
const MATRIX: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/plans/cycles/p04-server-owned-hierarchy-c05-topology-replanning-matrix.tsv"
));

#[cfg(test)]
#[derive(Debug, Clone, Copy)]
pub(super) enum TopologyExpectationMutation {
    Stage,
    Review,
    Assignment,
    PlanningGit,
    Result,
}

#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
struct TopologyExpectationProbe {
    stage: String,
    review: String,
    assignment: String,
    planning: String,
    git: String,
    result: CapturedTransportResult,
}

#[cfg(test)]
struct PreparedTopologyProbe {
    expected: TopologyExpectationProbe,
    committed: bool,
}

#[cfg(test)]
impl PreparedTopologyProbe {
    fn new(expected: TopologyExpectationProbe) -> Self {
        Self {
            expected,
            committed: false,
        }
    }

    fn observe(&mut self, observed: TopologyExpectationProbe) -> Result<(), ()> {
        if self.committed || observed != self.expected {
            return Err(());
        }
        self.committed = true;
        Ok(())
    }
}

#[cfg(test)]
pub(super) fn prove_prepared_topology_expectation_rejects_for_test(
    mutation: TopologyExpectationMutation,
) -> Result<(), String> {
    let expected = TopologyExpectationProbe {
        stage: "implementation".into(),
        review: "accepted".into(),
        assignment: "accepted".into(),
        planning: "accepted-snapshot".into(),
        git: "fixture-head".into(),
        result: expected_success_result(PublicOperation::CoordinatorSubmit, "P01"),
    };
    let mut stable_wrong = expected.clone();
    match mutation {
        TopologyExpectationMutation::Stage => stable_wrong.stage = "immediate_review".into(),
        TopologyExpectationMutation::Review => stable_wrong.review = "pending".into(),
        TopologyExpectationMutation::Assignment => stable_wrong.assignment = "reserved".into(),
        TopologyExpectationMutation::PlanningGit => {
            stable_wrong.planning = "wrong-snapshot".into();
            stable_wrong.git = "wrong-head".into();
        }
        TopologyExpectationMutation::Result => {
            stable_wrong.result = expected_success_result(PublicOperation::CoordinatorNext, "P01");
        }
    }

    let mut post_hoc = PreparedTopologyProbe::new(stable_wrong.clone());
    if post_hoc.observe(stable_wrong.clone()).is_err() || !post_hoc.committed {
        return Err("old post-hoc preparation did not credit its stable wrong value".into());
    }
    let mut prepared_before_transport = PreparedTopologyProbe::new(expected);
    if prepared_before_transport.observe(stable_wrong).is_ok()
        || prepared_before_transport.committed
    {
        return Err("pre-transport expectation accepted a stable wrong observation".into());
    }
    Ok(())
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
    receipt_closure: PreparedObservationClosure,
    final_expected: CapturedPublicReadback,
    final_oracle: OracleDependencyGraph,
    last_transport_result: Option<CapturedTransportResult>,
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
        receipts.push(TopologyCaseExecution::start(case, program)?.execute()?);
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

impl<'a> TopologyCaseExecution<'a> {
    fn start(
        case: &'a MatrixCase,
        program: &'a ValidatedPublicProgram,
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
        let initial_status = scenario.status("P01").map_err(fixture)?;
        let pre_readback = captured_readback(&initial_status, &tasks)?;
        let bindings = captured_bindings(program, &pre_readback, &tasks, &label)?;
        let pre_oracle = oracle.clone();
        let (final_oracle, final_expected) =
            predicted_final_state(case, program, &tasks, &pre_oracle, &pre_readback)?;
        let oracle_expectation = PreparedObservationExpectation::current(case, &final_oracle);
        let mut receipt_closure = PreparedObservationClosure::new();
        receipt_closure
            .prepare_exact(
                program,
                &pre_oracle,
                oracle_expectation,
                &bindings,
                pre_readback.clone(),
                final_expected.clone(),
            )
            .map_err(|error| TopologyExecutionError::Receipt(format!("{error:?}")))?;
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
            receipt_closure,
            final_expected,
            final_oracle,
            last_transport_result: None,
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
                self.prepare_expected_checkpoint("implementation")?;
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
        let observed_post = self.checkpoint("final prepared topology")?;
        if self.oracle != self.final_oracle || self.expected_readback != self.final_expected {
            return Err(TopologyExecutionError::Oracle(
                "executed topology model diverged from its pre-transport final expectation".into(),
            ));
        }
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
        let repeated_status = self.scenario.status("P01").map_err(fixture)?;
        let repeated_post = captured_readback(&repeated_status, &self.tasks)?;
        if repeated_post != self.final_expected {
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
        self.scenario.finish().map_err(fixture)?;
        let evidence = ObservationEvidence {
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
                spawned_processes: 0,
                database_residue: 0,
            },
        };
        let receipt = self
            .receipt_closure
            .observe(evidence.clone())
            .cloned()
            .map_err(|error| TopologyExecutionError::Receipt(format!("{error:?}")))?;
        if self.receipt_closure.observe(evidence) != Err(ObservationError::SecondCommit)
            || self.receipt_closure.committed_receipt() != Some(&receipt)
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
        let status = self.scenario.status("P01").map_err(fixture)?;
        let readback = captured_readback(&status, &self.tasks)?;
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

    fn reserve_expected_implementation(&mut self) -> Result<Action, TopologyExecutionError> {
        let expected = self
            .oracle
            .eligible_tasks()
            .into_iter()
            .next()
            .ok_or_else(|| TopologyExecutionError::Oracle("no eligible task".into()))?;
        let expected_path = self.tasks.path(expected)?.to_owned();
        self.reserved.insert(expected);
        self.prepare_expected_checkpoint("implementation")?;
        let action = self.scenario.next("P01").map_err(fixture)?;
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
        self.last_transport_result = Some(captured_action_result(
            PublicOperation::CoordinatorNext,
            "P01",
            &action,
        )?);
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
        let prompt = self.scenario.prompt(&worker).map_err(fixture)?;
        require_structured_success(&prompt, PublicOperation::CoordinatorPrompt)?;
        let task_name = worker.path.rsplit('/').next().unwrap_or("task");
        let relative = Path::new("tests")
            .join("conformance-fixture")
            .join(format!("{}-{task_name}.txt", self.case.id().as_str()));
        self.scenario
            .commit_implementation(
                &relative,
                &format!("{} implementation\n", self.case.id().as_str()),
                &format!("implement {} {task_name}", self.case.id().as_str()),
            )
            .map_err(fixture)?;
        let verification = self.scenario.verify(&worker).map_err(fixture)?;
        require_structured_success(&verification, PublicOperation::CoordinatorVerify)?;
        self.oracle
            .accept_implementation(task)
            .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
        self.reserved.remove(&task);
        self.prepare_expected_checkpoint("implementation")?;
        let completion = self
            .scenario
            .submit(&worker, "completed")
            .map_err(fixture)?;
        self.last_transport_result = Some(captured_success_result(
            PublicOperation::CoordinatorSubmit,
            "P01",
            &completion,
        )?);
        self.checkpoint("implementation completed before immediate review")?;

        self.prepare_expected_review_checkpoint(task, "checked_out")?;
        let review = self.scenario.next("P01").map_err(fixture)?;
        require_action(&review, &worker.path, "reviewer", "review", "task_review")?;
        self.last_transport_result = Some(captured_action_result(
            PublicOperation::CoordinatorNext,
            "P01",
            &review,
        )?);
        self.checkpoint("immediate review selection")?;
        let prompt = self.scenario.prompt(&review).map_err(fixture)?;
        require_structured_success(&prompt, PublicOperation::CoordinatorPrompt)?;
        let verification = self.scenario.verify(&review).map_err(fixture)?;
        require_structured_success(&verification, PublicOperation::CoordinatorVerify)?;
        self.prepare_expected_review_checkpoint(task, "pending")?;
        let review_completion = self
            .scenario
            .submit(&review, "completed")
            .map_err(fixture)?;
        self.last_transport_result = Some(captured_success_result(
            PublicOperation::CoordinatorSubmit,
            "P01",
            &review_completion,
        )?);
        let before_acceptance = self.oracle.eligible_tasks();
        self.checkpoint("immediate review completed but not accepted")?;
        let rejection = self
            .scenario
            .call_rejected("coordinator_next", json!({"path": "P01"}))
            .map_err(fixture)?;
        if rejection.structured_tool_failure().is_err() {
            return Err(TopologyExecutionError::PublicReadback(
                "completed immediate review did not return a typed rejection".into(),
            ));
        }
        if self.oracle.eligible_tasks() != before_acceptance {
            return Err(TopologyExecutionError::Oracle(
                "rejected selection changed oracle readiness".into(),
            ));
        }
        self.oracle
            .accept_immediate_review(task)
            .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
        self.prepare_expected_checkpoint("implementation")?;
        let review_acceptance = self.scenario.submit(&review, "accepted").map_err(fixture)?;
        self.last_transport_result = Some(captured_success_result(
            PublicOperation::CoordinatorSubmit,
            "P01",
            &review_acceptance,
        )?);
        self.checkpoint("accepted immediate review releases dependents")?;
        Ok(())
    }

    fn prepare_expected_review_checkpoint(
        &mut self,
        task: TaskIdentity,
        state: &str,
    ) -> Result<(), TopologyExecutionError> {
        self.prepare_expected_checkpoint("implementation")?;
        self.expected_readback
            .state
            .immediate_review_lifecycle
            .insert(task, state.to_owned());
        Ok(())
    }
}

fn predicted_final_state(
    case: &MatrixCase,
    program: &ValidatedPublicProgram,
    tasks: &TopologyTasks,
    pre_oracle: &OracleDependencyGraph,
    pre_readback: &CapturedPublicReadback,
) -> Result<(OracleDependencyGraph, CapturedPublicReadback), TopologyExecutionError> {
    let mut oracle = pre_oracle.clone();
    let mut readback = pre_readback.clone();
    let mut reserved = BTreeSet::new();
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
            synchronize_expected_readback(
                &mut readback,
                tasks,
                &oracle,
                &reserved,
                "implementation",
            )?;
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
        reserved.insert(task);
        synchronize_expected_readback(&mut readback, tasks, &oracle, &reserved, "implementation")?;
        oracle
            .accept_implementation(task)
            .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
        reserved.remove(&task);
        synchronize_expected_readback(
            &mut readback,
            tasks,
            &oracle,
            &reserved,
            "immediate_review",
        )?;
        synchronize_expected_readback(
            &mut readback,
            tasks,
            &oracle,
            &reserved,
            "immediate_review",
        )?;
        synchronize_expected_readback(
            &mut readback,
            tasks,
            &oracle,
            &reserved,
            "immediate_review",
        )?;
        oracle
            .accept_immediate_review(task)
            .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
        synchronize_expected_readback(&mut readback, tasks, &oracle, &reserved, "implementation")?;
    }
    if accepted == 0 {
        let task =
            oracle.eligible_tasks().into_iter().next().ok_or_else(|| {
                TopologyExecutionError::Oracle("no predicted eligible task".into())
            })?;
        reserved.insert(task);
        synchronize_expected_readback(&mut readback, tasks, &oracle, &reserved, "implementation")?;
    }
    synchronize_expected_readback(&mut readback, tasks, &oracle, &reserved, "implementation")?;
    if case.id() != program.case_id() {
        return Err(TopologyExecutionError::Program(
            "prediction case/program mismatch".into(),
        ));
    }
    Ok((oracle, readback))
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
        let (task_state, review_state, action_state, has_gate, context_digest) = match readiness {
            TaskReadiness::Eligible | TaskReadiness::Blocked if is_reserved => (
                "checked_out",
                "not_started",
                "reserved",
                false,
                "assignment-context",
            ),
            TaskReadiness::Eligible | TaskReadiness::Blocked => (
                "pending",
                "not_started",
                "pending",
                false,
                "accepted-context",
            ),
            TaskReadiness::AwaitingImmediateReview => (
                "completed",
                "pending",
                "accepted",
                true,
                "assignment-context",
            ),
            TaskReadiness::Complete => (
                "accepted",
                "accepted",
                "accepted",
                true,
                "assignment-context",
            ),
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
        assignment.context_digest = context_digest.to_owned();
        assignment.dependencies = dependency_paths;
        assignment.reservation_owner = is_reserved.then(|| CLIENT.into());
        assignment.persisted_gate_digest = has_gate.then(|| "persisted-gate".into());
        if has_gate {
            readback
                .state
                .evidence_digests
                .insert(task, "persisted-gate".into());
        }
    }
    Ok(())
}

fn expected_success_result(operation: PublicOperation, target: &str) -> CapturedTransportResult {
    CapturedTransportResult {
        operation_names: vec![operation.tool().to_owned()],
        target: target.to_owned(),
        class: PublicResultClass::Success,
    }
}

fn captured_success_result(
    operation: PublicOperation,
    target: &str,
    response: &Value,
) -> Result<CapturedTransportResult, TopologyExecutionError> {
    require_structured_success(response, operation)?;
    Ok(expected_success_result(operation, target))
}

fn captured_action_result(
    operation: PublicOperation,
    target: &str,
    action: &Action,
) -> Result<CapturedTransportResult, TopologyExecutionError> {
    if action.path.is_empty()
        || action.role.is_empty()
        || action.action.is_empty()
        || action.stage.is_empty()
    {
        return Err(TopologyExecutionError::PublicReadback(format!(
            "{} success omitted its assignment envelope",
            operation.tool()
        )));
    }
    Ok(expected_success_result(operation, target))
}

fn require_structured_success(
    response: &Value,
    operation: PublicOperation,
) -> Result<(), TopologyExecutionError> {
    response.get("structuredContent").ok_or_else(|| {
        TopologyExecutionError::PublicReadback(format!(
            "{} success omitted structuredContent",
            operation.tool()
        ))
    })?;
    Ok(())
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
    let status = scenario.status("P01").map_err(fixture)?;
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
    captured_success_result(PublicOperation::CoordinatorEdit, "P01", &response)
}

fn captured_bindings(
    program: &ValidatedPublicProgram,
    pre: &CapturedPublicReadback,
    tasks: &TopologyTasks,
    label: &str,
) -> Result<CapturedBindings, TopologyExecutionError> {
    let accepted = pre.state.planning.accepted_snapshot.clone();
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
            (
                CaptureSlot::Assignment,
                CapturedValue::Text("public-assignment".into()),
            ),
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
            .map(|state| match state {
                "completed" => "pending",
                other => other,
            })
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
        let context_digest = if context_digest == accepted_snapshot {
            "accepted-context"
        } else {
            "assignment-context"
        }
        .to_owned();
        let normalized_action_state = match implementation_state.as_str() {
            "pending" | "returned" => "pending",
            "checked_out" => "reserved",
            "completed" | "accepted" => "accepted",
            state => {
                return Err(TopologyExecutionError::PublicReadback(format!(
                    "unsupported implementation state {state}"
                )));
            }
        };
        let reservation_active = implement
            .pointer("/reservation/active")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if reservation_active {
            reservations.insert(task);
        }
        let gate_digest = implement
            .pointer("/persisted_gate/bundle_digest")
            .and_then(Value::as_str)
            .map(|_| "persisted-gate".to_owned());
        if gate_digest.is_some() {
            evidence_digests.insert(task, "persisted-gate".into());
        }
        assignments.insert(
            task,
            CapturedAssignmentState {
                assignment: format!("{path}:g{generation}"),
                generation,
                context_key: accepted_snapshot.clone(),
                context_digest,
                role: required_field_str(implement, "role")?.to_owned(),
                action: required_field_str(implement, "action")?.to_owned(),
                stage: required_field_str(implement, "stage")?.to_owned(),
                state: normalized_action_state.into(),
                dependencies: dependency_paths,
                reservation_owner: reservation_active.then(|| CLIENT.into()),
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
    let commits = scope
        .pointer("/git_evidence/direct/commits")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|commit| {
            commit
                .get("commit_id")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .collect();
    let spans = scope
        .pointer("/git_evidence/direct/spans")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|span| {
            span.get("head_commit")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .collect();
    let repository_head = assignments
        .values()
        .filter_map(|_| {
            scope
                .pointer("/git_evidence/direct/spans/0/head_commit")
                .and_then(Value::as_str)
        })
        .next()
        .unwrap_or("none")
        .to_owned();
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
            lifecycle_revision: 0,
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
                status_digest: "normalized-public-status".into(),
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
