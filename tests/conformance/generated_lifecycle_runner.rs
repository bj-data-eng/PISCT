use std::{env, ffi::OsStr, fmt};

use serde_json::{Value, json};

use super::{Action, LifecycleScenario};

pub(super) const GENERATED_SCENARIO_ID: &str = "generated-lifecycle-model";
pub(super) const GENERATED_SEED: &str = "5040342d47454e31";
const SEED_VARIABLE: &str = "SURGEIST_CONFORMANCE_GENERATED_SEED";
const PREFIX_VARIABLE: &str = "SURGEIST_CONFORMANCE_GENERATED_PREFIX";
const CASE_COUNT: usize = GENERATED_CASES.len();
const RERUN: &str = "SURGEIST_CONFORMANCE_SCENARIO=generated-lifecycle-model \
cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture";

struct GeneratedCase {
    id: &'static str,
    legacy_behavior: &'static str,
    current_invariant: &'static str,
    run: fn() -> Result<(), String>,
}

const GENERATED_CASES: [GeneratedCase; 6] = [
    GeneratedCase {
        id: "fresh-authoring-return",
        legacy_behavior: "fresh lifecycle",
        current_invariant: "allocated P author checkout returns through the public submission flow",
        run: run_fresh_authoring_return,
    },
    GeneratedCase {
        id: "imported-planning-candidate",
        legacy_behavior: "imported candidate",
        current_invariant: "strict manifest v2 import starts one exact frozen planning review",
        run: run_imported_planning_candidate,
    },
    GeneratedCase {
        id: "reservation-return-reseed",
        legacy_behavior: "reservation and return",
        current_invariant: "returned worker checkout is reseeded with a new guarded assignment",
        run: run_reservation_return_reseed,
    },
    GeneratedCase {
        id: "structured-review-correction",
        legacy_behavior: "correction and invalidation",
        current_invariant: "changes-requested planning review records real v8 evidence and reseeding",
        run: run_structured_review_correction,
    },
    GeneratedCase {
        id: "selectable-reviewed-closure",
        legacy_behavior: "post-holistic publication",
        current_invariant: "two independent task branches close through real task and ancestor reviews",
        run: run_selectable_reviewed_closure,
    },
    GeneratedCase {
        id: "reviewed-sequence-authority",
        legacy_behavior: "cross-workspace authority",
        current_invariant: "direct and follower sequence operations preserve one public authority",
        run: run_reviewed_sequence_authority,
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
    PrefixOverBound,
    Case {
        ordinal: usize,
        id: &'static str,
        legacy_behavior: &'static str,
        current_invariant: &'static str,
        detail: String,
    },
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
            Self::PrefixOverBound => write!(
                formatter,
                "{PREFIX_VARIABLE} exceeds current v8 generated-case bound {CASE_COUNT}"
            ),
            Self::Case {
                ordinal,
                id,
                legacy_behavior,
                current_invariant,
                detail,
            } => write!(
                formatter,
                "generated v8 case {ordinal}/{CASE_COUNT} {id} failed; legacy_behavior={legacy_behavior:?} \
current_invariant={current_invariant:?}; {detail}; rerun={}",
                rerun_command(*ordinal)
            ),
        }
    }
}

pub(super) fn rerun_command(prefix: usize) -> String {
    format!(
        "SURGEIST_CONFORMANCE_SCENARIO={GENERATED_SCENARIO_ID} \
{SEED_VARIABLE}={GENERATED_SEED} {PREFIX_VARIABLE}={prefix} \
cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture"
    )
}

pub(super) fn run_from_environment() -> Result<GeneratedRunSuccess, GeneratedRunError> {
    let prefix = selected_prefix(
        env::var_os(SEED_VARIABLE).as_deref(),
        env::var_os(PREFIX_VARIABLE).as_deref(),
    )?;
    for (index, case) in GENERATED_CASES.iter().take(prefix).enumerate() {
        (case.run)().map_err(|detail| GeneratedRunError::Case {
            ordinal: index + 1,
            id: case.id,
            legacy_behavior: case.legacy_behavior,
            current_invariant: case.current_invariant,
            detail,
        })?;
        eprintln!(
            "GENERATED_V8_CASE ordinal={} id={} legacy_behavior={:?} current_invariant={:?}",
            index + 1,
            case.id,
            case.legacy_behavior,
            case.current_invariant
        );
    }
    Ok(GeneratedRunSuccess {
        executed_cases: prefix,
    })
}

