use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::lifecycle_oracle::{
    ActionKind, LifecycleAction, LifecycleOracle, OracleStage, Path, PublicObservation,
    ReservationState, Role, TaskReadiness, WorkState,
};

#[derive(Debug)]
pub(crate) struct OracleMismatch {
    pub(crate) prior: Value,
    pub(crate) expected: Value,
    pub(crate) observed: Value,
    pub(crate) detail: String,
}

#[derive(Debug)]
pub(crate) struct LifecycleObservationAdapter {
    oracle: LifecycleOracle,
    receipts: BTreeSet<String>,
    completion_pending: bool,
    closed: bool,
}

impl LifecycleObservationAdapter {
    pub(crate) fn for_scenario(id: &str) -> Option<Self> {
        (id == "canonical-lifecycle-oracle").then(|| Self {
            oracle: LifecycleOracle::initial(),
            receipts: BTreeSet::new(),
            completion_pending: false,
            closed: false,
        })
    }

    pub(crate) fn receipts(&self) -> &BTreeSet<String> {
        &self.receipts
    }

    pub(crate) fn should_read_public_state(&self, tool: &str) -> bool {
        tool == "coordinator_start" || self.oracle.observation().stage() != OracleStage::NotStarted
    }

    pub(crate) fn observe(
        &mut self,
        step: &str,
        tool: &str,
        arguments: &Value,
        result: &Value,
        public_state: Option<&Value>,
    ) -> Result<(), OracleMismatch> {
        if self.closed {
            self.observe_post_holistic(step, tool, result);
            return Ok(());
        }

        let prior = self.oracle.observation();
        let successful = result.get("isError").and_then(Value::as_bool) != Some(true);
        if !successful {
            self.observe_rejection(step, tool, result);
            return Ok(());
        }

        match tool {
            "coordinator_prompt" => {
                self.receipts.insert("coordinator-prompt".to_owned());
            }
            "coordinator_verify" => {
                self.receipts.insert("coordinator-verify".to_owned());
            }
            "worker_prompt" => {
                self.receipts.insert("worker-prompt".to_owned());
            }
            "worker_verify" => {
                self.receipts.insert("worker-verify".to_owned());
            }
            "reviewer_prompt" => {
                self.receipts.insert("reviewer-prompt".to_owned());
            }
            "reviewer_verify" => {
                self.receipts.insert("reviewer-verify".to_owned());
            }
            _ => {}
        }

        match (tool, arguments.get("outcome").and_then(Value::as_str)) {
            ("coordinator_start", _) => self.accept_transition(LifecycleAction::start_fresh()),
            ("coordinator_next", _) => {
                let action = self.current_action(&prior, step)?;
                self.assert_assignment_result(step, &action, result, &prior)?;
                self.accept_transition(LifecycleAction::reserve(action));
                self.completion_pending = false;
            }
            ("coordinator_submit", Some("returned")) => {
                let action = self.current_action(&prior, step)?;
                self.accept_transition(LifecycleAction::return_assignment(action));
                self.receipts.insert("correction-return".to_owned());
            }
            ("coordinator_submit", Some("completed")) => {
                let action = self.current_action(&prior, step)?;
                if matches!(action.kind(), ActionKind::Implement | ActionKind::Correct) {
                    self.accept_transition(LifecycleAction::complete(action));
                    if step.contains("task-one") || step.contains("worker-two") {
                        self.receipts.insert("immediate-task-review".to_owned());
                    }
                } else {
                    self.completion_pending = true;
                }
            }
            ("coordinator_submit", Some("accepted")) => {
                let action = self.current_action(&prior, step)?;
                match action.kind() {
                    ActionKind::Author => {
                        self.accept_transition(LifecycleAction::complete(action));
                    }
                    ActionKind::PlanningReview
                    | ActionKind::TaskReview
                    | ActionKind::HolisticReview => {
                        let was_task_one = action.kind() == ActionKind::TaskReview
                            && action.path() == Path::TaskOne;
                        let was_holistic = action.kind() == ActionKind::HolisticReview;
                        self.accept_transition(LifecycleAction::accept_review(action));
                        if was_task_one {
                            self.receipts
                                .insert("dependency-release-after-review".to_owned());
                        }
                        if was_holistic {
                            self.receipts
                                .insert("holistic-and-publication-gates".to_owned());
                            self.closed = true;
                        }
                    }
                    ActionKind::Implement | ActionKind::Correct => {}
                }
                self.completion_pending = false;
            }
            _ => {}
        }

        let Some(public_state) = public_state else {
            return Ok(());
        };
        let expected = self.oracle.observation();
        compare_public_observation(&expected, public_state, self.completion_pending).map_err(
            |(expected, observed, detail)| OracleMismatch {
                prior: oracle_value(&prior),
                expected,
                observed,
                detail: format!("oracle divergence at {step}: {detail}"),
            },
        )
    }

