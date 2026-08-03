use std::{collections::BTreeSet, env, ffi::OsStr, fmt, str::FromStr};

use super::{
    generated_lifecycle_coverage::{
        GeneratedCoverageAudit, ObservedLifecycleReceipt, ReceiptObservationError,
    },
    generated_lifecycle_covering::{GeneratedCovering, derive_generated_covering},
    generated_lifecycle_model::{ExecutedLifecycleReceipt, FrozenSeed},
    generated_lifecycle_observation::ReceiptMismatch,
    generated_lifecycle_receipt::GeneratedReceiptSelection,
    generated_lifecycle_templates::{GeneratedTemplates, generated_templates},
    scenario_runner::{
        GeneratedObservationMutation,
        run_validated_scenario_for_generated_receipt_test_with_observation_mutation,
        run_validated_scenario_with_open_planning_finding_for_generated_receipt_test,
    },
};

pub(super) const GENERATED_SCENARIO_ID: &str = "generated-lifecycle-model";
const SEED_VARIABLE: &str = "SURGEIST_CONFORMANCE_GENERATED_SEED";
const PREFIX_VARIABLE: &str = "SURGEIST_CONFORMANCE_GENERATED_PREFIX";

pub(super) const fn generated_filter_variables() -> (&'static str, &'static str) {
    (SEED_VARIABLE, PREFIX_VARIABLE)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GeneratedFilter {
    All,
    Prefix(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FilterError {
    Partial,
    NonUnicodeSeed,
    NonUnicodePrefix,
    UnknownSeed,
    Zero,
    Signed,
    Padded,
    Malformed,
    Overflow,
    OverBound { maximum: usize },
}

impl fmt::Display for FilterError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Partial => write!(
                formatter,
                "{SEED_VARIABLE} and {PREFIX_VARIABLE} must be both absent or both present"
            ),
            Self::NonUnicodeSeed => write!(formatter, "{SEED_VARIABLE} is not valid Unicode"),
            Self::NonUnicodePrefix => {
                write!(formatter, "{PREFIX_VARIABLE} is not valid Unicode")
            }
            Self::UnknownSeed => write!(
                formatter,
                "{SEED_VARIABLE} must equal {}",
                FrozenSeed::from_compatibility().as_str()
            ),
            Self::Zero => write!(formatter, "{PREFIX_VARIABLE} must be positive"),
            Self::Signed => write!(formatter, "{PREFIX_VARIABLE} must be unsigned"),
            Self::Padded => write!(formatter, "{PREFIX_VARIABLE} must not be zero-padded"),
            Self::Malformed => write!(
                formatter,
                "{PREFIX_VARIABLE} must contain only canonical decimal digits"
            ),
            Self::Overflow => write!(formatter, "{PREFIX_VARIABLE} overflows usize"),
            Self::OverBound { maximum } => write!(
                formatter,
                "{PREFIX_VARIABLE} exceeds selected-case bound {maximum}"
            ),
        }
    }
}