fn selected_prefix(
    seed: Option<&OsStr>,
    prefix: Option<&OsStr>,
) -> Result<usize, GeneratedRunError> {
    let (seed, prefix) = match (seed, prefix) {
        (None, None) => return Ok(CASE_COUNT),
        (Some(seed), Some(prefix)) => (seed, prefix),
        _ => return Err(GeneratedRunError::PartialFilter),
    };
    let seed = seed.to_str().ok_or(GeneratedRunError::NonUnicodeSeed)?;
    let prefix = prefix.to_str().ok_or(GeneratedRunError::NonUnicodePrefix)?;
    if seed != GENERATED_SEED {
        return Err(GeneratedRunError::UnknownSeed);
    }
    if prefix.is_empty()
        || prefix.starts_with(['+', '-', '0'])
        || !prefix.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err(GeneratedRunError::InvalidPrefix);
    }
    let prefix = prefix
        .parse::<usize>()
        .map_err(|_| GeneratedRunError::InvalidPrefix)?;
    if prefix > CASE_COUNT {
        return Err(GeneratedRunError::PrefixOverBound);
    }
    Ok(prefix)
}

fn run_fresh_authoring_return() -> Result<(), String> {
    let mut scenario = LifecycleScenario::new("generated-v8-fresh-authoring", RERUN)?;
    let author = scenario.start("P01", "Generated V8 Lifecycle")?;
    require_action(
        &scenario,
        &author,
        "P01",
        "coordinator",
        "author",
        "authored_planning",
    )?;
    let prompt = scenario.call("coordinator_prompt", guard(&author))?;
    require_complete_prompt(&scenario, &prompt, "role=coordinator action=author")?;
    let returned = scenario.submit(&author, "returned")?;
    require_complete_submission(&scenario, &returned, "returned_assignment")?;
    scenario.finish()
}

fn run_imported_planning_candidate() -> Result<(), String> {
    let mut scenario = LifecycleScenario::new("generated-v8-imported-candidate", RERUN)?;
    install_and_start(&mut scenario)?;
    let first = scenario.call(
        "coordinator_next",
        json!({"mode": "inspect", "scope": "P01"}),
    )?;
    let second = scenario.call(
        "coordinator_next",
        json!({"mode": "inspect", "scope": "P01"}),
    )?;
    require_exact_json_mirror(&scenario, &first)?;
    if first != second
        || first
            .pointer("/structuredContent/scope_action/path")
            .and_then(Value::as_str)
            != Some("P01")
        || first
            .pointer("/structuredContent/scope_action/role")
            .and_then(Value::as_str)
            != Some("reviewer")
    {
        return Err(scenario.decorate(format!(
            "imported planning inspection was not exact and read-only: {first}"
        )));
    }
    scenario.finish()
}

fn run_reservation_return_reseed() -> Result<(), String> {
    let mut scenario = LifecycleScenario::new("generated-v8-reservation-return", RERUN)?;
    let worker = accept_imported_planning(&mut scenario)?;
    let returned = scenario.submit(&worker, "returned")?;
    require_complete_submission(&scenario, &returned, "returned_assignment")?;
    let replacement = scenario.next("P01")?;
    require_action(
        &scenario,
        &replacement,
        "P01/I01/S01/C01/T01",
        "worker",
        "implement",
        "implementation",
    )?;
    if replacement.generation != worker.generation + 1
        || replacement.context_digest == worker.context_digest
    {
        return Err(scenario.decorate(format!(
            "returned reservation did not create a fresh guarded assignment: {replacement:?}"
        )));
    }
    scenario.finish()
}

fn run_structured_review_correction() -> Result<(), String> {
    super::structured_planning_review_transport::run()
}

fn run_selectable_reviewed_closure() -> Result<(), String> {
    super::selectable_multilevel_review_transport::run()
}

fn run_reviewed_sequence_authority() -> Result<(), String> {
    super::reviewed_sequence_transport::run()
}