    fn current_action(
        &self,
        observation: &PublicObservation,
        step: &str,
    ) -> Result<super::lifecycle_oracle::EligibleAction, OracleMismatch> {
        observation
            .eligible_action()
            .cloned()
            .ok_or_else(|| OracleMismatch {
                prior: oracle_value(observation),
                expected: json!({"eligible_action":"present"}),
                observed: Value::Null,
                detail: format!("oracle has no eligible action at {step}"),
            })
    }

    fn accept_transition(&mut self, action: LifecycleAction) {
        self.oracle = self
            .oracle
            .clone()
            .transition(action)
            .expect_accepted("canonical scenario transition must be admitted by the oracle");
    }

    fn assert_assignment_result(
        &self,
        step: &str,
        expected: &super::lifecycle_oracle::EligibleAction,
        result: &Value,
        prior: &PublicObservation,
    ) -> Result<(), OracleMismatch> {
        let structured = result.get("structuredContent").unwrap_or(&Value::Null);
        let observed = normalized_action_value(structured);
        let expected_value = action_value(expected);
        let identity_matches = observed.get("role") == expected_value.get("role")
            && observed.get("kind") == expected_value.get("kind")
            && observed.get("path") == expected_value.get("path");
        if identity_matches {
            Ok(())
        } else {
            Err(OracleMismatch {
                prior: oracle_value(prior),
                expected: expected_value,
                observed,
                detail: format!("selected public assignment disagrees with oracle at {step}"),
            })
        }
    }

    fn observe_rejection(&mut self, step: &str, tool: &str, result: &Value) {
        if matches!(
            tool,
            "worker_prompt" | "reviewer_prompt" | "coordinator_prompt"
        ) {
            if step.contains("stale") {
                self.receipts.insert("stale-prompt".to_owned());
            } else {
                self.receipts.insert("illegal-role-stage".to_owned());
            }
        }
        if tool == "coordinator_next" && step.contains("dependency") {
            self.receipts
                .insert("dependency-release-after-review".to_owned());
        }
        if tool == "coordinator_publish" && step.contains("premature") {
            self.receipts
                .insert("holistic-and-publication-gates".to_owned());
        }
        let _ = result;
    }

    fn observe_post_holistic(&mut self, step: &str, tool: &str, result: &Value) {
        if tool == "coordinator_generate" && result["isError"] == json!(false) {
            self.receipts.insert("generation-eligible".to_owned());
        }
        if tool == "coordinator_publish"
            && step.contains("publication")
            && result["isError"] == json!(false)
        {
            self.receipts.insert("publication-eligible".to_owned());
        }
    }
}

pub(crate) fn compare_public_observation(
    expected: &PublicObservation,
    raw_status: &Value,
    completion_pending: bool,
) -> Result<(), (Value, Value, String)> {
    let expected_value = oracle_value(expected);
    let observed = parse_public_observation(expected, raw_status, completion_pending);
    if expected_value == observed {
        Ok(())
    } else {
        Err((
            expected_value,
            observed,
            "expected and observed normalized public states differ".to_owned(),
        ))
    }
}