pub(super) fn parse_filter(
    seed: Option<&OsStr>,
    prefix: Option<&OsStr>,
    maximum: usize,
) -> Result<GeneratedFilter, FilterError> {
    let (seed, prefix) = match (seed, prefix) {
        (None, None) => return Ok(GeneratedFilter::All),
        (Some(seed), Some(prefix)) => (seed, prefix),
        _ => return Err(FilterError::Partial),
    };
    let seed = seed.to_str().ok_or(FilterError::NonUnicodeSeed)?;
    let prefix = prefix.to_str().ok_or(FilterError::NonUnicodePrefix)?;
    FrozenSeed::from_str(seed).map_err(|_| FilterError::UnknownSeed)?;
    let bytes = prefix.as_bytes();
    if bytes.is_empty() {
        return Err(FilterError::Malformed);
    }
    if matches!(bytes[0], b'+' | b'-') {
        return Err(FilterError::Signed);
    }
    if bytes[0] == b'0' {
        return if bytes.len() == 1 {
            Err(FilterError::Zero)
        } else {
            Err(FilterError::Padded)
        };
    }
    if !bytes.iter().all(u8::is_ascii_digit) {
        return Err(FilterError::Malformed);
    }
    let parsed = prefix.parse::<usize>().map_err(|_| FilterError::Overflow)?;
    if parsed > maximum {
        return Err(FilterError::OverBound { maximum });
    }
    Ok(GeneratedFilter::Prefix(parsed))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ExecutionMode {
    Normal,
    Minimization,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ReceiptFailure {
    case_ordinal: usize,
    case: String,
    step: String,
    mismatch: ReceiptMismatch,
}

impl ReceiptFailure {
    pub(super) fn new(
        case_ordinal: usize,
        case: impl Into<String>,
        step: impl Into<String>,
        mismatch: ReceiptMismatch,
    ) -> Self {
        Self {
            case_ordinal,
            case: case.into(),
            step: step.into(),
            mismatch,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PrefixEvidence {
    requested_prefix: usize,
    executed_cases: usize,
    process_starts: usize,
    receipt_count: usize,
    fixture_roots: Vec<String>,
    failure: Option<ReceiptFailure>,
}

impl PrefixEvidence {
    pub(super) fn passing(
        executed_cases: usize,
        process_starts: usize,
        receipt_count: usize,
        fixture_roots: Vec<String>,
    ) -> Self {
        Self {
            requested_prefix: executed_cases,
            executed_cases,
            process_starts,
            receipt_count,
            fixture_roots,
            failure: None,
        }
    }

    pub(super) fn failing(
        executed_cases: usize,
        process_starts: usize,
        receipt_count: usize,
        fixture_roots: Vec<String>,
        failure: ReceiptFailure,
        requested_prefix: usize,
    ) -> Self {
        Self {
            requested_prefix,
            executed_cases,
            process_starts,
            receipt_count,
            fixture_roots,
            failure: Some(failure),
        }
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
pub(super) struct FailureDiagnostic {
    original_length: usize,
    minimal_prefix: usize,
    evaluations: usize,
    predecessor_passed: bool,
    failure: ReceiptFailure,
}

impl FailureDiagnostic {
    pub(super) const fn original_length(&self) -> usize {
        self.original_length
    }

    pub(super) const fn minimal_prefix(&self) -> usize {
        self.minimal_prefix
    }

    pub(super) const fn evaluations(&self) -> usize {
        self.evaluations
    }

    pub(super) const fn predecessor_passed(&self) -> bool {
        self.predecessor_passed
    }

    pub(super) fn failing_case(&self) -> &str {
        &self.failure.case
    }

    pub(super) fn failing_step(&self) -> &str {
        &self.failure.step
    }

    pub(super) const fn receipt_mismatch(&self) -> ReceiptMismatch {
        self.failure.mismatch
    }
}

impl fmt::Display for FailureDiagnostic {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "seed={} original_length={} minimal_prefix={} failing_case={} failing_step={} \
receipt_mismatch={:?} predecessor_passed={} evaluations={} rerun={}",
            FrozenSeed::from_compatibility().as_str(),
            self.original_length,
            self.minimal_prefix,
            self.failure.case,
            self.failure.step,
            self.failure.mismatch,
            self.predecessor_passed,
            self.evaluations,
            rerun_command(self.minimal_prefix),
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum GeneratedRunError {
    Filter(FilterError),
    Executor(String),
    Evidence(String),
    ReceiptMismatch(FailureDiagnostic),
}

impl fmt::Display for GeneratedRunError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Filter(error) => write!(formatter, "generated filter rejected: {error}"),
            Self::Executor(error) => {
                write!(formatter, "generated prefix execution failed: {error}")
            }
            Self::Evidence(error) => {
                write!(formatter, "generated execution evidence rejected: {error}")
            }
            Self::ReceiptMismatch(diagnostic) => diagnostic.fmt(formatter),
        }
    }
}

pub(super) fn rerun_command(prefix: usize) -> String {
    format!(
        "SURGEIST_CONFORMANCE_SCENARIO={GENERATED_SCENARIO_ID} \
{SEED_VARIABLE}={} {PREFIX_VARIABLE}={prefix} \
cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture",
        FrozenSeed::from_compatibility().as_str(),
    )
}

pub(super) fn execute_with<F>(
    selected_count: usize,
    minimization_evaluation_bound: usize,
    seed: Option<&OsStr>,
    prefix: Option<&OsStr>,
    mut executor: F,
) -> Result<GeneratedRunSuccess, GeneratedRunError>
where
    F: FnMut(usize, ExecutionMode) -> Result<PrefixEvidence, String>,
{
    let filter = parse_filter(seed, prefix, selected_count).map_err(GeneratedRunError::Filter)?;
    let requested = match filter {
        GeneratedFilter::All => selected_count,
        GeneratedFilter::Prefix(prefix) => prefix,
    };
    if requested == 0 || requested > minimization_evaluation_bound {
        return Err(GeneratedRunError::Evidence(format!(
            "requested prefix {requested} exceeds derived minimization evaluation bound \
{minimization_evaluation_bound}"
        )));
    }
    let mut observed_fixtures = BTreeSet::new();
    let initial =
        executor(requested, ExecutionMode::Normal).map_err(GeneratedRunError::Executor)?;
    let failure = validate_evidence(initial, requested, &mut observed_fixtures)?;
    let Some(_) = failure else {
        return Ok(GeneratedRunSuccess {
            executed_cases: requested,
        });
    };

    let mut predecessor_passed = false;
    for evaluation in 1..=requested {
        if evaluation > minimization_evaluation_bound {
            return Err(GeneratedRunError::Evidence(format!(
                "minimization exceeded derived evaluation bound {minimization_evaluation_bound}"
            )));
        }
        let evidence = executor(evaluation, ExecutionMode::Minimization)
            .map_err(GeneratedRunError::Executor)?;
        match validate_evidence(evidence, evaluation, &mut observed_fixtures)? {
            None => predecessor_passed = true,
            Some(failure) => {
                if failure.case_ordinal != evaluation {
                    return Err(GeneratedRunError::Evidence(format!(
                        "prefix {evaluation} reported nonminimal failing case {}",
                        failure.case_ordinal
                    )));
                }
                if evaluation > 1 && !predecessor_passed {
                    return Err(GeneratedRunError::Evidence(format!(
                        "prefix {evaluation} omitted passing predecessor {}",
                        evaluation - 1
                    )));
                }
                return Err(GeneratedRunError::ReceiptMismatch(FailureDiagnostic {
                    original_length: requested,
                    minimal_prefix: evaluation,
                    evaluations: evaluation,
                    predecessor_passed: evaluation > 1,
                    failure,
                }));
            }
        }
    }
    Err(GeneratedRunError::Evidence(
        "original receipt mismatch did not reproduce in fresh ordered prefixes".to_owned(),
    ))
}

fn validate_evidence(
    evidence: PrefixEvidence,
    requested: usize,
    observed_fixtures: &mut BTreeSet<String>,
) -> Result<Option<ReceiptFailure>, GeneratedRunError> {
    if evidence.requested_prefix != requested {
        return Err(GeneratedRunError::Evidence(format!(
            "executor reported prefix {} for requested prefix {requested}",
            evidence.requested_prefix
        )));
    }
    if evidence.executed_cases == 0 || evidence.executed_cases > requested {
        return Err(GeneratedRunError::Evidence(format!(
            "requested prefix {requested} executed invalid case count {}",
            evidence.executed_cases
        )));
    }
    if evidence.process_starts != evidence.executed_cases {
        return Err(GeneratedRunError::Evidence(format!(
            "executed {} cases through {} production processes",
            evidence.executed_cases, evidence.process_starts
        )));
    }
    if evidence.receipt_count != evidence.executed_cases {
        return Err(GeneratedRunError::Evidence(format!(
            "executed {} cases produced {} receipts",
            evidence.executed_cases, evidence.receipt_count
        )));
    }
    if evidence.fixture_roots.len() != evidence.executed_cases {
        return Err(GeneratedRunError::Evidence(format!(
            "executed {} cases used {} fixtures",
            evidence.executed_cases,
            evidence.fixture_roots.len()
        )));
    }
    for fixture in evidence.fixture_roots {
        if fixture.is_empty() || !observed_fixtures.insert(fixture) {
            return Err(GeneratedRunError::Evidence(
                "every case and minimization rerun must use one globally fresh fixture".to_owned(),
            ));
        }
    }
    match evidence.failure {
        None if evidence.executed_cases != requested => Err(GeneratedRunError::Evidence(format!(
            "passing prefix {requested} stopped after {} cases",
            evidence.executed_cases
        ))),
        None => Ok(None),
        Some(failure)
            if failure.case_ordinal == evidence.executed_cases
                && !failure.case.is_empty()
                && !failure.step.is_empty() =>
        {
            Ok(Some(failure))
        }
        Some(_) => Err(GeneratedRunError::Evidence(
            "receipt mismatch is not bound to the last executed case and step".to_owned(),
        )),
    }
}

pub(super) fn run_from_environment() -> Result<GeneratedRunSuccess, GeneratedRunError> {
    run_with_observer(
        env::var_os(SEED_VARIABLE).as_deref(),
        env::var_os(PREFIX_VARIABLE).as_deref(),
        None,
        |receipt| receipt,
    )
}

fn run_with_observer<F>(
    seed: Option<&OsStr>,
    prefix: Option<&OsStr>,
    observation_mutation: Option<GeneratedObservationMutation>,
    mut observe: F,
) -> Result<GeneratedRunSuccess, GeneratedRunError>
where
    F: FnMut(ExecutedLifecycleReceipt) -> ExecutedLifecycleReceipt,
{
    let covering = derive_generated_covering()
        .map_err(|error| GeneratedRunError::Evidence(format!("covering: {error:?}")))?;
    let templates = generated_templates()
        .map_err(|error| GeneratedRunError::Evidence(format!("templates: {error:?}")))?;
    let selected_count = covering.selected().len();
    execute_with(
        selected_count,
        covering.bounds().minimization_evaluation_bound(),
        seed,
        prefix,
        |requested, mode| {
            execute_production_prefix(
                &covering,
                &templates,
                requested,
                mode,
                observation_mutation,
                &mut observe,
            )
            .map(|execution| execution.evidence)
        },
    )
}

#[cfg(test)]
pub(super) fn run_with_corrupted_production_observation_for_test<F>(
    seed: Option<&OsStr>,
    prefix: Option<&OsStr>,
    mut corrupt: F,
) -> Result<GeneratedRunSuccess, GeneratedRunError>
where
    F: FnMut(&ExecutedLifecycleReceipt) -> ExecutedLifecycleReceipt,
{
    run_with_observer(seed, prefix, None, |receipt| corrupt(&receipt))
}

#[cfg(test)]
pub(super) fn run_with_production_observation_mutation_for_test(
    prefix: usize,
    mutation: GeneratedObservationMutation,
) -> Result<GeneratedRunSuccess, GeneratedRunError> {
    let prefix = prefix.to_string();
    run_with_observer(
        Some(OsStr::new(FrozenSeed::from_compatibility().as_str())),
        Some(OsStr::new(&prefix)),
        Some(mutation),
        |receipt| receipt,
    )
}

#[cfg(test)]
pub(super) fn production_receipt_mismatch_for_test<F>(
    prefix: usize,
    mut corrupt: F,
) -> Result<Option<ReceiptMismatch>, String>
where
    F: FnMut(&ExecutedLifecycleReceipt) -> ExecutedLifecycleReceipt,
{
    let covering = derive_generated_covering().map_err(|error| format!("covering: {error:?}"))?;
    let templates = generated_templates().map_err(|error| format!("templates: {error:?}"))?;
    let evidence = execute_production_prefix(
        &covering,
        &templates,
        prefix,
        ExecutionMode::Normal,
        None,
        &mut |receipt| corrupt(&receipt),
    )?
    .evidence;
    Ok(evidence.failure.map(|failure| failure.mismatch))
}

struct ProductionPrefixExecution {
    evidence: PrefixEvidence,
    audit: Option<GeneratedCoverageAudit>,
}

fn execute_production_prefix<F>(
    covering: &GeneratedCovering,
    templates: &GeneratedTemplates,
    requested: usize,
    _mode: ExecutionMode,
    observation_mutation: Option<GeneratedObservationMutation>,
    observe: &mut F,
) -> Result<ProductionPrefixExecution, String>
where
    F: FnMut(ExecutedLifecycleReceipt) -> ExecutedLifecycleReceipt,
{
    let mut fixture_roots = Vec::with_capacity(requested);
    let mut observed_receipts = Vec::with_capacity(requested);
    for (index, selected) in covering.selected().iter().take(requested).enumerate() {
        let case_ordinal = index + 1;
        let case = selected.case();
        let template = templates
            .families()
            .iter()
            .find(|template| template.family() == case.prefix().family())
            .ok_or_else(|| format!("selected case {case_ordinal} has no template family"))?;
        let prefix_index = case
            .prefix()
            .ordinal()
            .checked_sub(1)
            .ok_or_else(|| format!("selected case {case_ordinal} has zero template ordinal"))?;
        let scenario = template
            .prefixes()
            .get(prefix_index)
            .ok_or_else(|| format!("selected case {case_ordinal} has no validated prefix"))?;
        let capability = template
            .capabilities()
            .get(prefix_index)
            .ok_or_else(|| format!("selected case {case_ordinal} has no capability"))?;
        if scenario.document().id() != case.prefix().id() {
            return Err(format!(
                "selected case {case_ordinal} prefix identity diverged from validated schema-v1"
            ));
        }
        let selection = GeneratedReceiptSelection::for_capability(
            covering.seed(),
            case_ordinal,
            template.family(),
            scenario.document().id(),
            capability,
        );
        let contains_request_correction = scenario
            .document()
            .steps()
            .iter()
            .any(|step| step.id() == "request-correction-call");
        let report = if contains_request_correction {
            run_validated_scenario_with_open_planning_finding_for_generated_receipt_test(
                scenario,
                selection,
                observation_mutation,
                "request-correction-call",
                "finding-request-correction",
                "P01",
            )
        } else {
            run_validated_scenario_for_generated_receipt_test_with_observation_mutation(
                scenario,
                selection,
                observation_mutation,
            )
        }
        .map_err(|error| {
            format!(
                "selected case {case_ordinal} family={} prefix={} step={}: {error}",
                template.family().as_str(),
                scenario.document().id(),
                capability.call_id(),
            )
        })?;
        fixture_roots.push(report.fixture_root().to_string_lossy().into_owned());
        let [receipt] = report.generated_lifecycle_receipts() else {
            return Err(format!(
                "selected case {case_ordinal} emitted {} receipts",
                report.generated_lifecycle_receipts().len()
            ));
        };
        let observed = observe(receipt.clone());
        match ObservedLifecycleReceipt::after_cleanup(
            case_ordinal,
            observed,
            case,
            report.process_live_after_cleanup(),
            report.fixture_root(),
        ) {
            Ok(receipt) => observed_receipts.push(receipt),
            Err(ReceiptObservationError::Semantic(mismatch)) => {
                return Ok(ProductionPrefixExecution {
                    evidence: PrefixEvidence::failing(
                        case_ordinal,
                        case_ordinal,
                        case_ordinal,
                        fixture_roots,
                        ReceiptFailure::new(
                            case_ordinal,
                            case.prefix().id(),
                            capability.call_id(),
                            mismatch,
                        ),
                        requested,
                    ),
                    audit: None,
                });
            }
            Err(ReceiptObservationError::CleanupOpen) => {
                return Err(format!(
                    "selected case {case_ordinal} did not close process and fixture cleanup"
                ));
            }
        }
    }
    let audit = GeneratedCoverageAudit::from_observed(observed_receipts)
        .map_err(|error| format!("generated coverage inventory: {error:?}"))?;
    if requested == covering.selected().len() {
        let report = audit
            .clone()
            .close()
            .map_err(|error| format!("generated coverage closure: {error:?}"))?;
        eprint!("{}", String::from_utf8_lossy(report.report_bytes()));
    }
    Ok(ProductionPrefixExecution {
        evidence: PrefixEvidence::passing(requested, requested, requested, fixture_roots),
        audit: Some(audit),
    })
}

#[cfg(test)]
pub(super) fn run_full_coverage_audit_for_test() -> Result<GeneratedCoverageAudit, String> {
    let covering = derive_generated_covering().map_err(|error| format!("covering: {error:?}"))?;
    let templates = generated_templates().map_err(|error| format!("templates: {error:?}"))?;
    let execution = execute_production_prefix(
        &covering,
        &templates,
        covering.selected().len(),
        ExecutionMode::Normal,
        None,
        &mut |receipt| receipt,
    )?;
    if let Some(failure) = execution.evidence.failure.as_ref() {
        return Err(format!(
            "full generated execution produced a receipt mismatch: case={} prefix={} step={} mismatch={:?}",
            failure.case_ordinal, failure.case, failure.step, failure.mismatch,
        ));
    }
    execution
        .audit
        .ok_or_else(|| "full generated execution omitted its coverage audit".to_owned())
}
