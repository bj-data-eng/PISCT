use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    ffi::OsStr,
    fmt,
    path::{Path, PathBuf},
};

use serde_json::{Value, json};

use super::{
    Action, EXPECTED_TOOLS, LifecycleScenario,
    error::{FailureClass, HarnessError},
};

pub(super) const GENERATED_SCENARIO_ID: &str = "generated-lifecycle-model";
pub(super) const GENERATED_SEED: &str = "5040342d47454e32";
const SEED_VARIABLE: &str = "PISCT_CONFORMANCE_GENERATED_SEED";
const PREFIX_VARIABLE: &str = "PISCT_CONFORMANCE_GENERATED_PREFIX";
const MAXIMUM_PROGRAMS: usize = 64;
const RERUN: &str = "PISCT_CONFORMANCE_SCENARIO=generated-lifecycle-model \
cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum TaskTopology {
    Independent,
    Dependent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum ReviewLevel {
    Planning,
    Task,
    Cycle,
    Initiative,
    Project,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum TerminalAxis {
    Complete,
    BlockWorker,
    ReturnWorker,
    Changes(ReviewLevel),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum RetryAxis {
    Exact,
    Changed,
    Stale,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum AuthorityAxis {
    CrossWorkspace,
    WrongActor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum ProgramDomain {
    Workflow,
    Retry,
    Sequence,
    Authority,
    Publication,
    PublicOperations,
}

/// Declarative dimensions from which bounded lifecycle programs are compiled.
/// `None` means that an axis is inapplicable to this domain, not a default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct SemanticAxes {
    domain: ProgramDomain,
    topology: Option<TaskTopology>,
    terminal: Option<TerminalAxis>,
    retry: Option<RetryAxis>,
    restart: Option<bool>,
    purge: Option<bool>,
    authority: Option<AuthorityAxis>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum ActionSlot {
    Planning,
    FirstWorker,
    FirstTaskReview,
    SecondWorker,
    SecondTaskReview,
    Boundary(ReviewLevel),
    Generation,
    Publication,
    RetryWorker,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Decision {
    Accepted,
    ChangesRequested,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WorkerDisposition {
    Completed,
    Blocked,
    Returned,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Concern {
    Workspace,
    Scope,
    ReviewRecords,
    Recovery,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MachineState {
    Fresh,
    PlanningReview,
    WorkReady,
    Worker(ActionSlot),
    TaskReview(ActionSlot),
    Boundary(ReviewLevel),
    CycleClosure,
    Sprawl,
    Finalization,
    Generation,
    Publication,
    SequenceReady,
    SequenceMaterialized,
    AuthorityReady,
    PublicSurfaceReady,
    Terminal,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum GeneratedOperation {
    BootstrapImported {
        topology: TaskTopology,
    },
    DecideReview {
        slot: ActionSlot,
        level: ReviewLevel,
        decision: Decision,
    },
    InspectTopology(TaskTopology),
    CheckoutWorker {
        slot: ActionSlot,
    },
    ApplyWorkerDisposition {
        slot: ActionSlot,
        disposition: WorkerDisposition,
        suffix: &'static str,
    },
    CheckoutTaskReview {
        slot: ActionSlot,
    },
    CheckoutBoundary(ReviewLevel),
    CompleteCycleClosure,
    CompleteSprawl,
    CompleteProjectFinalization,
    CheckoutGeneration,
    ObserveConcern(Concern),
    ExerciseRetry(RetryAxis),
    BootstrapSequence,
    ExerciseMaterialization,
    RestartAndReadback,
    PurgeAndReadback,
    BootstrapAuthority,
    ExerciseAuthority(AuthorityAxis),
    BootstrapPublication,
    ExercisePublication,
    BootstrapPublicSurface,
    TracePublicOperation(&'static str),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct GeneratedStep {
    precondition: MachineState,
    operation: GeneratedOperation,
    postcondition: MachineState,
}

impl GeneratedStep {
    const fn new(
        precondition: MachineState,
        operation: GeneratedOperation,
        postcondition: MachineState,
    ) -> Self {
        Self {
            precondition,
            operation,
            postcondition,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct GeneratedProgram {
    ordinal: usize,
    id: String,
    axes: SemanticAxes,
    steps: Vec<GeneratedStep>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum SemanticFact {
    EligibleTasks(Vec<String>),
    ReviewAccepted(ReviewLevel),
    ReviewChangesRequested(ReviewLevel),
    CyclePublicationCompleted,
    CycleCleanupCompleted,
    SprawlCompleted,
    ProjectFinalizationCompleted,
    AssignmentBlocked,
    AssignmentReturned,
    AssignmentCompleted,
    ExactReceiptReplay,
    ChangedReceiptRejected,
    StaleGuardRejected,
    StatusConcern(Concern),
    AvailableCycles(Vec<String>),
    CycleMaterialized(String),
    MaterializationReplay,
    StaleMaterializationRejected,
    RestartPreservedStatus,
    WorkspacePurged,
    CrossWorkspaceRejected,
    WrongActorRejected,
    PublicationPrepared,
    PublicationAttested,
    PublicationCompleted,
    CommitMessageRejected,
}

#[derive(Debug, Default)]
struct CaseObservation {
    facts: BTreeSet<SemanticFact>,
}

impl CaseObservation {
    fn record(&mut self, fact: SemanticFact) {
        self.facts.insert(fact);
    }
}

#[derive(Debug, Clone, Copy)]
struct ContractPredicate {
    contract: &'static str,
    holds: fn(&BTreeSet<SemanticFact>) -> bool,
}

const CONTRACT_PREDICATES: &[ContractPredicate] = &[
    ContractPredicate {
        contract: "inspection exposes both independent tasks and gates a dependent successor",
        holds: |facts| {
            facts.contains(&SemanticFact::EligibleTasks(vec![
                "P01/I01/S01/C01/T01".into(),
                "P01/I01/S01/C01/T02".into(),
            ])) && facts.contains(&SemanticFact::EligibleTasks(vec![
                "P01/I01/S01/C01/T01".into(),
            ]))
        },
    },
    ContractPredicate {
        contract: "T/C/I/P clean and changes-requested decisions are observable; S is never a review level",
        holds: |facts| {
            [
                ReviewLevel::Task,
                ReviewLevel::Cycle,
                ReviewLevel::Initiative,
                ReviewLevel::Project,
            ]
            .into_iter()
            .all(|level| {
                facts.contains(&SemanticFact::ReviewAccepted(level))
                    && facts.contains(&SemanticFact::ReviewChangesRequested(level))
            })
        },
    },
    ContractPredicate {
        contract: "P13 closure orders cycle publication and cleanup before sprawl and project finalization",
        holds: |facts| {
            facts.contains(&SemanticFact::CyclePublicationCompleted)
                && facts.contains(&SemanticFact::CycleCleanupCompleted)
                && facts.contains(&SemanticFact::SprawlCompleted)
                && facts.contains(&SemanticFact::ProjectFinalizationCompleted)
        },
    },
    ContractPredicate {
        contract: "blocked, returned, and completed assignments have receipt-backed readback",
        holds: |facts| {
            facts.contains(&SemanticFact::AssignmentBlocked)
                && facts.contains(&SemanticFact::AssignmentReturned)
                && facts.contains(&SemanticFact::AssignmentCompleted)
        },
    },
    ContractPredicate {
        contract: "receipt identity partitions exact, changed, and stale requests",
        holds: |facts| {
            facts.contains(&SemanticFact::ExactReceiptReplay)
                && facts.contains(&SemanticFact::ChangedReceiptRejected)
                && facts.contains(&SemanticFact::StaleGuardRejected)
        },
    },
    ContractPredicate {
        contract: "each status concern is parsed through its public representation",
        holds: |facts| {
            [
                Concern::Workspace,
                Concern::Scope,
                Concern::ReviewRecords,
                Concern::Recovery,
            ]
            .into_iter()
            .all(|concern| facts.contains(&SemanticFact::StatusConcern(concern)))
        },
    },
    ContractPredicate {
        contract: "reviewed cycles materialize once, replay exactly, and reject stale authority",
        holds: |facts| {
            facts.iter().any(
                |fact| matches!(fact, SemanticFact::AvailableCycles(paths) if paths.len() == 2),
            ) && facts
                .iter()
                .any(|fact| matches!(fact, SemanticFact::CycleMaterialized(_)))
                && facts.contains(&SemanticFact::MaterializationReplay)
                && facts.contains(&SemanticFact::StaleMaterializationRejected)
        },
    },
    ContractPredicate {
        contract: "restart preserves public state and purge removes the workspace",
        holds: |facts| {
            facts.contains(&SemanticFact::RestartPreservedStatus)
                && facts.contains(&SemanticFact::WorkspacePurged)
        },
    },
    ContractPredicate {
        contract: "workspace provenance and action authorization reject the wrong authority without writes",
        holds: |facts| {
            facts.contains(&SemanticFact::CrossWorkspaceRejected)
                && facts.contains(&SemanticFact::WrongActorRejected)
        },
    },
    ContractPredicate {
        contract: "publication preparation, attestation, and completion are receipt/readback backed",
        holds: |facts| {
            facts.contains(&SemanticFact::PublicationPrepared)
                && facts.contains(&SemanticFact::PublicationAttested)
                && facts.contains(&SemanticFact::PublicationCompleted)
        },
    },
    ContractPredicate {
        contract: "stateless commit validation is parsed from its concise public result",
        holds: |facts| facts.contains(&SemanticFact::CommitMessageRejected),
    },
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct GeneratedRunSuccess {
    executed_cases: usize,
}

impl GeneratedRunSuccess {
    pub(super) const fn executed_cases(&self) -> usize {
        self.executed_cases
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum GeneratedRunError {
    PartialFilter,
    NonUnicodeSeed,
    NonUnicodePrefix,
    UnknownSeed,
    InvalidPrefix,
    PrefixOverBound {
        maximum: usize,
    },
    GeneratorBound {
        maximum: usize,
        observed: usize,
    },
    Case {
        ordinal: usize,
        id: String,
        axes: String,
        detail: String,
    },
    Coverage(String),
}

impl fmt::Display for GeneratedRunError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PartialFilter => write!(
                formatter,
                "{SEED_VARIABLE} and {PREFIX_VARIABLE} must be both absent or both present"
            ),
            Self::NonUnicodeSeed => write!(formatter, "{SEED_VARIABLE} is not valid Unicode"),
            Self::NonUnicodePrefix => {
                write!(formatter, "{PREFIX_VARIABLE} is not valid Unicode")
            }
            Self::UnknownSeed => write!(formatter, "{SEED_VARIABLE} must equal {GENERATED_SEED}"),
            Self::InvalidPrefix => write!(
                formatter,
                "{PREFIX_VARIABLE} must be canonical positive decimal"
            ),
            Self::PrefixOverBound { maximum } => write!(
                formatter,
                "{PREFIX_VARIABLE} exceeds generated-program bound {maximum}"
            ),
            Self::GeneratorBound { maximum, observed } => write!(
                formatter,
                "semantic-axis generator produced {observed} programs above bound {maximum}"
            ),
            Self::Case {
                ordinal,
                id,
                axes,
                detail,
            } => write!(
                formatter,
                "generated v8 program {ordinal} {id} axes={axes} failed; minimal_prefix={ordinal}; \
                 {detail}; rerun={}",
                rerun_command(*ordinal)
            ),
            Self::Coverage(detail) => {
                write!(
                    formatter,
                    "generated v8 semantic contracts did not close: {detail}"
                )
            }
        }
    }
}

pub(super) fn rerun_command(prefix: usize) -> String {
    format!(
        "PISCT_CONFORMANCE_SCENARIO={GENERATED_SCENARIO_ID} \
         {SEED_VARIABLE}={GENERATED_SEED} {PREFIX_VARIABLE}={prefix} \
         cargo test --offline --locked --test mcp_conformance comprehensive \
         -- --ignored --exact --nocapture"
    )
}

pub(super) fn run_from_environment() -> Result<GeneratedRunSuccess, GeneratedRunError> {
    let programs = generate_programs()?;
    let prefix = selected_prefix(
        env::var_os(SEED_VARIABLE).as_deref(),
        env::var_os(PREFIX_VARIABLE).as_deref(),
        programs.len(),
    )?;
    let mut observed = BTreeSet::new();
    for program in programs.iter().take(prefix) {
        let observation = execute_program(program).map_err(|detail| GeneratedRunError::Case {
            ordinal: program.ordinal,
            id: program.id.clone(),
            axes: format!("{:?}", program.axes),
            detail,
        })?;
        observed.extend(observation.facts);
        eprintln!(
            "GENERATED_V8_PROGRAM ordinal={} id={} axes={:?} steps={}",
            program.ordinal,
            program.id,
            program.axes,
            program.steps.len()
        );
    }
    if prefix == programs.len() {
        close_coverage(&observed)?;
    }
    Ok(GeneratedRunSuccess {
        executed_cases: prefix,
    })
}

fn generate_programs() -> Result<Vec<GeneratedProgram>, GeneratedRunError> {
    let mut axes = Vec::new();
    for topology in [TaskTopology::Independent, TaskTopology::Dependent] {
        for terminal in [
            TerminalAxis::Complete,
            TerminalAxis::BlockWorker,
            TerminalAxis::ReturnWorker,
            TerminalAxis::Changes(ReviewLevel::Planning),
            TerminalAxis::Changes(ReviewLevel::Task),
            TerminalAxis::Changes(ReviewLevel::Cycle),
            TerminalAxis::Changes(ReviewLevel::Initiative),
            TerminalAxis::Changes(ReviewLevel::Project),
        ] {
            axes.push(SemanticAxes {
                domain: ProgramDomain::Workflow,
                topology: Some(topology),
                terminal: Some(terminal),
                retry: None,
                restart: None,
                purge: None,
                authority: None,
            });
        }
    }
    for topology in [TaskTopology::Independent, TaskTopology::Dependent] {
        for retry in [RetryAxis::Exact, RetryAxis::Changed, RetryAxis::Stale] {
            axes.push(SemanticAxes {
                domain: ProgramDomain::Retry,
                topology: Some(topology),
                terminal: None,
                retry: Some(retry),
                restart: None,
                purge: None,
                authority: None,
            });
        }
    }
    for restart in [false, true] {
        for purge in [false, true] {
            axes.push(SemanticAxes {
                domain: ProgramDomain::Sequence,
                topology: None,
                terminal: None,
                retry: None,
                restart: Some(restart),
                purge: Some(purge),
                authority: None,
            });
        }
    }
    for authority in [AuthorityAxis::CrossWorkspace, AuthorityAxis::WrongActor] {
        axes.push(SemanticAxes {
            domain: ProgramDomain::Authority,
            topology: None,
            terminal: None,
            retry: None,
            restart: None,
            purge: None,
            authority: Some(authority),
        });
    }
    for domain in [ProgramDomain::Publication, ProgramDomain::PublicOperations] {
        axes.push(SemanticAxes {
            domain,
            topology: None,
            terminal: None,
            retry: None,
            restart: None,
            purge: None,
            authority: None,
        });
    }
    if axes.len() > MAXIMUM_PROGRAMS {
        return Err(GeneratedRunError::GeneratorBound {
            maximum: MAXIMUM_PROGRAMS,
            observed: axes.len(),
        });
    }
    axes.sort_by_key(|axis| (stable_rank(&format!("{axis:?}")), *axis));
    axes.into_iter()
        .enumerate()
        .map(|(index, axes)| {
            Ok(GeneratedProgram {
                ordinal: index + 1,
                id: format!("{:02}-{}", index + 1, axes_id(axes)),
                axes,
                steps: compile_steps(axes)?,
            })
        })
        .collect()
}

fn stable_rank(value: &str) -> u64 {
    GENERATED_SEED
        .bytes()
        .chain(value.bytes())
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
        })
}

fn axes_id(axes: SemanticAxes) -> String {
    format!("{:?}-{axes:?}", axes.domain)
        .to_ascii_lowercase()
        .replace([' ', '{', '}', '(', ')', ',', ':'], "-")
        .split('-')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

fn compile_steps(axes: SemanticAxes) -> Result<Vec<GeneratedStep>, GeneratedRunError> {
    let step = GeneratedStep::new;
    let steps = match axes.domain {
        ProgramDomain::Workflow => {
            let topology = axes.topology.expect("workflow topology axis");
            let terminal = axes.terminal.expect("workflow terminal axis");
            let mut steps = vec![step(
                MachineState::Fresh,
                GeneratedOperation::BootstrapImported { topology },
                MachineState::PlanningReview,
            )];
            if terminal == TerminalAxis::Changes(ReviewLevel::Planning) {
                steps.push(step(
                    MachineState::PlanningReview,
                    GeneratedOperation::DecideReview {
                        slot: ActionSlot::Planning,
                        level: ReviewLevel::Planning,
                        decision: Decision::ChangesRequested,
                    },
                    MachineState::Terminal,
                ));
                return Ok(steps);
            }
            steps.extend([
                step(
                    MachineState::PlanningReview,
                    GeneratedOperation::DecideReview {
                        slot: ActionSlot::Planning,
                        level: ReviewLevel::Planning,
                        decision: Decision::Accepted,
                    },
                    MachineState::WorkReady,
                ),
                step(
                    MachineState::WorkReady,
                    GeneratedOperation::InspectTopology(topology),
                    MachineState::WorkReady,
                ),
                step(
                    MachineState::WorkReady,
                    GeneratedOperation::CheckoutWorker {
                        slot: ActionSlot::FirstWorker,
                    },
                    MachineState::Worker(ActionSlot::FirstWorker),
                ),
            ]);
            match terminal {
                TerminalAxis::BlockWorker | TerminalAxis::ReturnWorker => {
                    let disposition = if terminal == TerminalAxis::BlockWorker {
                        WorkerDisposition::Blocked
                    } else {
                        WorkerDisposition::Returned
                    };
                    steps.push(step(
                        MachineState::Worker(ActionSlot::FirstWorker),
                        GeneratedOperation::ApplyWorkerDisposition {
                            slot: ActionSlot::FirstWorker,
                            disposition,
                            suffix: "first",
                        },
                        MachineState::Terminal,
                    ));
                    return Ok(steps);
                }
                _ => {}
            }
            steps.extend([
                step(
                    MachineState::Worker(ActionSlot::FirstWorker),
                    GeneratedOperation::ApplyWorkerDisposition {
                        slot: ActionSlot::FirstWorker,
                        disposition: WorkerDisposition::Completed,
                        suffix: "first",
                    },
                    MachineState::TaskReview(ActionSlot::FirstTaskReview),
                ),
                step(
                    MachineState::TaskReview(ActionSlot::FirstTaskReview),
                    GeneratedOperation::CheckoutTaskReview {
                        slot: ActionSlot::FirstTaskReview,
                    },
                    MachineState::TaskReview(ActionSlot::FirstTaskReview),
                ),
                step(
                    MachineState::TaskReview(ActionSlot::FirstTaskReview),
                    GeneratedOperation::DecideReview {
                        slot: ActionSlot::FirstTaskReview,
                        level: ReviewLevel::Task,
                        decision: Decision::Accepted,
                    },
                    MachineState::WorkReady,
                ),
                step(
                    MachineState::WorkReady,
                    GeneratedOperation::CheckoutWorker {
                        slot: ActionSlot::SecondWorker,
                    },
                    MachineState::Worker(ActionSlot::SecondWorker),
                ),
                step(
                    MachineState::Worker(ActionSlot::SecondWorker),
                    GeneratedOperation::ApplyWorkerDisposition {
                        slot: ActionSlot::SecondWorker,
                        disposition: WorkerDisposition::Completed,
                        suffix: "second",
                    },
                    MachineState::TaskReview(ActionSlot::SecondTaskReview),
                ),
                step(
                    MachineState::TaskReview(ActionSlot::SecondTaskReview),
                    GeneratedOperation::CheckoutTaskReview {
                        slot: ActionSlot::SecondTaskReview,
                    },
                    MachineState::TaskReview(ActionSlot::SecondTaskReview),
                ),
            ]);
            if terminal == TerminalAxis::Changes(ReviewLevel::Task) {
                steps.push(step(
                    MachineState::TaskReview(ActionSlot::SecondTaskReview),
                    GeneratedOperation::DecideReview {
                        slot: ActionSlot::SecondTaskReview,
                        level: ReviewLevel::Task,
                        decision: Decision::ChangesRequested,
                    },
                    MachineState::Terminal,
                ));
                return Ok(steps);
            }
            steps.push(step(
                MachineState::TaskReview(ActionSlot::SecondTaskReview),
                GeneratedOperation::DecideReview {
                    slot: ActionSlot::SecondTaskReview,
                    level: ReviewLevel::Task,
                    decision: Decision::Accepted,
                },
                MachineState::Boundary(ReviewLevel::Cycle),
            ));
            steps.push(step(
                MachineState::Boundary(ReviewLevel::Cycle),
                GeneratedOperation::CheckoutBoundary(ReviewLevel::Cycle),
                MachineState::Boundary(ReviewLevel::Cycle),
            ));
            let cycle_changes = terminal == TerminalAxis::Changes(ReviewLevel::Cycle);
            steps.push(step(
                MachineState::Boundary(ReviewLevel::Cycle),
                GeneratedOperation::DecideReview {
                    slot: ActionSlot::Boundary(ReviewLevel::Cycle),
                    level: ReviewLevel::Cycle,
                    decision: if cycle_changes {
                        Decision::ChangesRequested
                    } else {
                        Decision::Accepted
                    },
                },
                if cycle_changes {
                    MachineState::Terminal
                } else {
                    MachineState::CycleClosure
                },
            ));
            if cycle_changes {
                return Ok(steps);
            }
            steps.extend([
                step(
                    MachineState::CycleClosure,
                    GeneratedOperation::CompleteCycleClosure,
                    MachineState::Boundary(ReviewLevel::Initiative),
                ),
                step(
                    MachineState::Boundary(ReviewLevel::Initiative),
                    GeneratedOperation::CheckoutBoundary(ReviewLevel::Initiative),
                    MachineState::Boundary(ReviewLevel::Initiative),
                ),
            ]);
            let initiative_changes = terminal == TerminalAxis::Changes(ReviewLevel::Initiative);
            steps.push(step(
                MachineState::Boundary(ReviewLevel::Initiative),
                GeneratedOperation::DecideReview {
                    slot: ActionSlot::Boundary(ReviewLevel::Initiative),
                    level: ReviewLevel::Initiative,
                    decision: if initiative_changes {
                        Decision::ChangesRequested
                    } else {
                        Decision::Accepted
                    },
                },
                if initiative_changes {
                    MachineState::Terminal
                } else {
                    MachineState::Sprawl
                },
            ));
            if initiative_changes {
                return Ok(steps);
            }
            steps.extend([
                step(
                    MachineState::Sprawl,
                    GeneratedOperation::CompleteSprawl,
                    MachineState::Finalization,
                ),
                step(
                    MachineState::Finalization,
                    GeneratedOperation::CompleteProjectFinalization,
                    MachineState::Boundary(ReviewLevel::Project),
                ),
                step(
                    MachineState::Boundary(ReviewLevel::Project),
                    GeneratedOperation::CheckoutBoundary(ReviewLevel::Project),
                    MachineState::Boundary(ReviewLevel::Project),
                ),
            ]);
            let project_changes = terminal == TerminalAxis::Changes(ReviewLevel::Project);
            steps.push(step(
                MachineState::Boundary(ReviewLevel::Project),
                GeneratedOperation::DecideReview {
                    slot: ActionSlot::Boundary(ReviewLevel::Project),
                    level: ReviewLevel::Project,
                    decision: if project_changes {
                        Decision::ChangesRequested
                    } else {
                        Decision::Accepted
                    },
                },
                if project_changes {
                    MachineState::Terminal
                } else {
                    MachineState::Generation
                },
            ));
            if project_changes {
                return Ok(steps);
            }
            for concern in [
                Concern::Workspace,
                Concern::Scope,
                Concern::ReviewRecords,
                Concern::Recovery,
            ] {
                steps.push(step(
                    MachineState::Generation,
                    GeneratedOperation::ObserveConcern(concern),
                    MachineState::Generation,
                ));
            }
            steps.extend([
                step(
                    MachineState::Generation,
                    GeneratedOperation::CheckoutGeneration,
                    MachineState::Publication,
                ),
                step(
                    MachineState::Publication,
                    GeneratedOperation::ExercisePublication,
                    MachineState::Terminal,
                ),
            ]);
            steps
        }
        ProgramDomain::Retry => {
            let topology = axes.topology.expect("retry topology axis");
            vec![
                step(
                    MachineState::Fresh,
                    GeneratedOperation::BootstrapImported { topology },
                    MachineState::PlanningReview,
                ),
                step(
                    MachineState::PlanningReview,
                    GeneratedOperation::ExerciseRetry(axes.retry.expect("retry axis")),
                    MachineState::Terminal,
                ),
            ]
        }
        ProgramDomain::Sequence => {
            let mut steps = vec![
                step(
                    MachineState::Fresh,
                    GeneratedOperation::BootstrapSequence,
                    MachineState::SequenceReady,
                ),
                step(
                    MachineState::SequenceReady,
                    GeneratedOperation::ExerciseMaterialization,
                    MachineState::SequenceMaterialized,
                ),
            ];
            if axes.restart == Some(true) {
                steps.push(step(
                    MachineState::SequenceMaterialized,
                    GeneratedOperation::RestartAndReadback,
                    MachineState::SequenceMaterialized,
                ));
            }
            if axes.purge == Some(true) {
                steps.push(step(
                    MachineState::SequenceMaterialized,
                    GeneratedOperation::PurgeAndReadback,
                    MachineState::Terminal,
                ));
            }
            steps
        }
        ProgramDomain::Authority => vec![
            step(
                MachineState::Fresh,
                GeneratedOperation::BootstrapAuthority,
                MachineState::AuthorityReady,
            ),
            step(
                MachineState::AuthorityReady,
                GeneratedOperation::ExerciseAuthority(axes.authority.expect("authority axis")),
                MachineState::Terminal,
            ),
        ],
        ProgramDomain::Publication => vec![
            step(
                MachineState::Fresh,
                GeneratedOperation::BootstrapPublication,
                MachineState::Publication,
            ),
            step(
                MachineState::Publication,
                GeneratedOperation::ExercisePublication,
                MachineState::Terminal,
            ),
        ],
        ProgramDomain::PublicOperations => {
            let mut steps = vec![step(
                MachineState::Fresh,
                GeneratedOperation::BootstrapPublicSurface,
                MachineState::PublicSurfaceReady,
            )];
            steps.extend(EXPECTED_TOOLS.iter().map(|tool| {
                step(
                    MachineState::PublicSurfaceReady,
                    GeneratedOperation::TracePublicOperation(tool.name),
                    MachineState::PublicSurfaceReady,
                )
            }));
            steps
        }
    };
    Ok(steps)
}

fn selected_prefix(
    seed: Option<&OsStr>,
    prefix: Option<&OsStr>,
    maximum: usize,
) -> Result<usize, GeneratedRunError> {
    let (seed, prefix) = match (seed, prefix) {
        (None, None) => return Ok(maximum),
        (Some(seed), Some(prefix)) => (seed, prefix),
        _ => return Err(GeneratedRunError::PartialFilter),
    };
    if seed.to_str().ok_or(GeneratedRunError::NonUnicodeSeed)? != GENERATED_SEED {
        return Err(GeneratedRunError::UnknownSeed);
    }
    let prefix = prefix.to_str().ok_or(GeneratedRunError::NonUnicodePrefix)?;
    if prefix.is_empty()
        || prefix.starts_with(['+', '-', '0'])
        || !prefix.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err(GeneratedRunError::InvalidPrefix);
    }
    let prefix = prefix
        .parse::<usize>()
        .map_err(|_| GeneratedRunError::InvalidPrefix)?;
    if prefix > maximum {
        return Err(GeneratedRunError::PrefixOverBound { maximum });
    }
    Ok(prefix)
}

fn close_coverage(facts: &BTreeSet<SemanticFact>) -> Result<(), GeneratedRunError> {
    let missing = CONTRACT_PREDICATES
        .iter()
        .filter(|predicate| !(predicate.holds)(facts))
        .map(|predicate| predicate.contract)
        .collect::<Vec<_>>();
    if missing.is_empty() {
        Ok(())
    } else {
        Err(GeneratedRunError::Coverage(missing.join("; ")))
    }
}

struct Interpreter {
    scenario: LifecycleScenario,
    state: MachineState,
    topology: Option<TaskTopology>,
    actions: BTreeMap<ActionSlot, Action>,
    planning_sessions: BTreeMap<ActionSlot, PlanningSession>,
    paths: BTreeMap<&'static str, PathBuf>,
    observation: CaseObservation,
}

#[derive(Debug, Clone)]
struct PlanningSession {
    authorization: Value,
    repository_basis_digest: String,
}

fn execute_program(program: &GeneratedProgram) -> Result<CaseObservation, String> {
    let mut interpreter = Interpreter {
        scenario: LifecycleScenario::new(&format!("generated-v8-{}", program.id), RERUN)?,
        state: MachineState::Fresh,
        topology: program.axes.topology,
        actions: BTreeMap::new(),
        planning_sessions: BTreeMap::new(),
        paths: BTreeMap::new(),
        observation: CaseObservation::default(),
    };
    for (index, step) in program.steps.iter().enumerate() {
        if interpreter.state != step.precondition {
            return Err(interpreter.scenario.decorate(format!(
                "generated step {} {:?} requires {:?}, observed {:?}",
                index + 1,
                step.operation,
                step.precondition,
                interpreter.state
            )));
        }
        execute_operation(&mut interpreter, &step.operation)?;
        interpreter.state = step.postcondition;
    }
    let cleanup = interpreter.scenario.finish_with_cleanup_report()?;
    if cleanup.spawned_processes != 0 || cleanup.database_residue != 0 {
        return Err(format!("cleanup remained open: {cleanup:?}"));
    }
    Ok(interpreter.observation)
}

fn execute_operation(
    interpreter: &mut Interpreter,
    operation: &GeneratedOperation,
) -> Result<(), String> {
    let scenario = &mut interpreter.scenario;
    match operation {
        GeneratedOperation::BootstrapImported { topology } => {
            scenario.commit_implementation(
                Path::new("Cargo.toml"),
                "[package]\nname = \"generated-lifecycle\"\nversion = \"1.0.0\"\n",
                "test(conformance): establish generated lifecycle version",
            )?;
            scenario.install_strict_import_packet()?;
            let imported = scenario.call(
                "admin_import",
                json!({"project_folder":"plans/P01-imported-fixture","expected_workspace_cursor":0}),
            )?;
            require_structured_field(scenario, &imported, "/structuredContent/document_count", 6)?;
            let started = scenario.call("coordinator_start", json!({"path":"P01"}))?;
            require_structured_string(
                scenario,
                &started,
                "/structuredContent/operation",
                "coordinator_start",
            )?;
            let planning = scenario.next("P01")?;
            require_action(scenario, &planning, "reviewer", "review", "planning_review")?;
            scenario.prompt(&planning)?;
            scenario.verify(&planning)?;
            let accepted = scenario.submit(&planning, "accepted")?;
            validate_review_receipt(scenario, &accepted, ReviewLevel::Planning, "clean", 0)?;
            let planning_session = open_planning_session(scenario, "P01")?;
            scenario.call(
                "coordinator_edit",
                json!({
                    "path":"P01","expected_generation":0,
                    "planning_session":planning_session.authorization,
                    "document_operations":[{"operation":"insert","parent_section_id":null,
                        "ordinal":2,"heading":"Generated lifecycle coverage",
                        "body":"Exercise reviewed generation and publication.",
                        "section_kind":"acceptance"}],"dependency_operations":[]
                }),
            )?;
            scenario.publish_revision("P01", 1)?;
            if *topology == TaskTopology::Dependent {
                let edited = scenario.call(
                    "coordinator_edit",
                    json!({
                        "path":"P01/I01/S01","expected_generation":0,
                        "planning_session":planning_session.authorization,
                        "document_operations":[{"operation":"insert","parent_section_id":null,
                            "ordinal":2,"heading":"Dependencies","body":"T01 -> T02",
                            "section_kind":"dependency"}],"dependency_operations":[]
                    }),
                )?;
                require_structured_string(
                    scenario,
                    &edited,
                    "/structuredContent/path",
                    "P01/I01/S01",
                )?;
                scenario.publish_revision("P01/I01/S01", 1)?;
            }
            let sequence_revision = if *topology == TaskTopology::Dependent {
                "P01/I01/S01/V02"
            } else {
                "P01/I01/S01/V01"
            };
            scenario.call(
                "coordinator_publish",
                json!({"command":{
                    "operation":"planning_snapshot","path":"P01",
                    "session_id":planning_session.authorization["session_id"],
                    "generation":planning_session.authorization["generation"],
                    "context_digest":planning_session.authorization["context_digest"],
                    "repository_basis_digest":planning_session.repository_basis_digest,
                    "revisions":["P01/V02","P01/I01/V01",sequence_revision,
                        "P01/I01/S01/C01/V01","P01/I01/S01/C01/T01/V01",
                    "P01/I01/S01/C01/T02/V01"]
                }}),
            )?;
            let planning = scenario.next("P01")?;
            require_action(scenario, &planning, "reviewer", "review", "planning_review")?;
            interpreter.actions.insert(ActionSlot::Planning, planning);
        }
        GeneratedOperation::DecideReview {
            slot,
            level,
            decision,
        } => {
            let action = interpreter
                .actions
                .get(slot)
                .cloned()
                .ok_or_else(|| scenario.decorate(format!("missing action slot {slot:?}")))?;
            let prompt = scenario.prompt(&action)?;
            match decision {
                Decision::Accepted => {
                    let verified = scenario.verify(&action)?;
                    require_verification_result(scenario, &verified)?;
                    let submitted = scenario.submit(&action, "accepted")?;
                    validate_review_receipt(scenario, &submitted, *level, "clean", 0)?;
                    let status = scenario.call(
                        "coordinator_status",
                        json!({"concern":"scope","path":"P01"}),
                    )?;
                    require_concise_contains(scenario, &status, "clean_evidence=")?;
                    interpreter
                        .observation
                        .record(SemanticFact::ReviewAccepted(*level));
                }
                Decision::ChangesRequested => {
                    let (report, expected_target) =
                        changes_report(scenario, &action, &prompt, &interpreter.actions)?;
                    let record = scenario.submit_review_recorded(&action, "returned", report)?;
                    let submitted = match record.outcome {
                        super::client::ToolCallOutcome::Success(result) => result,
                        super::client::ToolCallOutcome::Failure(error) => {
                            return Err(scenario.decorate(format!(
                                "changes-requested submission failed: {error}"
                            )));
                        }
                    };
                    validate_changes_receipt(scenario, &submitted, *level, &expected_target)?;
                    if *level == ReviewLevel::Planning {
                        let status = scenario.call(
                            "coordinator_status",
                            json!({"concern":"review_records","path":"P01"}),
                        )?;
                        require_concise_contains(scenario, &status, "findings_total=1")?;
                        require_concise_contains(scenario, &status, "changes_requested")?;
                    } else {
                        let preserved_sibling = if expected_target.contains("/T01") {
                            "P01/I01/S01/C01/T02"
                        } else {
                            "P01/I01/S01/C01/T01"
                        };
                        let receipt = submitted
                            .pointer("/structuredContent/review_receipt")
                            .ok_or_else(|| {
                                scenario.decorate("changes receipt omitted review_receipt")
                            })?;
                        let invalidated = effect_paths(scenario, receipt, "invalidated")?;
                        let reseeded = effect_paths(scenario, receipt, "reseeded")?;
                        let target = expected_target
                            .rsplit_once("/g")
                            .map(|(path, _generation)| path)
                            .ok_or_else(|| {
                                scenario.decorate("finding target omitted generation")
                            })?;
                        if !invalidated.contains(target) || !reseeded.contains(target) {
                            return Err(scenario.decorate(format!(
                                "changes receipt omitted target effects for {target}: {receipt}"
                            )));
                        }
                        let dependent_successor = interpreter.topology
                            == Some(TaskTopology::Dependent)
                            && expected_target.contains("/T01");
                        if dependent_successor {
                            if !invalidated.contains(preserved_sibling)
                                || !reseeded.contains(preserved_sibling)
                            {
                                return Err(scenario.decorate(
                                    "changes receipt omitted the dependent successor effects",
                                ));
                            }
                        } else if invalidated.contains(preserved_sibling)
                            || reseeded.contains(preserved_sibling)
                        {
                            return Err(scenario.decorate(
                                "changes receipt invalidated or reseeded the preserved sibling",
                            ));
                        }
                        let inspection = scenario
                            .call("coordinator_next", json!({"mode":"inspect","scope":"P01"}))?;
                        let eligible = inspection
                            .pointer("/structuredContent/eligible_tasks")
                            .and_then(Value::as_array)
                            .ok_or_else(|| {
                                scenario.decorate("changes readback omitted eligible_tasks")
                            })?;
                        let paths = eligible
                            .iter()
                            .filter_map(|row| row.get("path").and_then(Value::as_str))
                            .collect::<BTreeSet<_>>();
                        if !paths.contains(target) || paths.contains(preserved_sibling) {
                            return Err(scenario.decorate(format!(
                                "changes readback did not select {target} while keeping \
                                 {preserved_sibling} ineligible: {inspection}"
                            )));
                        }
                    }
                    interpreter
                        .observation
                        .record(SemanticFact::ReviewChangesRequested(*level));
                }
            }
        }
        GeneratedOperation::InspectTopology(topology) => {
            let inspected =
                scenario.call("coordinator_next", json!({"mode":"inspect","scope":"P01"}))?;
            let paths = inspected
                .pointer("/structuredContent/eligible_tasks")
                .and_then(Value::as_array)
                .ok_or_else(|| scenario.decorate("task inspection omitted eligible_tasks"))?
                .iter()
                .map(|row| {
                    row.get("path")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                        .ok_or_else(|| scenario.decorate("eligible task omitted path"))
                })
                .collect::<Result<Vec<_>, _>>()?;
            let expected = match topology {
                TaskTopology::Independent => vec![
                    "P01/I01/S01/C01/T01".to_owned(),
                    "P01/I01/S01/C01/T02".to_owned(),
                ],
                TaskTopology::Dependent => vec!["P01/I01/S01/C01/T01".to_owned()],
            };
            if paths != expected {
                return Err(scenario.decorate(format!(
                    "task topology {topology:?} returned {paths:?}, expected {expected:?}"
                )));
            }
            let repeated =
                scenario.call("coordinator_next", json!({"mode":"inspect","scope":"P01"}))?;
            if repeated != inspected {
                return Err(
                    scenario.decorate("read-only inspection changed between identical calls")
                );
            }
            interpreter
                .observation
                .record(SemanticFact::EligibleTasks(paths));
        }
        GeneratedOperation::CheckoutWorker { slot } => {
            let worker = scenario.next("P01")?;
            require_action(scenario, &worker, "worker", "implement", "implementation")?;
            scenario.prompt(&worker)?;
            interpreter.actions.insert(*slot, worker);
        }
        GeneratedOperation::ApplyWorkerDisposition {
            slot,
            disposition,
            suffix,
        } => {
            let worker = interpreter
                .actions
                .get(slot)
                .cloned()
                .ok_or_else(|| scenario.decorate(format!("missing worker slot {slot:?}")))?;
            let submitted = match disposition {
                WorkerDisposition::Completed => {
                    scenario.commit_implementation(
                        Path::new(&format!("tests/generated-{suffix}.txt")),
                        &format!("{}\n", worker.path),
                        &format!("test: generated {suffix} implementation"),
                    )?;
                    let verified = scenario.verify(&worker)?;
                    require_verification_result(scenario, &verified)?;
                    scenario.submit(&worker, "completed")?
                }
                WorkerDisposition::Blocked => scenario.submit(&worker, "blocked")?,
                WorkerDisposition::Returned => scenario.submit(&worker, "returned")?,
            };
            let expected = match disposition {
                WorkerDisposition::Completed => "completed",
                WorkerDisposition::Blocked => "blocked",
                WorkerDisposition::Returned => "returned_assignment",
            };
            require_structured_string(
                scenario,
                &submitted,
                "/structuredContent/outcome",
                expected,
            )?;
            let status = scenario.call(
                "coordinator_status",
                json!({"concern":"scope","path":"P01"}),
            )?;
            require_concise_contains(scenario, &status, "stage=")?;
            interpreter.observation.record(match disposition {
                WorkerDisposition::Completed => SemanticFact::AssignmentCompleted,
                WorkerDisposition::Blocked => SemanticFact::AssignmentBlocked,
                WorkerDisposition::Returned => SemanticFact::AssignmentReturned,
            });
        }
        GeneratedOperation::CheckoutTaskReview { slot } => {
            let review = scenario.next("P01")?;
            require_action(scenario, &review, "reviewer", "review", "task_review")?;
            interpreter.actions.insert(*slot, review);
        }
        GeneratedOperation::CheckoutBoundary(level) => {
            let scope = review_scope(*level);
            let review = scenario.next(scope)?;
            if review.path.ends_with("/S01") {
                return Err(scenario.decorate(format!(
                    "sequence review escaped the public lifecycle: {review:?}"
                )));
            }
            require_action(
                scenario,
                &review,
                "reviewer",
                "review",
                review_stage(*level),
            )?;
            interpreter
                .actions
                .insert(ActionSlot::Boundary(*level), review);
        }
        GeneratedOperation::CompleteCycleClosure => {
            complete_generated_cycle_closure(scenario)?;
            interpreter
                .observation
                .record(SemanticFact::CyclePublicationCompleted);
            interpreter
                .observation
                .record(SemanticFact::CycleCleanupCompleted);
        }
        GeneratedOperation::CompleteSprawl => {
            complete_generated_sprawl(scenario)?;
            interpreter
                .observation
                .record(SemanticFact::SprawlCompleted);
        }
        GeneratedOperation::CompleteProjectFinalization => {
            complete_generated_finalization(scenario)?;
            interpreter
                .observation
                .record(SemanticFact::ProjectFinalizationCompleted);
        }
        GeneratedOperation::CheckoutGeneration => {
            let generation = scenario.next("P01")?;
            require_action(
                scenario,
                &generation,
                "coordinator",
                "generate",
                "generated_planning_snapshot",
            )?;
            scenario.prompt(&generation)?;
            interpreter
                .actions
                .insert(ActionSlot::Generation, generation);
        }
        GeneratedOperation::ObserveConcern(concern) => {
            let (arguments, marker) = match concern {
                Concern::Workspace => (
                    json!({"concern":"workspace"}),
                    Some("registered=true allocation_cursor=1 projects=1"),
                ),
                Concern::Scope => (
                    json!({"concern":"scope","path":"P01"}),
                    Some("changes_requested_evidence=0"),
                ),
                Concern::ReviewRecords => (
                    json!({"concern":"review_records","path":"P01"}),
                    Some("evidence_total="),
                ),
                Concern::Recovery => (json!({"concern":"recovery","path":"P01"}), None),
            };
            let result = scenario.call("coordinator_status", arguments)?;
            if let Some(marker) = marker {
                require_concise_contains(scenario, &result, marker)?;
            } else if result
                .pointer("/structuredContent/items")
                .and_then(Value::as_array)
                .is_none()
                || result.pointer("/content/0").is_some()
            {
                return Err(scenario.decorate(format!(
                    "recovery concern violated structured-only contract: {result}"
                )));
            }
            interpreter
                .observation
                .record(SemanticFact::StatusConcern(*concern));
        }
        GeneratedOperation::ExerciseRetry(kind) => {
            let review = interpreter
                .actions
                .get(&ActionSlot::Planning)
                .cloned()
                .ok_or_else(|| scenario.decorate("retry omitted planning review"))?;
            let prompt = scenario.prompt(&review)?;
            let before = public_state_snapshot(scenario)?;
            scenario.verify(&review)?;
            let accepted = scenario.submit(&review, "accepted")?;
            validate_review_receipt(scenario, &accepted, ReviewLevel::Planning, "clean", 0)?;
            match kind {
                RetryAxis::Exact => {
                    let retry = scenario.submit(&review, "accepted")?;
                    if retry != accepted {
                        return Err(scenario.decorate("exact retry changed the receipt"));
                    }
                    let after = public_state_snapshot(scenario)?;
                    if after == before {
                        return Err(
                            scenario.decorate("accepted review did not advance public state")
                        );
                    }
                    interpreter
                        .observation
                        .record(SemanticFact::ExactReceiptReplay);
                }
                RetryAxis::Changed => {
                    let after_accept = public_state_snapshot(scenario)?;
                    let error = scenario.call_rejected(
                        "coordinator_submit",
                        changed_review_request(&review, &prompt)?,
                    )?;
                    require_failure(scenario, &error, "coordination_rejected")?;
                    if public_state_snapshot(scenario)? != after_accept {
                        return Err(scenario.decorate("changed retry mutated public state"));
                    }
                    interpreter
                        .observation
                        .record(SemanticFact::ChangedReceiptRejected);
                }
                RetryAxis::Stale => {
                    let worker = scenario.next("P01")?;
                    let returned = scenario.submit(&worker, "returned")?;
                    require_structured_string(
                        scenario,
                        &returned,
                        "/structuredContent/outcome",
                        "returned_assignment",
                    )?;
                    let replacement = scenario.next("P01")?;
                    if replacement.generation <= worker.generation {
                        return Err(
                            scenario.decorate("returned assignment did not advance its generation")
                        );
                    }
                    let before_rejection = public_state_snapshot(scenario)?;
                    let error = scenario.call_rejected("worker_prompt", guard(&worker))?;
                    require_failure(scenario, &error, "coordination_rejected")?;
                    if public_state_snapshot(scenario)? != before_rejection {
                        return Err(scenario.decorate("stale prompt mutated public state"));
                    }
                    interpreter
                        .observation
                        .record(SemanticFact::StaleGuardRejected);
                }
            }
        }
        GeneratedOperation::BootstrapSequence => {
            scenario.create_project("P01", "Generated Reviewed Sequence")?;
            scenario.call("coordinator_start", json!({"path":"P01"}))?;
            let planning_session = open_planning_session(scenario, "P01")?;
            let specification_section_id = insert_planning_objective(
                scenario,
                "P01",
                "Review generated sequence declarations.",
                &planning_session.authorization,
            )?;
            scenario.publish_revision("P01", 1)?;
            for (parent, path, title, expected_workspace_cursor) in [
                ("P01", "P01/I01", "Initiative", 1),
                ("P01/I01", "P01/I01/S01", "Sequence", 2),
            ] {
                let created = scenario.call(
                    "coordinator_create",
                    json!({
                        "operation":"allocate","parent":parent,"title":title,
                        "expected_workspace_cursor":expected_workspace_cursor,
                        "authorization":planning_session.authorization
                    }),
                )?;
                require_structured_string(scenario, &created, "/structuredContent/path", path)?;
                let _ = insert_planning_objective(
                    scenario,
                    path,
                    &format!("Complete {path}."),
                    &planning_session.authorization,
                )?;
            }
            let edited = scenario.call(
                "coordinator_edit",
                json!({
                    "path":"P01/I01/S01","expected_generation":1,
                    "planning_session":planning_session.authorization,
                    "document_operations":[],"dependency_operations":[],
                    "sequence_operations":[
                        declaration("First", &specification_section_id),
                        declaration("Second", &specification_section_id),
                        declaration("Dependent", &specification_section_id),
                        {"operation":"add_predecessor",
                        "cycle_path":"P01/I01/S01/C03","depends_on":"P01/I01/S01/C01"}],
                    "expected_workspace_cursor":3
                }),
            )?;
            require_structured_string(scenario, &edited, "/structuredContent/path", "P01/I01/S01")?;
            scenario.publish_revision("P01/I01", 1)?;
            scenario.publish_revision("P01/I01/S01", 2)?;
            scenario.call(
                "coordinator_publish",
                json!({"command":{
                    "operation":"planning_snapshot","path":"P01",
                    "session_id":planning_session.authorization["session_id"],
                    "generation":planning_session.authorization["generation"],
                    "context_digest":planning_session.authorization["context_digest"],
                    "repository_basis_digest":planning_session.repository_basis_digest,
                    "revisions":["P01/V01","P01/I01/V01","P01/I01/S01/V01"]
                }}),
            )?;
            let review = scenario.next("P01")?;
            require_action(scenario, &review, "reviewer", "review", "planning_review")?;
            scenario.prompt(&review)?;
            scenario.verify(&review)?;
            let accepted = scenario.submit(&review, "accepted")?;
            validate_review_receipt(scenario, &accepted, ReviewLevel::Planning, "clean", 0)?;
        }
        GeneratedOperation::ExerciseMaterialization => {
            let inspect = scenario.call(
                "coordinator_next",
                json!({"mode":"inspect","scope":"P01/I01/S01"}),
            )?;
            let cycles = inspect
                .pointer("/structuredContent/available_cycles")
                .and_then(Value::as_array)
                .ok_or_else(|| scenario.decorate("sequence inspect omitted available_cycles"))?;
            let paths = cycles
                .iter()
                .map(|cycle| {
                    cycle
                        .get("path")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                        .ok_or_else(|| scenario.decorate("available cycle omitted path"))
                })
                .collect::<Result<Vec<_>, _>>()?;
            if paths != ["P01/I01/S01/C01", "P01/I01/S01/C02"] {
                return Err(scenario.decorate(format!("reviewed availability returned {paths:?}")));
            }
            interpreter
                .observation
                .record(SemanticFact::AvailableCycles(paths));
            let request = cycles[0]
                .get("materialize_request")
                .cloned()
                .ok_or_else(|| scenario.decorate("cycle omitted materialize_request"))?;
            let mut stale = cycles[1]
                .get("materialize_request")
                .cloned()
                .ok_or_else(|| scenario.decorate("cycle omitted second materialize_request"))?;
            let materialized = scenario.call("coordinator_create", request.clone())?;
            let path = materialized
                .pointer("/structuredContent/path")
                .and_then(Value::as_str)
                .ok_or_else(|| scenario.decorate("materialization receipt omitted path"))?
                .to_owned();
            if path != "P01/I01/S01/C01" {
                return Err(
                    scenario.decorate(format!("materialization created unexpected path {path}"))
                );
            }
            let readback =
                scenario.call("coordinator_status", json!({"concern":"scope","path":path}))?;
            require_concise_contains(scenario, &readback, "stage=implementation")?;
            interpreter
                .observation
                .record(SemanticFact::CycleMaterialized(path));
            if scenario.call("coordinator_create", request)? != materialized {
                return Err(scenario.decorate("exact materialization retry changed receipt"));
            }
            interpreter
                .observation
                .record(SemanticFact::MaterializationReplay);
            let before_stale = public_state_snapshot(scenario)?;
            stale["availability_digest"] = json!(format!("sha256:{}", "0".repeat(64)));
            let error = scenario.call_rejected("coordinator_create", stale)?;
            require_failure(scenario, &error, "authorization_denied")?;
            if public_state_snapshot(scenario)? != before_stale {
                return Err(scenario.decorate("stale materialization mutated public state"));
            }
            interpreter
                .observation
                .record(SemanticFact::StaleMaterializationRejected);
        }
        GeneratedOperation::RestartAndReadback => {
            let before = public_state_snapshot(scenario)?;
            scenario.restart()?;
            let after = public_state_snapshot(scenario)?;
            if before != after {
                return Err(scenario.decorate(format!(
                    "restart changed public state: before={before} after={after}"
                )));
            }
            interpreter
                .observation
                .record(SemanticFact::RestartPreservedStatus);
        }
        GeneratedOperation::PurgeAndReadback => {
            let preview = scenario.call("admin_purge", json!({"path":"P01"}))?;
            let confirmation = preview
                .pointer("/structuredContent/confirmation")
                .and_then(Value::as_str)
                .ok_or_else(|| scenario.decorate("purge preview omitted confirmation"))?
                .to_owned();
            let purged = scenario.call(
                "admin_purge",
                json!({"path":"P01","confirmation":confirmation}),
            )?;
            if purged
                .pointer("/structuredContent/purged")
                .and_then(Value::as_bool)
                != Some(true)
            {
                return Err(scenario.decorate("purge receipt did not report purged=true"));
            }
            let workspace = scenario.call("coordinator_status", json!({"concern":"workspace"}))?;
            require_concise_contains(
                scenario,
                &workspace,
                "registered=false allocation_cursor=- projects=0",
            )?;
            interpreter
                .observation
                .record(SemanticFact::WorkspacePurged);
        }
        GeneratedOperation::BootstrapAuthority => {
            scenario.create_project("P01", "Authority")?;
            scenario.call("coordinator_start", json!({"path":"P01"}))?;
            let planning_session = open_planning_session(scenario, "P01")?;
            let foreign = scenario.add_repository("foreign-authority")?;
            interpreter
                .planning_sessions
                .insert(ActionSlot::Planning, planning_session);
            interpreter.paths.insert("foreign", foreign);
        }
        GeneratedOperation::ExerciseAuthority(axis) => {
            let foreign =
                interpreter.paths.get("foreign").cloned().ok_or_else(|| {
                    scenario.decorate("authority program omitted foreign repository")
                })?;
            let before = public_state_snapshot(scenario)?;
            match axis {
                AuthorityAxis::CrossWorkspace => {
                    let error = scenario.call_from_rejected(
                        &foreign,
                        "coordinator_status",
                        json!({"concern":"scope","path":"P01"}),
                    )?;
                    require_failure(scenario, &error, "stale_workspace")?;
                    if public_state_snapshot(scenario)? != before {
                        return Err(scenario.decorate("cross-workspace read changed owner state"));
                    }
                    interpreter
                        .observation
                        .record(SemanticFact::CrossWorkspaceRejected);
                }
                AuthorityAxis::WrongActor => {
                    let foreign_project =
                        scenario.create_project_from(&foreign, "P01", "Foreign authority")?;
                    let foreign_cursor = foreign_project
                        .pointer("/structuredContent/workspace_cursor")
                        .and_then(Value::as_u64)
                        .ok_or_else(|| {
                            scenario.decorate("foreign project omitted workspace cursor")
                        })?;
                    let planning_session = interpreter
                        .planning_sessions
                        .get(&ActionSlot::Planning)
                        .ok_or_else(|| {
                            scenario.decorate("authority program omitted planning session")
                        })?;
                    let before_denied = public_state_snapshot(scenario)?;
                    let error = scenario.call_from_rejected(
                        &foreign,
                        "coordinator_create",
                        json!({
                            "operation":"allocate","parent":"P01",
                            "title":"Wrong actor child",
                            "expected_workspace_cursor":foreign_cursor,
                            "authorization":planning_session.authorization
                        }),
                    )?;
                    require_failure(scenario, &error, "authorization_denied")?;
                    if public_state_snapshot(scenario)? != before_denied {
                        return Err(scenario.decorate("wrong-actor create changed owner state"));
                    }
                    interpreter
                        .observation
                        .record(SemanticFact::WrongActorRejected);
                }
            }
        }
        GeneratedOperation::BootstrapPublication => {
            scenario.commit_implementation(
                Path::new("Cargo.toml"),
                "[package]\nname = \"generated-lifecycle\"\nversion = \"1.0.0\"\n",
                "test(conformance): establish generated lifecycle version",
            )?;
            scenario.install_strict_import_packet()?;
            scenario.call(
                "admin_import",
                json!({"project_folder":"plans/P01-imported-fixture","expected_workspace_cursor":0}),
            )?;
            scenario.call("coordinator_start", json!({"path":"P01"}))?;
            let planning = scenario.next("P01")?;
            require_action(scenario, &planning, "reviewer", "review", "planning_review")?;
            scenario.prompt(&planning)?;
            scenario.verify(&planning)?;
            let accepted = scenario.submit(&planning, "accepted")?;
            validate_review_receipt(scenario, &accepted, ReviewLevel::Planning, "clean", 0)?;

            let planning_session = open_planning_session(scenario, "P01")?;
            scenario.call(
                "coordinator_edit",
                json!({
                    "path":"P01","expected_generation":0,
                    "planning_session":planning_session.authorization,
                    "document_operations":[{"operation":"insert","parent_section_id":null,
                        "ordinal":2,"heading":"Generated lifecycle coverage",
                        "body":"Exercise publication.","section_kind":"acceptance"}],
                    "dependency_operations":[]
                }),
            )?;
            scenario.publish_revision("P01", 1)?;
            scenario.call(
                "coordinator_publish",
                json!({"command":{
                    "operation":"planning_snapshot","path":"P01",
                    "session_id":planning_session.authorization["session_id"],
                    "generation":planning_session.authorization["generation"],
                    "context_digest":planning_session.authorization["context_digest"],
                    "repository_basis_digest":planning_session.repository_basis_digest,
                    "revisions":["P01/V02","P01/I01/V01","P01/I01/S01/V01",
                        "P01/I01/S01/C01/V01","P01/I01/S01/C01/T01/V01",
                        "P01/I01/S01/C01/T02/V01"]
                }}),
            )?;
            let planning = scenario.next("P01")?;
            require_action(scenario, &planning, "reviewer", "review", "planning_review")?;
            scenario.prompt(&planning)?;
            scenario.verify(&planning)?;
            let accepted = scenario.submit(&planning, "accepted")?;
            validate_review_receipt(scenario, &accepted, ReviewLevel::Planning, "clean", 0)?;
            for suffix in ["one", "two"] {
                let worker = scenario.next("P01")?;
                require_action(scenario, &worker, "worker", "implement", "implementation")?;
                scenario.prompt(&worker)?;
                scenario.commit_implementation(
                    Path::new(&format!("tests/generated-publication-{suffix}.txt")),
                    &format!("{}\n", worker.path),
                    &format!("test: generated publication {suffix}"),
                )?;
                scenario.verify(&worker)?;
                scenario.submit(&worker, "completed")?;
                let review = scenario.next("P01")?;
                require_action(scenario, &review, "reviewer", "review", "task_review")?;
                scenario.prompt(&review)?;
                scenario.verify(&review)?;
                scenario.submit(&review, "accepted")?;
            }
            accept_generated_boundary(scenario, "P01/I01/S01/C01", ReviewLevel::Cycle)?;
            complete_generated_cycle_closure(scenario)?;
            interpreter
                .observation
                .record(SemanticFact::CyclePublicationCompleted);
            interpreter
                .observation
                .record(SemanticFact::CycleCleanupCompleted);
            accept_generated_boundary(scenario, "P01/I01", ReviewLevel::Initiative)?;
            complete_generated_sprawl(scenario)?;
            interpreter
                .observation
                .record(SemanticFact::SprawlCompleted);
            complete_generated_finalization(scenario)?;
            interpreter
                .observation
                .record(SemanticFact::ProjectFinalizationCompleted);
            accept_generated_boundary(scenario, "P01", ReviewLevel::Project)?;
            let generation = scenario.next("P01")?;
            require_action(
                scenario,
                &generation,
                "coordinator",
                "generate",
                "generated_planning_snapshot",
            )?;
            scenario.prompt(&generation)?;
            interpreter
                .actions
                .insert(ActionSlot::Generation, generation);
        }
        GeneratedOperation::ExercisePublication => {
            let generation = interpreter
                .actions
                .get(&ActionSlot::Generation)
                .cloned()
                .ok_or_else(|| scenario.decorate("publication omitted generation action"))?;
            let preview = scenario.call(
                "coordinator_generate",
                json!({"path":"P01","mode":"preview"}),
            )?;
            let text = concise_text(scenario, &preview)?;
            let basis = generation_basis(text)?;
            let snapshot_digest = basis
                .get("snapshot_digest")
                .and_then(Value::as_str)
                .ok_or_else(|| scenario.decorate("generation basis omitted snapshot_digest"))?
                .to_owned();
            let applied = scenario.call(
                "coordinator_generate",
                json!({"path":"P01","mode":"apply","basis":basis}),
            )?;
            require_structured_string(scenario, &applied, "/structuredContent/mode", "apply")?;
            require_structured_string(scenario, &applied, "/structuredContent/path", "P01")?;
            if applied
                .pointer("/structuredContent/resulting_commit")
                .and_then(Value::as_str)
                .is_none()
            {
                return Err(scenario.decorate("generation apply omitted resulting_commit"));
            }
            scenario.verify(&generation)?;
            scenario.submit(&generation, "completed")?;
            let publication = scenario.next("P01")?;
            if publication.stage != "authorized_publication" {
                return Err(scenario.decorate(format!(
                    "expected publication action, observed {publication:?}"
                )));
            }
            scenario.prompt(&publication)?;
            let prepared = scenario.call(
                "coordinator_publish",
                json!({"command":{"operation":"publication_prepare","path":"P01",
                    "target":{"target":"fsck"},"snapshot_digest":snapshot_digest}}),
            )?;
            let preparation = prepared
                .pointer("/structuredContent/publication_preparation")
                .ok_or_else(|| scenario.decorate("publication omitted preparation receipt"))?;
            let expected_head = preparation
                .get("expected_head")
                .and_then(Value::as_str)
                .ok_or_else(|| scenario.decorate("preparation omitted expected_head"))?;
            let digest = preparation
                .get("prepared_operation_digest")
                .and_then(Value::as_str)
                .ok_or_else(|| scenario.decorate("preparation omitted operation digest"))?;
            interpreter
                .observation
                .record(SemanticFact::PublicationPrepared);
            let attested = scenario.call(
                "coordinator_publish",
                json!({"command":{"operation":"publication_attestation","path":"P01",
                    "target":{"target":"fsck"},"snapshot_digest":snapshot_digest,
                    "expected_head":expected_head,"prepared_operation_digest":digest,
                    "one_use_proof":"generated-v8-publication"}}),
            )?;
            require_structured_string(
                scenario,
                &attested,
                "/structuredContent/operation",
                "authorized_publication",
            )?;
            interpreter
                .observation
                .record(SemanticFact::PublicationAttested);
            scenario.verify(&publication)?;
            scenario.submit(&publication, "completed")?;
            let status = scenario.call(
                "coordinator_status",
                json!({"concern":"scope","path":"P01"}),
            )?;
            let text = concise_text(scenario, &status)?;
            if !text
                .lines()
                .next()
                .is_some_and(|line| line.starts_with("P01 stage=complete "))
            {
                return Err(
                    scenario.decorate(format!("publication did not complete lifecycle: {text}"))
                );
            }
            interpreter
                .observation
                .record(SemanticFact::PublicationCompleted);
        }
        GeneratedOperation::BootstrapPublicSurface => {
            scenario.install_strict_import_packet()?;
            let imported = scenario.call(
                "admin_import",
                json!({"project_folder":"plans/P01-imported-fixture","expected_workspace_cursor":0}),
            )?;
            require_structured_field(scenario, &imported, "/structuredContent/document_count", 6)?;
            scenario.call("coordinator_start", json!({"path":"P01"}))?;
        }
        GeneratedOperation::TracePublicOperation(tool) => {
            trace_public_operation(scenario, tool, &mut interpreter.observation)?;
        }
    }
    Ok(())
}

fn trace_public_operation(
    scenario: &mut LifecycleScenario,
    tool: &str,
    observation: &mut CaseObservation,
) -> Result<(), String> {
    let help = scenario.call("tool_help", json!({"tool":tool}))?;
    let help_text = concise_text(scenario, &help)?;
    for heading in [
        "Purpose",
        "Example",
        "Precondition",
        "Effect",
        "Recovery",
        "Related tools",
    ] {
        if !help_text.lines().any(|line| line == heading) {
            return Err(scenario.decorate(format!(
                "{tool} semantic help omitted {heading}: {help_text}"
            )));
        }
    }
    let before = public_state_snapshot(scenario)?;
    match tool {
        "commit_validate" => {
            let result = scenario.call(tool, json!({"message":"not a commit message"}))?;
            let text = concise_text(scenario, &result)?;
            if !text.starts_with("invalid\n") || text.lines().count() < 2 {
                return Err(scenario.decorate(format!(
                    "commit_validate did not return its concise rejection: {result}"
                )));
            }
            if public_state_snapshot(scenario)? != before {
                return Err(scenario.decorate("commit_validate changed coordination state"));
            }
            observation.record(SemanticFact::CommitMessageRejected);
            return Ok(());
        }
        "tool_help" => {
            let result = scenario.call(tool, json!({"tool":"coordinator_start"}))?;
            require_concise_contains(scenario, &result, "Purpose")?;
        }
        "coordinator_status" => {
            let result = scenario.call(tool, json!({"concern":"workspace"}))?;
            require_concise_contains(scenario, &result, "registered=true")?;
        }
        "dashboard_open" => {
            let result = scenario.call(tool, json!({"path":"P01"}))?;
            let url = result
                .pointer("/structuredContent/dashboard/dashboard_url")
                .and_then(Value::as_str)
                .ok_or_else(|| scenario.decorate("dashboard_open omitted dashboard URL"))?;
            if !(url.starts_with("http://127.0.0.1:") || url.starts_with("http://[::1]:")) {
                return Err(
                    scenario.decorate(format!("dashboard_open returned non-loopback URL {url}"))
                );
            }
        }
        _ => {
            let arguments = public_rejection_arguments(tool)
                .ok_or_else(|| scenario.decorate(format!("no public trace request for {tool}")))?;
            let error = scenario.call_error(tool, arguments)?;
            let response = error
                .response
                .as_ref()
                .ok_or_else(|| scenario.decorate(format!("{tool} rejection omitted response")))?;
            match error.class {
                FailureClass::McpTool => {
                    if response.get("isError").and_then(Value::as_bool) != Some(true)
                        || response.get("resultType").and_then(Value::as_str) != Some("complete")
                        || response
                            .pointer("/structuredContent/code")
                            .and_then(Value::as_str)
                            .is_none_or(str::is_empty)
                        || response
                            .pointer("/structuredContent/message")
                            .and_then(Value::as_str)
                            .is_none_or(str::is_empty)
                        || response
                            .pointer("/structuredContent/retryable")
                            .and_then(Value::as_bool)
                            .is_none()
                    {
                        return Err(scenario.decorate(format!(
                            "{tool} rejection escaped closed MCP result framing: {response}"
                        )));
                    }
                }
                FailureClass::JsonRpc => {
                    if response
                        .pointer("/error/code")
                        .and_then(Value::as_i64)
                        .is_none()
                    {
                        return Err(scenario.decorate(format!(
                            "{tool} rejection omitted JSON-RPC code: {response}"
                        )));
                    }
                }
                class => {
                    return Err(scenario.decorate(format!(
                        "{tool} rejected outside public transport: {class:?}"
                    )));
                }
            }
        }
    }
    if public_state_snapshot(scenario)? != before {
        return Err(scenario.decorate(format!(
            "{tool} public trace changed state after a read or rejected request"
        )));
    }
    Ok(())
}

fn public_rejection_arguments(tool: &str) -> Option<Value> {
    let invalid_path = "not-a-canonical-path";
    let digest = "0".repeat(64);
    Some(match tool {
        "admin_correct" => json!({"correction":{"operation":"release_reservation",
            "path":invalid_path,"generation":1,"reason":"generated rejection"}}),
        "admin_import" => {
            json!({"project_folder":"../outside-repository","expected_workspace_cursor":1})
        }
        "admin_purge" => json!({"path":invalid_path}),
        "coordinator_create" => json!({"operation":"allocate","parent":invalid_path,
            "title":"Rejected child","expected_workspace_cursor":1,"authorization":null}),
        "coordinator_edit" => json!({"path":invalid_path,"expected_generation":0,
            "document_operations":[],"dependency_operations":[]}),
        "coordinator_generate" => json!({"path":invalid_path,"mode":"preview"}),
        "coordinator_next" => json!({"mode":"inspect","scope":invalid_path}),
        "coordinator_prompt" => json!({"path":invalid_path,"generation":1,"context_digest":digest}),
        "coordinator_publish" => json!({"command":{"operation":"document_revision",
            "path":invalid_path,"expected_generation":0}}),
        "coordinator_reopen" => json!({"path":invalid_path,"expected_generation":0,
            "reason":"generated rejection"}),
        "coordinator_start" => json!({"path":invalid_path}),
        "coordinator_submit" => json!({"path":invalid_path,"generation":1,
            "context_digest":digest,"outcome":{"disposition":"completed"}}),
        "coordinator_verify" | "reviewer_verify" | "worker_verify" => {
            json!({"path":invalid_path,"generation":1,"context_digest":digest})
        }
        "document_read" => json!({"selection":{"kind":"outline","source":{
            "kind":"revision","revision_path":invalid_path}},"limit":1}),
        "document_search" => json!({"basis":{"kind":"drafts","scope":invalid_path},
            "scope":invalid_path,"query":{"kind":"literal","value":"objective"},
            "fields":["heading"],"section_kinds":null,"archived":"exclude","limit":1}),
        "git_evidence" => json!({"path":invalid_path,"aggregation":"direct"}),
        "issue_create" => json!({"expected_issue_cursor":0,"rows":[{"path":invalid_path,
            "title":"Rejected issue","body":"Reject invalid scope.","priority":"normal",
            "labels":[],"attributes":{},"references":[]}]}),
        "issue_read" => json!({"issue_id":"018f0000-0000-7000-8000-000000000000","limit":1}),
        "issue_search" => json!({"scope":invalid_path,"include_descendants":false,
            "sort":"updated_desc","limit":1}),
        "issue_update" => json!({"expected_issue_cursor":0,"rows":[{
            "issue_id":"018f0000-0000-7000-8000-000000000000","expected_revision":1,
            "actions":[{"action":"comment","body":"Rejected unknown issue"}]}]}),
        "reviewer_prompt" | "worker_prompt" => {
            json!({"path":invalid_path,"generation":1,"context_digest":digest})
        }
        "commit_validate" | "coordinator_status" | "dashboard_open" | "tool_help" => {
            return None;
        }
        _ => return None,
    })
}

fn changes_report(
    scenario: &LifecycleScenario,
    review: &Action,
    prompt: &Value,
    actions: &BTreeMap<ActionSlot, Action>,
) -> Result<(Value, String), String> {
    let text = concise_text(scenario, prompt)?;
    if review.stage == "planning_review" {
        let evidence = text
            .lines()
            .find_map(|line| line.strip_prefix("evidence "))
            .ok_or_else(|| scenario.decorate("planning prompt omitted evidence"))?;
        let mut fields = evidence.splitn(4, ' ');
        let revision_path = fields.next().unwrap_or_default();
        let _kind = fields.next();
        let section_id = fields.next().unwrap_or_default();
        let target = format!("{revision_path}#{section_id}");
        Ok((
            json!({"disposition":"changes_requested","findings":[{
                "revision_path":revision_path,"section_id":section_id,"severity":"high",
                "summary":"Generated lifecycle correction",
                "detail":"Observed generated planning mismatch"}]}),
            target,
        ))
    } else {
        let task_path = if review.stage == "task_review" {
            review.path.as_str()
        } else {
            text.lines()
                .filter_map(|line| line.strip_prefix("git "))
                .filter_map(|line| line.split_whitespace().next())
                .find(|path| {
                    actions
                        .values()
                        .any(|action| action.stage == "task_review" && action.path == *path)
                })
                .ok_or_else(|| scenario.decorate("boundary prompt omitted task Git evidence"))?
        };
        let task_generation = actions
            .values()
            .find(|action| action.stage == "task_review" && action.path == task_path)
            .map(|action| action.generation)
            .ok_or_else(|| {
                scenario.decorate(format!(
                    "boundary finding target omitted current task review for {task_path}"
                ))
            })?;
        Ok((
            json!({"disposition":"changes_requested","findings":[{
                "task_path":task_path,"task_generation":task_generation,"severity":"high",
                "summary":"Generated lifecycle correction",
                "detail":"Observed generated boundary mismatch"}]}),
            format!("{task_path}/g{task_generation}"),
        ))
    }
}

fn validate_review_receipt(
    scenario: &LifecycleScenario,
    result: &Value,
    level: ReviewLevel,
    disposition: &str,
    finding_count: usize,
) -> Result<(), String> {
    require_structured_string(
        scenario,
        result,
        "/structuredContent/operation",
        "submitted",
    )?;
    require_structured_string(scenario, result, "/structuredContent/outcome", "accepted")?;
    let receipt = result
        .pointer("/structuredContent/review_receipt")
        .ok_or_else(|| scenario.decorate("accepted review omitted receipt"))?;
    let expected_kind = if level == ReviewLevel::Planning {
        "planning"
    } else {
        "boundary"
    };
    if receipt.get("kind").and_then(Value::as_str) != Some(expected_kind)
        || receipt.get("disposition").and_then(Value::as_str) != Some(disposition)
        || receipt
            .get("finding_ids")
            .and_then(Value::as_array)
            .is_none_or(|items| items.len() != finding_count)
        || receipt
            .get("frozen_basis_digest")
            .and_then(Value::as_str)
            .is_none()
    {
        return Err(scenario.decorate(format!("review receipt drifted: {receipt}")));
    }
    Ok(())
}

fn validate_changes_receipt(
    scenario: &LifecycleScenario,
    result: &Value,
    level: ReviewLevel,
    expected_target: &str,
) -> Result<(), String> {
    require_structured_string(
        scenario,
        result,
        "/structuredContent/operation",
        "submitted",
    )?;
    require_structured_string(
        scenario,
        result,
        "/structuredContent/outcome",
        "changes_requested",
    )?;
    let structured = result
        .get("structuredContent")
        .ok_or_else(|| scenario.decorate("changes result omitted structuredContent"))?;
    let receipt = structured
        .get("review_receipt")
        .ok_or_else(|| scenario.decorate("changes result omitted review_receipt"))?;
    let kind = if level == ReviewLevel::Planning {
        "planning"
    } else {
        "boundary"
    };
    let finding_ids = receipt
        .get("finding_ids")
        .and_then(Value::as_array)
        .ok_or_else(|| scenario.decorate("changes receipt omitted finding_ids"))?;
    let targets = receipt
        .get("finding_targets")
        .and_then(Value::as_array)
        .ok_or_else(|| scenario.decorate("changes receipt omitted finding_targets"))?;
    if receipt.get("kind").and_then(Value::as_str) != Some(kind)
        || receipt.get("disposition").and_then(Value::as_str) != Some("changes_requested")
        || finding_ids.len() != 1
        || finding_ids[0].as_str().is_none_or(str::is_empty)
        || targets.len() != 1
        || targets[0].as_str() != Some(expected_target)
        || receipt.get("invalidated") != structured.get("invalidated")
        || receipt.get("reseeded") != structured.get("reseeded")
        || !receipt.get("invalidated").is_some_and(Value::is_array)
        || !receipt.get("reseeded").is_some_and(Value::is_array)
    {
        return Err(scenario.decorate(format!(
            "changes receipt did not preserve exact decision/findings/effects: {structured}"
        )));
    }
    Ok(())
}

fn effect_paths(
    scenario: &LifecycleScenario,
    receipt: &Value,
    field: &str,
) -> Result<BTreeSet<String>, String> {
    let rows = receipt
        .get(field)
        .and_then(Value::as_array)
        .ok_or_else(|| scenario.decorate(format!("changes receipt omitted {field}")))?;
    let mut paths = BTreeSet::new();
    let mut action_ids = BTreeSet::new();
    for row in rows {
        let path = row
            .get("path")
            .and_then(Value::as_str)
            .filter(|path| !path.is_empty())
            .ok_or_else(|| scenario.decorate(format!("{field} effect omitted path: {row}")))?;
        let action_id = row
            .get("action_id")
            .and_then(Value::as_str)
            .filter(|action_id| !action_id.is_empty())
            .ok_or_else(|| scenario.decorate(format!("{field} effect omitted action_id: {row}")))?;
        paths.insert(path.to_owned());
        if !action_ids.insert(action_id) {
            return Err(scenario.decorate(format!(
                "changes receipt repeated a {field} action: {rows:?}"
            )));
        }
    }
    Ok(paths)
}

fn changed_review_request(review: &Action, prompt: &Value) -> Result<Value, String> {
    let text = prompt
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .ok_or("prompt omitted text")?;
    let evidence = text
        .lines()
        .find_map(|line| line.strip_prefix("evidence "))
        .ok_or("prompt omitted evidence")?;
    let mut fields = evidence.split_whitespace();
    let revision_path = fields.next().ok_or("evidence omitted revision")?;
    let _kind = fields.next();
    let section_id = fields.next().ok_or("evidence omitted section")?;
    Ok(json!({"path":review.path,"generation":review.generation,
        "context_digest":review.context_digest,"outcome":{"disposition":"changes_requested",
        "report":{"kind":"planning","disposition":"changes_requested","findings":[{
            "revision_path":revision_path,"section_id":section_id,"severity":"high",
            "summary":"Changed retry","detail":"Changed occupied retry key"}]}}}))
}

fn open_planning_session(
    scenario: &mut LifecycleScenario,
    project: &str,
) -> Result<PlanningSession, String> {
    let response = scenario.call(
        "coordinator_prompt",
        json!({"mode":"planning","path":project}),
    )?;
    let concise = response
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate("planning prompt omitted concise JSON"))?;
    let prompt: Value = serde_json::from_str(concise)
        .map_err(|error| scenario.decorate(format!("planning prompt JSON was invalid: {error}")))?;
    let authorization = prompt
        .pointer("/creation_authority/authorization")
        .cloned()
        .ok_or_else(|| scenario.decorate("planning prompt omitted session authorization"))?;
    let repository_basis_digest = prompt
        .pointer("/session/repository_basis_digest")
        .and_then(Value::as_str)
        .filter(|digest| !digest.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| scenario.decorate("planning prompt omitted repository basis digest"))?;
    Ok(PlanningSession {
        authorization,
        repository_basis_digest,
    })
}

fn accept_generated_boundary(
    scenario: &mut LifecycleScenario,
    scope: &str,
    level: ReviewLevel,
) -> Result<(), String> {
    let review = scenario.next(scope)?;
    require_action(scenario, &review, "reviewer", "review", review_stage(level))?;
    scenario.prompt(&review)?;
    scenario.verify(&review)?;
    let accepted = scenario.submit(&review, "accepted")?;
    validate_review_receipt(scenario, &accepted, level, "clean", 0)?;
    Ok(())
}

fn complete_generated_cycle_closure(scenario: &mut LifecycleScenario) -> Result<(), String> {
    let (publication_result, publication) = scenario.next_with_response("P01/I01/S01/C01")?;
    require_action(
        scenario,
        &publication,
        "coordinator",
        "publish",
        "cycle_publication",
    )?;
    let snapshot_digest = publication_result
        .pointer("/structuredContent/assignment/planning_snapshot_digest")
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate("cycle publication omitted planning snapshot digest"))?
        .to_owned();
    scenario.prompt(&publication)?;
    let prepared = scenario.call(
        "coordinator_publish",
        json!({"command":{
            "operation":"publication_prepare","path":publication.path,
            "target":{"target":"fsck"},"snapshot_digest":snapshot_digest
        }}),
    )?;
    let preparation = prepared
        .pointer("/structuredContent/publication_preparation")
        .ok_or_else(|| scenario.decorate("cycle publication omitted preparation receipt"))?;
    let expected_head = preparation
        .get("expected_head")
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate("cycle publication preparation omitted expected head"))?
        .to_owned();
    let prepared_operation_digest = preparation
        .get("prepared_operation_digest")
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate("cycle publication preparation omitted digest"))?
        .to_owned();
    scenario.call(
        "coordinator_publish",
        json!({"command":{
            "operation":"publication_attestation","path":publication.path,
            "target":{"target":"fsck"},"snapshot_digest":snapshot_digest,
            "expected_head":expected_head,
            "prepared_operation_digest":prepared_operation_digest,
            "one_use_proof":"generated-v8-cycle-publication"
        }}),
    )?;
    scenario.verify(&publication)?;
    scenario.submit(&publication, "completed")?;

    let cleanup = scenario.next("P01/I01/S01/C01")?;
    require_action(scenario, &cleanup, "coordinator", "verify", "cycle_cleanup")?;
    scenario.verify(&cleanup)?;
    scenario.submit_cleanup(&cleanup)?;
    Ok(())
}

fn complete_generated_sprawl(scenario: &mut LifecycleScenario) -> Result<(), String> {
    let sprawl = scenario.next("P01/I01")?;
    require_action(scenario, &sprawl, "reviewer", "review", "sprawl_review")?;
    scenario.prompt(&sprawl)?;
    scenario.call("reviewer_verify", guard(&sprawl))?;
    scenario.verify(&sprawl)?;
    scenario.submit(&sprawl, "completed")?;
    Ok(())
}

fn complete_generated_finalization(scenario: &mut LifecycleScenario) -> Result<(), String> {
    let finalization = scenario.next("P01")?;
    require_action(
        scenario,
        &finalization,
        "coordinator",
        "publish",
        "project_finalization",
    )?;
    scenario.prompt(&finalization)?;
    scenario.commit_implementation(
        Path::new("Cargo.toml"),
        &format!(
            "[package]\nname = \"generated-lifecycle\"\nversion = \"1.0.{}\"\n",
            finalization.generation
        ),
        "test(conformance): finalize generated lifecycle fixture",
    )?;
    scenario.verify(&finalization)?;
    scenario.submit(&finalization, "completed")?;
    Ok(())
}

fn insert_planning_objective(
    scenario: &mut LifecycleScenario,
    path: &str,
    body: &str,
    planning_session: &Value,
) -> Result<String, String> {
    let edited = scenario.call(
        "coordinator_edit",
        json!({
            "path":path,"planning_session":planning_session,"expected_generation":0,
            "document_operations":[{"operation":"insert","parent_section_id":null,
                "ordinal":1,"heading":"Objective","body":body,
                "section_kind":"objective"}],
            "dependency_operations":[]
        }),
    )?;
    edited
        .pointer("/structuredContent/section_receipts/0/section_id")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| scenario.decorate("planning edit omitted binding-ready section identity"))
}

fn public_state_snapshot(scenario: &mut LifecycleScenario) -> Result<Value, String> {
    let workspace = scenario.call("coordinator_status", json!({"concern":"workspace"}))?;
    let scope = scenario.call(
        "coordinator_status",
        json!({"concern":"scope","path":"P01"}),
    )?;
    Ok(json!({"workspace":workspace,"scope":scope}))
}

fn review_scope(level: ReviewLevel) -> &'static str {
    match level {
        ReviewLevel::Cycle => "P01/I01/S01/C01",
        ReviewLevel::Initiative => "P01/I01",
        ReviewLevel::Project => "P01",
        ReviewLevel::Planning | ReviewLevel::Task => "P01",
    }
}

fn review_stage(level: ReviewLevel) -> &'static str {
    match level {
        ReviewLevel::Cycle => "holistic_cycle_review",
        ReviewLevel::Initiative => "initiative_review",
        ReviewLevel::Project => "project_review",
        ReviewLevel::Planning => "planning_review",
        ReviewLevel::Task => "task_review",
    }
}

fn require_action(
    scenario: &LifecycleScenario,
    action: &Action,
    role: &str,
    kind: &str,
    stage: &str,
) -> Result<(), String> {
    if action.role != role || action.action != kind || action.stage != stage {
        return Err(scenario.decorate(format!(
            "expected {role}/{kind}/{stage}, observed {action:?}"
        )));
    }
    Ok(())
}

fn require_structured_string(
    scenario: &LifecycleScenario,
    result: &Value,
    pointer: &str,
    expected: &str,
) -> Result<(), String> {
    if result.pointer(pointer).and_then(Value::as_str) != Some(expected) {
        return Err(scenario.decorate(format!(
            "expected {pointer}={expected:?}, observed {result}"
        )));
    }
    Ok(())
}

fn require_structured_field(
    scenario: &LifecycleScenario,
    result: &Value,
    pointer: &str,
    expected: u64,
) -> Result<(), String> {
    if result.pointer(pointer).and_then(Value::as_u64) != Some(expected) {
        return Err(scenario.decorate(format!("expected {pointer}={expected}, observed {result}")));
    }
    Ok(())
}

fn require_concise_contains(
    scenario: &LifecycleScenario,
    result: &Value,
    marker: &str,
) -> Result<(), String> {
    let text = concise_text(scenario, result)?;
    if result.get("structuredContent").is_some() || !text.contains(marker) {
        return Err(scenario.decorate(format!("concise result omitted {marker:?}: {result}")));
    }
    Ok(())
}

fn concise_text<'a>(scenario: &LifecycleScenario, result: &'a Value) -> Result<&'a str, String> {
    result
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate(format!("concise result omitted text: {result}")))
}

fn require_verification_result(scenario: &LifecycleScenario, result: &Value) -> Result<(), String> {
    let outcome = result
        .pointer("/structuredContent/outcome")
        .or_else(|| result.pointer("/structuredContent/state"))
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate(format!("verification omitted outcome: {result}")))?;
    if !matches!(
        outcome,
        "passed" | "failed" | "not_applicable" | "incomplete" | "unsafe_cleanup"
    ) {
        return Err(scenario.decorate(format!("verification returned unknown outcome {outcome}")));
    }
    Ok(())
}

fn declaration(title: &str, specification_section_id: &str) -> Value {
    json!({"operation":"declare_cycle","title":title,
        "outcome":"Execute generated lifecycle coverage","repository":"pisct",
        "specification_sections":[{"path":"P01","section_id":specification_section_id}],
        "entry_conditions":["Reviewed sequence"],
        "exit_evidence":["Observed public state"],"handoff":"Generated successor"})
}

fn generation_basis(text: &str) -> Result<Value, String> {
    let raw = text
        .lines()
        .find_map(|line| line.strip_prefix("--basis "))
        .ok_or("generation preview omitted basis")?;
    let fields = raw.split_whitespace().collect::<Vec<_>>();
    if fields.len() != 3 {
        return Err("generation basis did not contain three digests".into());
    }
    Ok(json!({
        "snapshot_digest":fields[0],"candidate_digest":fields[1],"drift_digest":fields[2],
        "drift":text.lines().take_while(|line| !line.starts_with("--basis ")).map(|line| {
            let (kind,path)=line.split_once(' ').unwrap_or(("?","\"\""));
            json!({"kind":match kind{"A"=>"added","M"=>"modified","D"=>"deleted",_=>"unexpected"},
                "path":serde_json::from_str::<String>(path).unwrap_or_default()})
        }).collect::<Vec<_>>()
    }))
}

fn guard(action: &Action) -> Value {
    json!({"path":action.path,"generation":action.generation,
        "context_digest":action.context_digest})
}

fn require_failure(
    scenario: &LifecycleScenario,
    error: &HarnessError,
    code: &str,
) -> Result<(), String> {
    let failure = error
        .structured_tool_failure()
        .map_err(|detail| scenario.decorate(detail))?;
    if failure.get("code").and_then(Value::as_str) == Some(code) {
        Ok(())
    } else {
        Err(scenario.decorate(format!("expected {code}, observed {failure}")))
    }
}

fn execute_public_operation_for_test(tool: &'static str) -> Result<CaseObservation, String> {
    let axes = SemanticAxes {
        domain: ProgramDomain::PublicOperations,
        topology: None,
        terminal: None,
        retry: None,
        restart: None,
        purge: None,
        authority: None,
    };
    execute_program(&GeneratedProgram {
        ordinal: 1,
        id: format!("focused-public-{tool}"),
        axes,
        steps: vec![
            GeneratedStep::new(
                MachineState::Fresh,
                GeneratedOperation::BootstrapPublicSurface,
                MachineState::PublicSurfaceReady,
            ),
            GeneratedStep::new(
                MachineState::PublicSurfaceReady,
                GeneratedOperation::TracePublicOperation(tool),
                MachineState::PublicSurfaceReady,
            ),
        ],
    })
}

#[test]
fn generated_raw_commit_validation_records_the_parsed_rejection() {
    let observation = execute_public_operation_for_test("commit_validate")
        .expect("generated raw commit_validate trace");
    assert!(
        observation
            .facts
            .contains(&SemanticFact::CommitMessageRejected),
        "commit_validate coverage must come from its parsed concise result"
    );
}