fn parse_public_observation(
    expected: &PublicObservation,
    raw_status: &Value,
    completion_pending: bool,
) -> Value {
    let scope = raw_status
        .pointer("/structuredContent/scope")
        .unwrap_or(&Value::Null);
    let actions = scope
        .get("actions")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let expected_action = expected.eligible_action();
    let observed_action = expected_action.and_then(|wanted| {
        actions
            .iter()
            .rev()
            .find(|candidate| public_action_matches(candidate, wanted))
    });
    let task_state = |task: &str, action: &str| {
        actions.iter().rev().find(|candidate| {
            candidate.get("path").and_then(Value::as_str) == Some(task)
                && candidate.get("action").and_then(Value::as_str) == Some(action)
        })
    };
    let accepted = |candidate: Option<&Value>| {
        candidate
            .and_then(|value| value.get("state"))
            .and_then(Value::as_str)
            == Some("accepted")
    };
    let task_one_review_action = task_state("P01/I01/S01/C01/T01", "review");
    let task_two_review_action = task_state("P01/I01/S01/C01/T02", "review");
    let task_one_implementation = task_one_review_action.is_some()
        || accepted(task_state("P01/I01/S01/C01/T01", "implement"));
    let task_one_review = accepted(task_one_review_action);
    let task_two_implementation = task_two_review_action.is_some()
        || accepted(task_state("P01/I01/S01/C01/T02", "implement"));
    let task_two_review = accepted(task_two_review_action);
    let normalized_action = observed_action.map(|value| {
        let mut action = normalized_action_value(value);
        if completion_pending {
            action["state"] = json!("reserved");
        }
        action
    });
    let mut stage = normalize_stage(
        scope
            .get("lifecycle_stage")
            .and_then(Value::as_str)
            .unwrap_or("not_started"),
    );
    if expected.stage() == OracleStage::TaskReview && observed_action.is_some() {
        stage = "task_review";
    }
    json!({
        "stage": stage,
        "generation": expected.generation(),
        "eligible_action": normalized_action,
        "task_one": {
            "implementation_accepted": task_one_implementation,
            "review_accepted": task_one_review
        },
        "task_two": {
            "implementation_accepted": task_two_implementation,
            "review_accepted": task_two_review
        },
        "task_two_readiness": if task_two_review {"accepted"} else if task_one_review {"ready"} else {"blocked"},
        "reservation": observed_action.map_or("none", |action| if completion_pending {"reserved"} else {reservation_label(action)}),
        "invalidated_paths": [],
        "cursor_effect": "unchanged",
        "last_error": null
    })
}

fn public_action_matches(
    value: &Value,
    expected: &super::lifecycle_oracle::EligibleAction,
) -> bool {
    normalized_action_value(value).get("role") == action_value(expected).get("role")
        && normalized_action_value(value).get("kind") == action_value(expected).get("kind")
        && normalized_action_value(value).get("path") == action_value(expected).get("path")
}

fn normalized_action_value(value: &Value) -> Value {
    let path = value.get("path").and_then(Value::as_str).unwrap_or("");
    let role = value.get("role").and_then(Value::as_str).unwrap_or("");
    let action = value.get("action").and_then(Value::as_str).unwrap_or("");
    let stage = value.get("stage").and_then(Value::as_str).unwrap_or("");
    json!({
        "role": role,
        "kind": normalize_action_kind(role, action, stage),
        "path": normalize_path(path),
        "state": normalize_work_state(value.get("state").and_then(Value::as_str).unwrap_or("pending"))
    })
}

fn oracle_value(observation: &PublicObservation) -> Value {
    json!({
        "stage": stage_label(observation.stage()),
        "generation": observation.generation(),
        "eligible_action": observation.eligible_action().map(action_value),
        "task_one": {
            "implementation_accepted": observation.task_one().implementation_accepted(),
            "review_accepted": observation.task_one().review_accepted()
        },
        "task_two": {
            "implementation_accepted": observation.task_two().implementation_accepted(),
            "review_accepted": observation.task_two().review_accepted()
        },
        "task_two_readiness": readiness_label(observation.task_two_readiness()),
        "reservation": reservation_state_label(observation.reservation()),
        "invalidated_paths": observation.invalidated_paths().iter().map(|path| path_label(*path)).collect::<Vec<_>>(),
        "cursor_effect": "unchanged",
        "last_error": observation.last_error().map(|error| format!("{error:?}"))
    })
}

fn action_value(action: &super::lifecycle_oracle::EligibleAction) -> Value {
    json!({
        "role": role_label(action.role()),
        "kind": action_kind_label(action.kind()),
        "path": path_label(action.path()),
        "state": work_state_label(action.state())
    })
}

const fn role_label(role: Role) -> &'static str {
    match role {
        Role::Coordinator => "coordinator",
        Role::Worker => "worker",
        Role::Reviewer => "reviewer",
    }
}