fn install_and_start(scenario: &mut LifecycleScenario) -> Result<(), String> {
    scenario.install_strict_import_packet()?;
    let workspace = scenario.call("coordinator_status", json!({"concern": "workspace"}))?;
    let text = workspace
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate("workspace status omitted concise text"))?;
    if !text.contains("registered=false allocation_cursor=- projects=0") {
        return Err(scenario.decorate(format!("unexpected fresh workspace status: {workspace}")));
    }
    let imported = scenario.call(
        "admin_import",
        json!({
            "project_folder": "plans/P01-imported-fixture",
            "expected_workspace_cursor": 0
        }),
    )?;
    require_exact_json_mirror(scenario, &imported)?;
    if imported
        .pointer("/structuredContent/project_path")
        .and_then(Value::as_str)
        != Some("P01")
        || imported
            .pointer("/structuredContent/packet_digest")
            .and_then(Value::as_str)
            != Some("sha256:77a10937090b0130abfc5fa870eeddf831fabb3ae29f447df74072d4f6712f6c")
        || imported
            .pointer("/structuredContent/document_count")
            .and_then(Value::as_u64)
            != Some(6)
        || imported
            .pointer("/structuredContent/retired_allocation_count")
            .and_then(Value::as_u64)
            != Some(0)
        || imported
            .pointer("/structuredContent/workspace_cursor")
            .and_then(Value::as_u64)
            != Some(1)
    {
        return Err(scenario.decorate(format!(
            "import receipt did not match the exact v8 packet: {imported}"
        )));
    }
    let started = scenario.call("coordinator_start", json!({"path": "P01"}))?;
    require_exact_json_mirror(scenario, &started)
}

fn accept_imported_planning(scenario: &mut LifecycleScenario) -> Result<Action, String> {
    install_and_start(scenario)?;
    let review = scenario.next("P01")?;
    require_action(
        scenario,
        &review,
        "P01",
        "reviewer",
        "review",
        "planning_review",
    )?;
    scenario.call("reviewer_prompt", guard(&review))?;
    scenario.call("reviewer_verify", guard(&review))?;
    let accepted = scenario.submit(&review, "accepted")?;
    require_complete_submission(scenario, &accepted, "accepted")?;
    scenario.next("P01")
}

fn guard(action: &Action) -> Value {
    json!({
        "path": action.path,
        "generation": action.generation,
        "context_digest": action.context_digest
    })
}

fn require_action(
    scenario: &LifecycleScenario,
    action: &Action,
    path: &str,
    role: &str,
    operation: &str,
    stage: &str,
) -> Result<(), String> {
    if action.path != path
        || action.role != role
        || action.action != operation
        || action.stage != stage
    {
        return Err(scenario.decorate(format!("unexpected generated v8 action: {action:?}")));
    }
    Ok(())
}

fn require_complete_prompt(
    scenario: &LifecycleScenario,
    result: &Value,
    marker: &str,
) -> Result<(), String> {
    if result.get("resultType").and_then(Value::as_str) != Some("complete")
        || result.get("structuredContent").is_some()
        || result
            .pointer("/content/0/text")
            .and_then(Value::as_str)
            .is_none_or(|text| !text.contains(marker))
    {
        return Err(scenario.decorate(format!("prompt did not match v8 concise form: {result}")));
    }
    Ok(())
}

fn require_complete_submission(
    scenario: &LifecycleScenario,
    result: &Value,
    outcome: &str,
) -> Result<(), String> {
    if result.get("resultType").and_then(Value::as_str) != Some("complete")
        || result
            .get("content")
            .and_then(Value::as_array)
            .is_none_or(|content| !content.is_empty())
        || result
            .pointer("/structuredContent/operation")
            .and_then(Value::as_str)
            != Some("submitted")
        || result
            .pointer("/structuredContent/outcome")
            .and_then(Value::as_str)
            != Some(outcome)
    {
        return Err(scenario.decorate(format!("submission did not match v8 receipt: {result}")));
    }
    Ok(())
}

fn require_exact_json_mirror(scenario: &LifecycleScenario, result: &Value) -> Result<(), String> {
    let text = result
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate(format!("result omitted JSON text: {result}")))?;
    let parsed = serde_json::from_str::<Value>(text)
        .map_err(|error| scenario.decorate(format!("result text is not JSON: {error}")))?;
    if result.get("resultType").and_then(Value::as_str) != Some("complete")
        || result.get("isError").and_then(Value::as_bool) != Some(false)
        || result.get("structuredContent") != Some(&parsed)
    {
        return Err(scenario.decorate(format!("result is not one exact v8 JSON mirror: {result}")));
    }
    Ok(())
}
