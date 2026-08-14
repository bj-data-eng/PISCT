use std::{collections::BTreeSet, env, ffi::OsStr, fmt, path::Path};

use serde_json::{Value, json};

use super::{Action, LifecycleScenario, error::HarnessError};

pub(super) const GENERATED_SCENARIO_ID: &str = "generated-lifecycle-model";
pub(super) const GENERATED_SEED: &str = "5040342d47454e31";
const SEED_VARIABLE: &str = "SURGEIST_CONFORMANCE_GENERATED_SEED";
const PREFIX_VARIABLE: &str = "SURGEIST_CONFORMANCE_GENERATED_PREFIX";
const RERUN: &str = "SURGEIST_CONFORMANCE_SCENARIO=generated-lifecycle-model \
cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stop {
    Complete,
    BlockWorker,
    ReturnWorker,
    Changes(ReviewLevel),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RetryKind {
    Exact,
    Changed,
    Stale,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CaseProgram {
    Workflow { topology: TaskTopology, stop: Stop },
    Retry(RetryKind),
    Sequence { restart: bool, purge: bool },
    Authority,
    Publication,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct GeneratedCase {
    ordinal: usize,
    id: String,
    program: CaseProgram,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum ObservedOutcome {
    TaskIndependent,
    TaskDependent,
    ReviewAccepted(ReviewLevel),
    ReviewChangesRequested(ReviewLevel),
    Blocked,
    Returned,
    Completed,
    ExactRetry,
    ChangedRetryRejected,
    StaleRetryRejected,
    WorkspaceConcern,
    ScopeConcern,
    ReviewRecordsConcern,
    RecoveryConcern,
    SequenceAvailable,
    SequenceMaterialized,
    SequenceExactRetry,
    SequenceStaleRejected,
    Restarted,
    Purged,
    CrossWorkspaceRejected,
    AuthorizationRejected,
    PublicationPrepared,
    PublicationAttested,
    PublicationComplete,
    ProcessZero,
}

#[derive(Debug, Default)]
struct CaseObservation {
    outcomes: BTreeSet<ObservedOutcome>,
}

impl CaseObservation {
    fn record(&mut self, outcome: ObservedOutcome) {
        self.outcomes.insert(outcome);
    }
}

struct CoveragePredicate {
    retired_behavior: &'static str,
    outcomes: &'static [ObservedOutcome],
}

const COVERAGE_MAP: &[CoveragePredicate] = &[
    CoveragePredicate {
        retired_behavior: "independent and dependency-gated task selection",
        outcomes: &[
            ObservedOutcome::TaskIndependent,
            ObservedOutcome::TaskDependent,
        ],
    },
    CoveragePredicate {
        retired_behavior: "clean and corrective review decisions at T/C/I/P without an S review",
        outcomes: &[
            ObservedOutcome::ReviewAccepted(ReviewLevel::Task),
            ObservedOutcome::ReviewAccepted(ReviewLevel::Cycle),
            ObservedOutcome::ReviewAccepted(ReviewLevel::Initiative),
            ObservedOutcome::ReviewAccepted(ReviewLevel::Project),
            ObservedOutcome::ReviewChangesRequested(ReviewLevel::Task),
            ObservedOutcome::ReviewChangesRequested(ReviewLevel::Cycle),
            ObservedOutcome::ReviewChangesRequested(ReviewLevel::Initiative),
            ObservedOutcome::ReviewChangesRequested(ReviewLevel::Project),
        ],
    },
    CoveragePredicate {
        retired_behavior: "blocked, returned, and completed assignment transitions",
        outcomes: &[
            ObservedOutcome::Blocked,
            ObservedOutcome::Returned,
            ObservedOutcome::Completed,
        ],
    },
    CoveragePredicate {
        retired_behavior: "exact, changed, and stale retry partition",
        outcomes: &[
            ObservedOutcome::ExactRetry,
            ObservedOutcome::ChangedRetryRejected,
            ObservedOutcome::StaleRetryRejected,
        ],
    },
    CoveragePredicate {
        retired_behavior: "all four public status concerns",
        outcomes: &[
            ObservedOutcome::WorkspaceConcern,
            ObservedOutcome::ScopeConcern,
            ObservedOutcome::ReviewRecordsConcern,
            ObservedOutcome::RecoveryConcern,
        ],
    },
    CoveragePredicate {
        retired_behavior: "reviewed sequence availability, materialization, retry, and stale rejection",
        outcomes: &[
            ObservedOutcome::SequenceAvailable,
            ObservedOutcome::SequenceMaterialized,
            ObservedOutcome::SequenceExactRetry,
            ObservedOutcome::SequenceStaleRejected,
        ],
    },
    CoveragePredicate {
        retired_behavior: "restart and whole-workspace purge replay",
        outcomes: &[ObservedOutcome::Restarted, ObservedOutcome::Purged],
    },
    CoveragePredicate {
        retired_behavior: "cross-workspace and authorization failures",
        outcomes: &[
            ObservedOutcome::CrossWorkspaceRejected,
            ObservedOutcome::AuthorizationRejected,
        ],
    },
    CoveragePredicate {
        retired_behavior: "prepared, attested, completed publication",
        outcomes: &[
            ObservedOutcome::PublicationPrepared,
            ObservedOutcome::PublicationAttested,
            ObservedOutcome::PublicationComplete,
        ],
    },
    CoveragePredicate {
        retired_behavior: "fresh process and fixture cleanup",
        outcomes: &[ObservedOutcome::ProcessZero],
    },
];

fn generate_cases() -> Vec<GeneratedCase> {
    let mut programs = Vec::new();
    for topology in [TaskTopology::Independent, TaskTopology::Dependent] {
        programs.push(CaseProgram::Workflow {
            topology,
            stop: Stop::Complete,
        });
    }
    for stop in [Stop::BlockWorker, Stop::ReturnWorker] {
        programs.push(CaseProgram::Workflow {
            topology: TaskTopology::Independent,
            stop,
        });
    }
    for level in [
        ReviewLevel::Planning,
        ReviewLevel::Task,
        ReviewLevel::Cycle,
        ReviewLevel::Initiative,
        ReviewLevel::Project,
    ] {
        programs.push(CaseProgram::Workflow {
            topology: TaskTopology::Independent,
            stop: Stop::Changes(level),
        });
    }
    for retry in [RetryKind::Exact, RetryKind::Changed, RetryKind::Stale] {
        programs.push(CaseProgram::Retry(retry));
    }
    for (restart, purge) in [(false, false), (true, true)] {
        programs.push(CaseProgram::Sequence { restart, purge });
    }
    programs.extend([CaseProgram::Authority, CaseProgram::Publication]);
    programs
        .into_iter()
        .enumerate()
        .map(|(index, program)| GeneratedCase {
            ordinal: index + 1,
            id: format!("{:02}-{}", index + 1, program_id(program)),
            program,
        })
        .collect()
}

fn program_id(program: CaseProgram) -> String {
    match program {
        CaseProgram::Workflow { topology, stop } => {
            format!("workflow-{topology:?}-{stop:?}").to_ascii_lowercase()
        }
        CaseProgram::Retry(kind) => format!("retry-{kind:?}").to_ascii_lowercase(),
        CaseProgram::Sequence { restart, purge } => format!("sequence-r{restart}-p{purge}"),
        CaseProgram::Authority => "authority-failures".into(),
        CaseProgram::Publication => "publication".into(),
    }
}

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
    Case {
        ordinal: usize,
        id: String,
        program: String,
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
            Self::NonUnicodePrefix => write!(formatter, "{PREFIX_VARIABLE} is not valid Unicode"),
            Self::UnknownSeed => write!(formatter, "{SEED_VARIABLE} must equal {GENERATED_SEED}"),
            Self::InvalidPrefix => write!(
                formatter,
                "{PREFIX_VARIABLE} must be canonical positive decimal"
            ),
            Self::PrefixOverBound { maximum } => write!(
                formatter,
                "{PREFIX_VARIABLE} exceeds generated-case bound {maximum}"
            ),
            Self::Case {
                ordinal,
                id,
                program,
                detail,
            } => write!(
                formatter,
                "generated v8 case {ordinal} {id} {program:?} failed; minimal_prefix={ordinal}; {detail}; rerun={}",
                rerun_command(*ordinal)
            ),
            Self::Coverage(detail) => {
                write!(formatter, "generated v8 coverage did not close: {detail}")
            }
        }
    }
}

pub(super) fn rerun_command(prefix: usize) -> String {
    format!(
        "SURGEIST_CONFORMANCE_SCENARIO={GENERATED_SCENARIO_ID} {SEED_VARIABLE}={GENERATED_SEED} {PREFIX_VARIABLE}={prefix} cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture"
    )
}

pub(super) fn run_from_environment() -> Result<GeneratedRunSuccess, GeneratedRunError> {
    let cases = generate_cases();
    let prefix = selected_prefix(
        env::var_os(SEED_VARIABLE).as_deref(),
        env::var_os(PREFIX_VARIABLE).as_deref(),
        cases.len(),
    )?;
    let mut observed = BTreeSet::new();
    for case in cases.iter().take(prefix) {
        let case_observation = execute_case(case).map_err(|detail| GeneratedRunError::Case {
            ordinal: case.ordinal,
            id: case.id.clone(),
            program: format!("{:?}", case.program),
            detail,
        })?;
        observed.extend(case_observation.outcomes);
        eprintln!(
            "GENERATED_V8_CASE ordinal={} id={} program={:?}",
            case.ordinal, case.id, case.program
        );
    }
    if prefix == cases.len() {
        close_coverage(&observed)?;
    }
    Ok(GeneratedRunSuccess {
        executed_cases: prefix,
    })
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

fn close_coverage(observed: &BTreeSet<ObservedOutcome>) -> Result<(), GeneratedRunError> {
    let missing = COVERAGE_MAP
        .iter()
        .filter_map(|predicate| {
            let absent = predicate
                .outcomes
                .iter()
                .filter(|outcome| !observed.contains(outcome))
                .collect::<Vec<_>>();
            (!absent.is_empty()).then(|| format!("{} => {absent:?}", predicate.retired_behavior))
        })
        .collect::<Vec<_>>();
    if missing.is_empty() {
        Ok(())
    } else {
        Err(GeneratedRunError::Coverage(missing.join("; ")))
    }
}

fn execute_case(case: &GeneratedCase) -> Result<CaseObservation, String> {
    match case.program {
        CaseProgram::Workflow { topology, stop } => run_workflow(case, topology, stop),
        CaseProgram::Retry(kind) => run_retry(case, kind),
        CaseProgram::Sequence { restart, purge } => run_sequence(case, restart, purge),
        CaseProgram::Authority => run_authority(case),
        CaseProgram::Publication => run_publication(case),
    }
}

fn scenario(case: &GeneratedCase) -> Result<LifecycleScenario, String> {
    LifecycleScenario::new(&format!("generated-v8-{}", case.id), RERUN)
}

fn finish(
    scenario: LifecycleScenario,
    mut observation: CaseObservation,
) -> Result<CaseObservation, String> {
    let cleanup = scenario.finish_with_cleanup_report()?;
    if cleanup.spawned_processes != 0 || cleanup.database_residue != 0 {
        return Err(format!("cleanup remained open: {cleanup:?}"));
    }
    observation.record(ObservedOutcome::ProcessZero);
    Ok(observation)
}

fn import_and_start(
    scenario: &mut LifecycleScenario,
    topology: TaskTopology,
) -> Result<Action, String> {
    scenario.install_strict_import_packet()?;
    scenario.call(
        "admin_import",
        json!({"project_folder":"plans/P01-imported-fixture","expected_workspace_cursor":0}),
    )?;
    if topology == TaskTopology::Dependent {
        scenario.call(
            "coordinator_edit",
            json!({
                "path":"P01/I01/S01",
                "expected_generation":0,
                "document_operations":[{
                    "operation":"insert",
                    "parent_section_id":null,
                    "ordinal":2,
                    "heading":"Dependencies",
                    "body":"T01 -> T02",
                    "section_kind":"dependency"
                }],
                "dependency_operations":[]
            }),
        )?;
        scenario.publish_revision("P01/I01/S01", 1)?;
        scenario.publish_snapshot(
            "P01",
            &[
                "P01/V01".into(),
                "P01/I01/V01".into(),
                "P01/I01/S01/V02".into(),
                "P01/I01/S01/C01/V01".into(),
                "P01/I01/S01/C01/T01/V01".into(),
                "P01/I01/S01/C01/T02/V01".into(),
            ],
        )?;
    }
    scenario.call("coordinator_start", json!({"path":"P01"}))?;
    scenario.next("P01")
}

fn run_workflow(
    case: &GeneratedCase,
    topology: TaskTopology,
    stop: Stop,
) -> Result<CaseObservation, String> {
    let mut scenario = scenario(case)?;
    let mut observation = CaseObservation::default();
    let planning = import_and_start(&mut scenario, topology)?;
    let planning_prompt = scenario.prompt(&planning)?;
    if stop == Stop::Changes(ReviewLevel::Planning) {
        submit_changes(&mut scenario, &planning, &planning_prompt)?;
        observation.record(ObservedOutcome::ReviewChangesRequested(
            ReviewLevel::Planning,
        ));
        return finish(scenario, observation);
    }
    scenario.verify(&planning)?;
    scenario.submit(&planning, "accepted")?;
    observation.record(ObservedOutcome::ReviewAccepted(ReviewLevel::Planning));

    let inspected = scenario.call("coordinator_next", json!({"mode":"inspect","scope":"P01"}))?;
    let eligible = inspected
        .pointer("/structuredContent/eligible_tasks")
        .and_then(Value::as_array)
        .ok_or_else(|| scenario.decorate("task inspection omitted eligible_tasks"))?;
    match topology {
        TaskTopology::Independent if eligible.len() == 2 => {
            observation.record(ObservedOutcome::TaskIndependent)
        }
        TaskTopology::Dependent if eligible.len() == 1 => {
            observation.record(ObservedOutcome::TaskDependent)
        }
        _ => {
            return Err(scenario.decorate(format!(
                "task topology {topology:?} produced {} eligible tasks: {inspected}",
                eligible.len()
            )));
        }
    }
    let worker = scenario.next("P01")?;
    scenario.prompt(&worker)?;
    match stop {
        Stop::BlockWorker => {
            scenario.submit(&worker, "blocked")?;
            observation.record(ObservedOutcome::Blocked);
            return finish(scenario, observation);
        }
        Stop::ReturnWorker => {
            scenario.submit(&worker, "returned")?;
            observation.record(ObservedOutcome::Returned);
            return finish(scenario, observation);
        }
        _ => {}
    }
    complete_worker(&mut scenario, &worker, "first")?;
    observation.record(ObservedOutcome::Completed);
    let review = scenario.next("P01")?;
    let review_prompt = scenario.prompt(&review)?;
    if stop == Stop::Changes(ReviewLevel::Task) {
        submit_changes(&mut scenario, &review, &review_prompt)?;
        observation.record(ObservedOutcome::ReviewChangesRequested(ReviewLevel::Task));
        return finish(scenario, observation);
    }
    accept_review(&mut scenario, &review)?;
    observation.record(ObservedOutcome::ReviewAccepted(ReviewLevel::Task));

    let second = scenario.next("P01")?;
    complete_worker(&mut scenario, &second, "second")?;
    let second_review = scenario.next("P01")?;
    scenario.prompt(&second_review)?;
    accept_review(&mut scenario, &second_review)?;

    for level in [
        ReviewLevel::Cycle,
        ReviewLevel::Initiative,
        ReviewLevel::Project,
    ] {
        let scope = match level {
            ReviewLevel::Cycle => "P01/I01/S01/C01",
            ReviewLevel::Initiative => "P01/I01",
            ReviewLevel::Project => "P01",
            ReviewLevel::Planning | ReviewLevel::Task => unreachable!(),
        };
        let boundary = scenario.next(scope)?;
        if boundary.path.ends_with("/S01") {
            return Err(scenario.decorate(format!(
                "obsolete sequence review escaped lifecycle: {boundary:?}"
            )));
        }
        let prompt = scenario.prompt(&boundary)?;
        if stop == Stop::Changes(level) {
            submit_changes(&mut scenario, &boundary, &prompt)?;
            observation.record(ObservedOutcome::ReviewChangesRequested(level));
            return finish(scenario, observation);
        }
        accept_review(&mut scenario, &boundary)?;
        observation.record(ObservedOutcome::ReviewAccepted(level));
    }
    observe_concerns(&mut scenario, &mut observation)?;
    finish(scenario, observation)
}

fn complete_worker(
    scenario: &mut LifecycleScenario,
    worker: &Action,
    suffix: &str,
) -> Result<(), String> {
    if worker.role != "worker" || worker.action != "implement" {
        return Err(scenario.decorate(format!("expected worker action: {worker:?}")));
    }
    scenario.prompt(worker)?;
    scenario.commit_implementation(
        Path::new(&format!("tests/generated-{suffix}.txt")),
        &format!("{}\n", worker.path),
        &format!("test: generated {suffix} implementation"),
    )?;
    scenario.verify(worker)?;
    scenario.submit(worker, "completed")?;
    Ok(())
}

fn accept_review(scenario: &mut LifecycleScenario, review: &Action) -> Result<(), String> {
    scenario.verify(review)?;
    scenario.submit(review, "accepted")?;
    Ok(())
}

fn submit_changes(
    scenario: &mut LifecycleScenario,
    review: &Action,
    prompt: &Value,
) -> Result<(), String> {
    let text = prompt
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate("review prompt omitted text"))?;
    let finding = if review.stage == "planning_review" {
        let evidence = text
            .lines()
            .find_map(|line| line.strip_prefix("evidence "))
            .ok_or_else(|| scenario.decorate("planning review prompt omitted evidence"))?;
        let mut fields = evidence.splitn(5, ' ');
        let revision_path = fields.next().unwrap_or_default();
        let _number = fields.next();
        let _kind = fields.next();
        let section_id = fields.next().unwrap_or_default();
        json!({"revision_path":revision_path,"section_id":section_id,"severity":"high",
            "summary":"Generated lifecycle correction","detail":"Observed generated planning mismatch"})
    } else {
        let task_path = if review.stage == "task_review" {
            review.path.as_str()
        } else {
            text.lines()
                .find_map(|line| line.strip_prefix("git "))
                .and_then(|line| line.split_whitespace().next())
                .ok_or_else(|| {
                    scenario.decorate("boundary review prompt omitted task Git evidence")
                })?
        };
        json!({"task_path":task_path,"task_generation":1,"severity":"high",
            "summary":"Generated lifecycle correction","detail":"Observed generated boundary mismatch"})
    };
    let report = json!({"disposition":"changes_requested","findings":[finding]});
    let record = scenario.submit_review_recorded(review, "returned", report)?;
    match record.outcome {
        super::client::ToolCallOutcome::Success(_) => Ok(()),
        super::client::ToolCallOutcome::Failure(error) => {
            Err(scenario.decorate(format!("changes-requested submission failed: {error}")))
        }
    }
}

fn observe_concerns(
    scenario: &mut LifecycleScenario,
    observation: &mut CaseObservation,
) -> Result<(), String> {
    for (arguments, outcome, marker) in [
        (
            json!({"concern":"workspace"}),
            ObservedOutcome::WorkspaceConcern,
            Some("registered=true allocation_cursor=1 projects=1"),
        ),
        (
            json!({"concern":"scope","path":"P01"}),
            ObservedOutcome::ScopeConcern,
            Some("changes_requested_evidence=0"),
        ),
        (
            json!({"concern":"review_records","path":"P01"}),
            ObservedOutcome::ReviewRecordsConcern,
            Some("evidence_total=1"),
        ),
        (
            json!({"concern":"recovery","path":"P01"}),
            ObservedOutcome::RecoveryConcern,
            None,
        ),
    ] {
        let result = scenario.call("coordinator_status", arguments)?;
        let valid = if let Some(marker) = marker {
            result.get("structuredContent").is_none()
                && result
                    .pointer("/content/0/text")
                    .and_then(Value::as_str)
                    .is_some_and(|text| text.contains(marker))
        } else {
            result
                .pointer("/structuredContent/items")
                .and_then(Value::as_array)
                .is_some()
                && result.pointer("/structuredContent/next").is_some()
                && result.pointer("/content/0").is_none()
        };
        if !valid {
            return Err(
                scenario.decorate(format!("status concern representation drifted: {result}"))
            );
        }
        observation.record(outcome);
    }
    Ok(())
}

fn run_retry(case: &GeneratedCase, kind: RetryKind) -> Result<CaseObservation, String> {
    let mut scenario = scenario(case)?;
    let mut observation = CaseObservation::default();
    let review = import_and_start(&mut scenario, TaskTopology::Independent)?;
    let prompt = scenario.prompt(&review)?;
    scenario.verify(&review)?;
    let accepted = scenario.submit(&review, "accepted")?;
    match kind {
        RetryKind::Exact => {
            let retry = scenario.submit(&review, "accepted")?;
            if retry != accepted {
                return Err(scenario.decorate("exact retry changed receipt"));
            }
            observation.record(ObservedOutcome::ExactRetry);
        }
        RetryKind::Changed => {
            let error = scenario.call_rejected(
                "coordinator_submit",
                changed_review_request(&review, &prompt)?,
            )?;
            require_failure(&scenario, &error, "coordination_rejected")?;
            observation.record(ObservedOutcome::ChangedRetryRejected);
        }
        RetryKind::Stale => {
            let worker = scenario.next("P01")?;
            scenario.submit(&worker, "returned")?;
            let replacement = scenario.next("P01")?;
            if replacement.generation <= worker.generation {
                return Err(scenario.decorate("returned assignment did not advance generation"));
            }
            let error = scenario.call_rejected("worker_prompt", guard(&worker))?;
            require_failure(&scenario, &error, "coordination_rejected")?;
            observation.record(ObservedOutcome::StaleRetryRejected);
        }
    }
    finish(scenario, observation)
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
    let _number = fields.next();
    let _kind = fields.next();
    let section_id = fields.next().ok_or("evidence omitted section")?;
    Ok(
        json!({"path":review.path,"generation":review.generation,"context_digest":review.context_digest,"outcome":{
            "disposition":"changes_requested","report":{"kind":"planning","disposition":"changes_requested","findings":[{
                "revision_path":revision_path,"section_id":section_id,"severity":"high","summary":"Changed retry","detail":"Changed occupied retry key"
            }]}
        }}),
    )
}

fn run_sequence(
    case: &GeneratedCase,
    restart: bool,
    purge: bool,
) -> Result<CaseObservation, String> {
    let mut scenario = scenario(case)?;
    let mut observation = CaseObservation::default();
    let author = scenario.start("P01", "Generated Reviewed Sequence")?;
    scenario.insert_objective("P01", "Review generated sequence declarations.")?;
    for (path, title) in [("P01/I01", "Initiative"), ("P01/I01/S01", "Sequence")] {
        scenario.create_document_from_author(path, title, &author)?;
        scenario.insert_objective(path, &format!("Complete {path}."))?;
    }
    scenario.call("coordinator_edit", json!({
        "path":"P01/I01/S01","expected_generation":1,"document_operations":[],"dependency_operations":[],
        "sequence_operations":[declaration("First"),declaration("Second"),declaration("Dependent"),
            {"operation":"add_predecessor","cycle_path":"P01/I01/S01/C03","depends_on":"P01/I01/S01/C01"}],
        "expected_workspace_cursor":3
    }))?;
    scenario.publish_revision("P01", 1)?;
    scenario.publish_revision("P01/I01", 1)?;
    scenario.publish_revision("P01/I01/S01", 2)?;
    scenario.publish_snapshot(
        "P01",
        &[
            "P01/V01".into(),
            "P01/I01/V01".into(),
            "P01/I01/S01/V01".into(),
        ],
    )?;
    scenario.submit(&author, "completed")?;
    let review = scenario.next("P01")?;
    scenario.prompt(&review)?;
    scenario.verify(&review)?;
    scenario.submit(&review, "accepted")?;
    let inspect = scenario.call(
        "coordinator_next",
        json!({"mode":"inspect","scope":"P01/I01/S01"}),
    )?;
    let cycles = inspect
        .pointer("/structuredContent/available_cycles")
        .and_then(Value::as_array)
        .ok_or_else(|| scenario.decorate("sequence inspect omitted available cycles"))?;
    if cycles.len() != 2 {
        return Err(scenario.decorate(format!(
            "expected two independent available cycles: {inspect}"
        )));
    }
    observation.record(ObservedOutcome::SequenceAvailable);
    let request = cycles[0]
        .get("materialize_request")
        .cloned()
        .ok_or_else(|| scenario.decorate("cycle omitted materialize request"))?;
    let mut stale = cycles[1]
        .get("materialize_request")
        .cloned()
        .ok_or_else(|| scenario.decorate("cycle omitted stale request"))?;
    let materialized = scenario.call("coordinator_create", request.clone())?;
    observation.record(ObservedOutcome::SequenceMaterialized);
    if scenario.call("coordinator_create", request)? != materialized {
        return Err(scenario.decorate("exact materialization retry changed receipt"));
    }
    observation.record(ObservedOutcome::SequenceExactRetry);
    stale["availability_digest"] = json!(format!("sha256:{}", "0".repeat(64)));
    let error = scenario.call_rejected("coordinator_create", stale)?;
    require_failure(&scenario, &error, "authorization_denied")?;
    observation.record(ObservedOutcome::SequenceStaleRejected);
    if restart {
        scenario.restart()?;
        observation.record(ObservedOutcome::Restarted);
    }
    if purge {
        let preview = scenario.call("admin_purge", json!({"path":"P01"}))?;
        let confirmation = preview
            .pointer("/structuredContent/confirmation")
            .and_then(Value::as_str)
            .ok_or_else(|| scenario.decorate("purge preview omitted confirmation"))?
            .to_owned();
        let result = scenario.call(
            "admin_purge",
            json!({"path":"P01","confirmation":confirmation}),
        )?;
        if result
            .pointer("/structuredContent/purged")
            .and_then(Value::as_bool)
            != Some(true)
        {
            return Err(scenario.decorate("purge did not report true"));
        }
        observation.record(ObservedOutcome::Purged);
    }
    finish(scenario, observation)
}

fn declaration(title: &str) -> Value {
    json!({"operation":"declare_cycle","title":title,"outcome":"Execute generated lifecycle coverage","repository":"surgeist-agent","specification_sections":["P09-S09.2"],"entry_conditions":["Reviewed sequence"],"exit_evidence":["Observed public state"],"handoff":"Generated successor"})
}

fn run_authority(case: &GeneratedCase) -> Result<CaseObservation, String> {
    let mut scenario = scenario(case)?;
    let mut observation = CaseObservation::default();
    let author = scenario.start("P01", "Authority")?;
    let foreign = scenario.add_repository("foreign-authority")?;
    let cross = scenario.call_from_rejected(
        &foreign,
        "coordinator_status",
        json!({"concern":"scope","path":"P01"}),
    )?;
    require_failure(&scenario, &cross, "stale_workspace")?;
    observation.record(ObservedOutcome::CrossWorkspaceRejected);
    scenario.create_project_from(&foreign, "P01", "Foreign authority")?;
    let denied = scenario.call_from_rejected(&foreign, "coordinator_prompt", guard(&author))?;
    require_failure(&scenario, &denied, "authorization_denied")?;
    observation.record(ObservedOutcome::AuthorizationRejected);
    finish(scenario, observation)
}

fn run_publication(case: &GeneratedCase) -> Result<CaseObservation, String> {
    let mut scenario = scenario(case)?;
    let mut observation = CaseObservation::default();
    scenario.install_strict_import_packet()?;
    scenario.call(
        "admin_import",
        json!({"project_folder":"plans/P01-imported-fixture","expected_workspace_cursor":0}),
    )?;
    scenario.call(
        "coordinator_edit",
        json!({
            "path":"P01",
            "expected_generation":0,
            "document_operations":[{
                "operation":"insert",
                "parent_section_id":null,
                "ordinal":2,
                "heading":"Generated lifecycle coverage",
                "body":"Exercise the generated publication path.",
                "section_kind":"acceptance"
            }],
            "dependency_operations":[]
        }),
    )?;
    scenario.publish_revision("P01", 1)?;
    scenario.publish_snapshot(
        "P01",
        &[
            "P01/V02".into(),
            "P01/I01/V01".into(),
            "P01/I01/S01/V01".into(),
            "P01/I01/S01/C01/V01".into(),
            "P01/I01/S01/C01/T01/V01".into(),
            "P01/I01/S01/C01/T02/V01".into(),
        ],
    )?;
    scenario.call("coordinator_start", json!({"path":"P01"}))?;
    let planning = scenario.next("P01")?;
    scenario.prompt(&planning)?;
    accept_review(&mut scenario, &planning)?;
    for suffix in ["one", "two"] {
        let worker = scenario.next("P01")?;
        complete_worker(&mut scenario, &worker, suffix)?;
        let review = scenario.next("P01")?;
        scenario.prompt(&review)?;
        accept_review(&mut scenario, &review)?;
    }
    for scope in ["P01/I01/S01/C01", "P01/I01", "P01"] {
        let review = scenario.next(scope)?;
        scenario.prompt(&review)?;
        accept_review(&mut scenario, &review)?;
    }
    let generation = scenario.next("P01")?;
    if generation.stage != "generated_planning_snapshot" {
        return Err(scenario.decorate(format!("expected generation action: {generation:?}")));
    }
    scenario.prompt(&generation)?;
    let preview = scenario.call(
        "coordinator_generate",
        json!({"path":"P01","mode":"preview"}),
    )?;
    let text = preview
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate("generation preview omitted text"))?;
    let basis = generation_basis(text)?;
    let snapshot_digest = basis
        .get("snapshot_digest")
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate("generation basis omitted snapshot digest"))?
        .to_owned();
    scenario.call(
        "coordinator_generate",
        json!({"path":"P01","mode":"apply","basis":basis}),
    )?;
    scenario.verify(&generation)?;
    scenario.submit(&generation, "completed")?;
    let publication = scenario.next("P01")?;
    if publication.stage != "authorized_publication" {
        return Err(scenario.decorate(format!("expected publication action: {publication:?}")));
    }
    scenario.prompt(&publication)?;
    let prepared = scenario.call("coordinator_publish", json!({"command":{"operation":"publication_prepare","path":"P01","target":{"target":"fsck"},"snapshot_digest":snapshot_digest}}))?;
    let prep = prepared
        .pointer("/structuredContent/publication_preparation")
        .ok_or_else(|| scenario.decorate("publication omitted preparation"))?;
    let expected_head = prep
        .get("expected_head")
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate("preparation omitted head"))?;
    let digest = prep
        .get("prepared_operation_digest")
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate("preparation omitted digest"))?;
    observation.record(ObservedOutcome::PublicationPrepared);
    scenario.call("coordinator_publish", json!({"command":{"operation":"publication_attestation","path":"P01","target":{"target":"fsck"},"snapshot_digest":snapshot_digest,"expected_head":expected_head,"prepared_operation_digest":digest,"one_use_proof":"generated-v8-publication"}}))?;
    observation.record(ObservedOutcome::PublicationAttested);
    scenario.verify(&publication)?;
    scenario.submit(&publication, "completed")?;
    let status = scenario.call(
        "coordinator_status",
        json!({"concern":"scope","path":"P01"}),
    )?;
    let text = status
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate("complete status omitted text"))?;
    if !text
        .lines()
        .next()
        .is_some_and(|line| line.starts_with("P01 stage=complete "))
    {
        return Err(scenario.decorate(format!("publication did not complete lifecycle: {text}")));
    }
    observation.record(ObservedOutcome::PublicationComplete);
    finish(scenario, observation)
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
    Ok(
        json!({"snapshot_digest":fields[0],"candidate_digest":fields[1],"drift_digest":fields[2],"drift":text.lines().take_while(|line| !line.starts_with("--basis ")).map(|line| {
        let (kind,path)=line.split_once(' ').unwrap_or(("?","\"\"")); json!({"kind":match kind{"A"=>"added","M"=>"modified","D"=>"deleted",_=>"unexpected"},"path":serde_json::from_str::<String>(path).unwrap_or_default()})
    }).collect::<Vec<_>>() }),
    )
}

fn guard(action: &Action) -> Value {
    json!({"path":action.path,"generation":action.generation,"context_digest":action.context_digest})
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