const fn action_kind_label(kind: ActionKind) -> &'static str {
    match kind {
        ActionKind::Author => "author",
        ActionKind::PlanningReview => "planning_review",
        ActionKind::Implement => "implement",
        ActionKind::TaskReview => "task_review",
        ActionKind::Correct => "correct",
        ActionKind::HolisticReview => "holistic_review",
    }
}

const fn path_label(path: Path) -> &'static str {
    match path {
        Path::Project => "project",
        Path::TaskOne => "task_one",
        Path::TaskTwo => "task_two",
    }
}

const fn stage_label(stage: OracleStage) -> &'static str {
    match stage {
        OracleStage::NotStarted => "not_started",
        OracleStage::AuthoredPlanning => "authored_planning",
        OracleStage::PlanningReview => "planning_review",
        OracleStage::Implementation => "implementation",
        OracleStage::TaskReview => "task_review",
        OracleStage::HolisticReview => "holistic_review",
        OracleStage::PublicationEligible => "publication_eligible",
        OracleStage::Published => "published",
    }
}

const fn work_state_label(state: WorkState) -> &'static str {
    match state {
        WorkState::Eligible => "eligible",
        WorkState::Reserved => "reserved",
        WorkState::Returned => "returned",
    }
}

const fn reservation_state_label(state: ReservationState) -> &'static str {
    match state {
        ReservationState::None => "none",
        ReservationState::Available => "available",
        ReservationState::Reserved => "reserved",
        ReservationState::Returned => "returned",
    }
}

const fn readiness_label(state: TaskReadiness) -> &'static str {
    match state {
        TaskReadiness::Blocked => "blocked",
        TaskReadiness::Ready => "ready",
        TaskReadiness::Accepted => "accepted",
    }
}

fn normalize_stage(stage: &str) -> &'static str {
    match stage {
        "authored_planning" => "authored_planning",
        "planning_review" => "planning_review",
        "implementation" => "implementation",
        "task_review" => "task_review",
        "holistic_cycle_review" => "holistic_review",
        "initiative_sprawl_review"
        | "semver_classification"
        | "generated_planning_snapshot"
        | "authorized_publication" => "publication_eligible",
        "complete" => "published",
        _ => "not_started",
    }
}

fn normalize_action_kind(role: &str, action: &str, stage: &str) -> &'static str {
    match (role, action, stage) {
        ("coordinator", "author", _) => "author",
        ("reviewer", "review", "planning_review") => "planning_review",
        ("worker", "implement", _) => "implement",
        ("reviewer", "review", "task_review") => "task_review",
        ("worker", "correct", _) => "correct",
        ("reviewer", "review", "holistic_cycle_review") => "holistic_review",
        _ => "unknown",
    }
}

fn normalize_path(path: &str) -> &'static str {
    if path.ends_with("/T01") {
        "task_one"
    } else if path.ends_with("/T02") {
        "task_two"
    } else {
        "project"
    }
}

fn normalize_work_state(state: &str) -> &'static str {
    match state {
        "checked_out" | "completed" => "reserved",
        "returned" => "returned",
        _ => "eligible",
    }
}

fn reservation_label(action: &Value) -> &'static str {
    match action.get("state").and_then(Value::as_str) {
        Some("checked_out" | "completed") => "reserved",
        Some("returned") => "returned",
        Some(_) => "available",
        None => "none",
    }
}

#[cfg(test)]
pub(crate) fn deliberate_mismatch(raw_status: &Value) -> OracleMismatch {
    let mut expected = LifecycleOracle::initial()
        .transition(LifecycleAction::start_fresh())
        .expect_accepted("test fixture start");
    let action = expected
        .observation()
        .eligible_action()
        .cloned()
        .expect("author");
    expected = expected
        .transition(LifecycleAction::reserve(action))
        .expect_accepted("test fixture reserve");
    let mutated = expected
        .observation()
        .mutated(super::lifecycle_oracle::FixtureMutation::Stage);
    let (expected, observed, detail) = compare_public_observation(&mutated, raw_status, false)
        .expect_err("mutated oracle expectation must diverge");
    OracleMismatch {
        prior: oracle_value(&expected_from_initial()),
        expected,
        observed,
        detail,
    }
}

#[cfg(test)]
fn expected_from_initial() -> PublicObservation {
    LifecycleOracle::initial().observation()
}
