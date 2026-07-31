use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::lifecycle_oracle::{
    ActionKind, IntentBranch, IntentLowering, LifecycleAction, LifecycleOracle, McpSemanticAction,
    OracleStage, Path, PublicObservation, PublicationAssignment, ReservationState, Role,
    StableErrorCode, StableRejection, TaskReadiness, WorkState, lower_mcp_intent,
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
    implementation_completion_pending: Option<super::lifecycle_oracle::EligibleAction>,
    selected_action: Option<Value>,
    last_public_state: Option<Value>,
}

impl LifecycleObservationAdapter {
    pub(crate) fn for_fixture(source: &std::path::Path) -> Option<Self> {
        (source.file_name().and_then(|name| name.to_str())
            == Some("canonical-lifecycle-oracle.json"))
        .then(|| Self {
            oracle: LifecycleOracle::initial(),
            receipts: BTreeSet::new(),
            implementation_completion_pending: None,
            selected_action: None,
            last_public_state: None,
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
        let prior = self.oracle.observation();
        let successful = result.get("isError").and_then(Value::as_bool) != Some(true);
        if successful
            && tool == "coordinator_next"
            && let Some(completed) = self.implementation_completion_pending.take()
        {
            self.accept_transition(LifecycleAction::complete(completed));
        }
        let normalized_arguments = normalize_request_for_oracle(
            tool,
            arguments,
            &self.oracle,
            self.selected_action.as_ref(),
        );
        let lowered = oracle_intent_call(tool)
            .then(|| lower_mcp_intent(tool, &normalized_arguments, &self.oracle));
        if !successful {
            let rejection = match lowered.as_ref() {
                Some(IntentLowering::Rejected(rejection)) => *rejection,
                Some(IntentLowering::Action(action)) => {
                    return Err(OracleMismatch {
                        prior: oracle_value(&prior),
                        expected: json!({"normalized_intent": format!("{:?}", action.branch())}),
                        observed: normalized_stable_error(result),
                        detail: format!(
                            "production rejected an oracle-admitted normalized request at {step}"
                        ),
                    });
                }
                None => {
                    return Err(OracleMismatch {
                        prior: oracle_value(&prior),
                        expected: json!({"normalized_intent":"lifecycle request"}),
                        observed: normalized_stable_error(result),
                        detail: format!(
                            "production rejected a request outside the lifecycle intent seam at {step}"
                        ),
                    });
                }
            };
            self.observe_semantic_receipts(&IntentLowering::Rejected(rejection), false);
            let stable_rejection = rejection.stable_rejection().ok_or_else(|| OracleMismatch {
                prior: oracle_value(&prior),
                expected: json!({"stable_rejection":"request-derived lifecycle rejection"}),
                observed: normalized_stable_error(result),
                detail: format!(
                    "normalized request lowered to a non-lifecycle rejection at {step}: {:?}",
                    rejection.code()
                ),
            })?;
            compare_stable_rejection(
                stable_rejection,
                &normalized_arguments,
                &self.oracle,
                result,
                public_state,
            )
            .map_err(|(expected, observed, detail)| OracleMismatch {
                prior: oracle_value(&prior),
                expected,
                observed,
                detail: format!("oracle divergence at {step}: {detail}"),
            })?;
            if let Some(public_state) = public_state {
                let mut expected = oracle_value(&prior);
                expected["last_error"] = json!(stable_rejection.code().oracle_label());
                compare_public_observation_value(
                    expected,
                    result,
                    self.selected_action.as_ref(),
                    self.last_public_state.as_ref(),
                    public_state,
                )
                .map_err(|(expected, observed, detail)| OracleMismatch {
                    prior: oracle_value(&prior),
                    expected,
                    observed,
                    detail: format!("oracle divergence at {step}: {detail}"),
                })?;
                self.last_public_state = Some(public_state.clone());
            }
            return Ok(());
        }

        if tool == "coordinator_next" {
            self.selected_action = result.get("structuredContent").cloned();
        } else if tool == "coordinator_submit"
            && let (Some(selected), Some(detail)) = (
                self.selected_action.as_mut(),
                result
                    .pointer("/structuredContent/detail")
                    .and_then(Value::as_str),
            )
        {
            selected["state"] = match detail {
                "Returned" => json!("returned"),
                "Completed" => json!("completed"),
                "Accepted" => json!("accepted"),
                _ => selected["state"].clone(),
            };
        }

        if !oracle_observation_call(tool) {
            if let Some(public_state) = public_state {
                self.last_public_state = Some(public_state.clone());
            }
            return Ok(());
        }

        let semantic = match lowered {
            Some(IntentLowering::Action(action)) => Some(action),
            Some(IntentLowering::Rejected(rejection)) => {
                return Err(OracleMismatch {
                    prior: oracle_value(&prior),
                    expected: json!({"normalized_intent":"admitted"}),
                    observed: json!({"normalized_rejection": format!("{:?}", rejection.code())}),
                    detail: format!(
                        "production accepted an oracle-rejected normalized request at {step}"
                    ),
                });
            }
            None => None,
        };
        if let Some(lowered) = semantic
            .as_ref()
            .map(|action| IntentLowering::Action(action.clone()))
        {
            self.observe_semantic_receipts(&lowered, true);
        }
        if tool == "coordinator_next" {
            let action = self.current_action(&self.oracle.observation(), step)?;
            self.assert_assignment_result(step, &action, result, &prior)?;
        }
        if let Some(McpSemanticAction::Mutate {
            lifecycle: Some(action),
            ..
        }) = semantic
        {
            match action {
                LifecycleAction::Complete(completed)
                    if matches!(
                        completed.kind(),
                        ActionKind::Implement | ActionKind::Correct
                    ) && arguments.get("outcome").and_then(Value::as_str)
                        == Some("completed") =>
                {
                    self.implementation_completion_pending = Some(completed);
                }
                action => self.accept_transition(action),
            }
        }

        let Some(public_state) = public_state else {
            return Ok(());
        };
        if self.implementation_completion_pending.is_some() {
            self.last_public_state = Some(public_state.clone());
            return Ok(());
        }
        let expected = self.oracle.observation();
        let comparison = compare_public_observation(
            &expected,
            result,
            self.selected_action.as_ref(),
            self.last_public_state.as_ref(),
            public_state,
        );
        if arguments.get("outcome").and_then(Value::as_str) == Some("accepted") {
            self.selected_action = None;
        }
        self.last_public_state = Some(public_state.clone());
        comparison.map_err(|(expected, observed, detail)| OracleMismatch {
            prior: oracle_value(&prior),
            expected,
            observed,
            detail: format!("oracle divergence at {step}: {detail}"),
        })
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
        let observed = normalized_action_value_for_expected(structured, Some(expected));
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

    fn observe_semantic_receipts(&mut self, lowered: &IntentLowering, successful: bool) {
        match (lowered, successful) {
            (IntentLowering::Action(action), true) => {
                match action.branch() {
                    IntentBranch::CoordinatorPrompt => {
                        self.receipts.insert("coordinator-prompt".to_owned());
                    }
                    IntentBranch::CoordinatorVerify => {
                        self.receipts.insert("coordinator-verify".to_owned());
                    }
                    IntentBranch::WorkerPrompt => {
                        self.receipts.insert("worker-prompt".to_owned());
                    }
                    IntentBranch::WorkerVerify => {
                        self.receipts.insert("worker-verify".to_owned());
                    }
                    IntentBranch::ReviewerPrompt => {
                        self.receipts.insert("reviewer-prompt".to_owned());
                    }
                    IntentBranch::ReviewerVerify => {
                        self.receipts.insert("reviewer-verify".to_owned());
                    }
                    IntentBranch::CoordinatorGeneratePreview
                    | IntentBranch::CoordinatorGenerateApply => {
                        self.receipts.insert("generation-eligible".to_owned());
                    }
                    IntentBranch::CoordinatorPublishAttestationPush
                    | IntentBranch::CoordinatorPublishAttestationFsck => {
                        self.receipts.insert("publication-eligible".to_owned());
                    }
                    IntentBranch::CoordinatorSubmitReturned => {
                        self.receipts.insert("correction-return".to_owned());
                    }
                    _ => {}
                }
                if let Some(lifecycle) = action.lifecycle_action() {
                    match lifecycle {
                        LifecycleAction::Complete(completed)
                            if matches!(
                                completed.kind(),
                                ActionKind::Implement | ActionKind::Correct
                            ) =>
                        {
                            self.receipts.insert("immediate-task-review".to_owned());
                        }
                        LifecycleAction::AcceptReview(review)
                            if review.kind() == ActionKind::TaskReview
                                && review.path() == Path::TaskOne =>
                        {
                            self.receipts
                                .insert("dependency-release-after-review".to_owned());
                        }
                        LifecycleAction::AcceptReview(review)
                            if review.kind() == ActionKind::HolisticReview
                                && review.publication_assignment().is_none() =>
                        {
                            self.receipts
                                .insert("holistic-and-publication-gates".to_owned());
                        }
                        _ => {}
                    }
                }
            }
            (IntentLowering::Rejected(rejection), false) => match rejection.branch() {
                Some(IntentBranch::WorkerPrompt) => {
                    self.receipts.insert("illegal-role-stage".to_owned());
                }
                Some(IntentBranch::CoordinatorPrompt | IntentBranch::ReviewerPrompt) => {
                    self.receipts.insert("stale-prompt".to_owned());
                }
                Some(IntentBranch::CoordinatorNext) => {
                    self.receipts
                        .insert("dependency-release-after-review".to_owned());
                }
                Some(
                    IntentBranch::CoordinatorPublishPreparePush
                    | IntentBranch::CoordinatorPublishPrepareFsck,
                ) => {
                    self.receipts
                        .insert("holistic-and-publication-gates".to_owned());
                }
                _ => {}
            },
            _ => {}
        }
    }
}

pub(crate) fn compare_public_observation(
    expected: &PublicObservation,
    result: &Value,
    selected_action: Option<&Value>,
    prior_status: Option<&Value>,
    raw_status: &Value,
) -> Result<(), (Value, Value, String)> {
    let expected_value = oracle_value(expected);
    let observed = parse_public_observation(
        expected.eligible_action(),
        result,
        selected_action,
        prior_status,
        raw_status,
    );
    compare_observation_values(expected_value, observed)
}

fn compare_public_observation_value(
    expected_value: Value,
    result: &Value,
    selected_action: Option<&Value>,
    prior_status: Option<&Value>,
    raw_status: &Value,
) -> Result<(), (Value, Value, String)> {
    let observed =
        parse_public_observation(None, result, selected_action, prior_status, raw_status);
    compare_observation_values(expected_value, observed)
}

fn compare_observation_values(
    expected_value: Value,
    observed: Value,
) -> Result<(), (Value, Value, String)> {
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
    expected_action: Option<&super::lifecycle_oracle::EligibleAction>,
    result: &Value,
    selected_action: Option<&Value>,
    prior_status: Option<&Value>,
    raw_status: &Value,
) -> Value {
    let scope = raw_status
        .pointer("/structuredContent/scope")
        .unwrap_or(&Value::Null);
    let actions = scope
        .get("actions")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let raw_stage = scope
        .get("lifecycle_stage")
        .and_then(Value::as_str)
        .unwrap_or("not_started");
    let result_action = result.get("structuredContent").filter(|candidate| {
        candidate.get("path").and_then(Value::as_str).is_some()
            && candidate.get("role").and_then(Value::as_str).is_some()
            && candidate.get("stage").and_then(Value::as_str).is_some()
            && candidate.get("state").and_then(Value::as_str).is_some()
            && normalized_action_value_for_expected(candidate, expected_action)["kind"]
                != json!("unknown")
    });
    let status_action = actions.iter().rev().find(|candidate| {
        let action_stage = candidate.get("stage").and_then(Value::as_str);
        (action_stage == Some(raw_stage)
            || (raw_stage == "implementation" && action_stage == Some("task_review")))
            && candidate
                .get("state")
                .and_then(Value::as_str)
                .is_some_and(|state| !matches!(state, "accepted" | "blocked"))
            && (expected_action
                .is_some_and(|expected| public_assignment_matches(candidate, expected))
                || action_dependencies_ready(actions, candidate))
            && normalized_action_value_for_expected(candidate, expected_action)["kind"]
                != json!("unknown")
    });
    let captured_action = selected_action.filter(|action| {
        action.get("state").and_then(Value::as_str) != Some("accepted")
            && normalized_action_value_for_expected(action, expected_action)["kind"]
                != json!("unknown")
    });
    let observed_action = result_action.or(captured_action).or(status_action);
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
    let normalized_action =
        observed_action.map(|action| normalized_action_value_for_expected(action, expected_action));
    let stage = if observed_action
        .and_then(|action| action.get("stage"))
        .and_then(Value::as_str)
        == Some("task_review")
    {
        "task_review"
    } else {
        normalize_stage(raw_stage)
    };
    let task_two_action = actions.iter().rev().find(|candidate| {
        candidate
            .get("path")
            .and_then(Value::as_str)
            .is_some_and(|path| path.ends_with("/T02"))
            && matches!(
                candidate.get("action").and_then(Value::as_str),
                Some("implement" | "review")
            )
    });
    let task_two_readiness = if task_two_review {
        "accepted"
    } else {
        task_two_action.map_or("blocked", |task_two| {
            let dependencies_ready = task_two
                .get("dependencies")
                .and_then(Value::as_array)
                .is_some_and(|dependencies| {
                    dependencies.iter().all(|dependency| {
                        dependency
                            .as_str()
                            .is_some_and(|path| accepted_task_review(actions, path))
                    })
                });
            if dependencies_ready
                && task_two.get("state").and_then(Value::as_str) != Some("blocked")
            {
                "ready"
            } else {
                "blocked"
            }
        })
    };
    json!({
        "stage": stage,
        "generation": normalized_lifecycle_generation(stage, actions),
        "eligible_action": normalized_action,
        "task_one": {
            "implementation_accepted": task_one_implementation,
            "review_accepted": task_one_review
        },
        "task_two": {
            "implementation_accepted": task_two_implementation,
            "review_accepted": task_two_review
        },
        "task_two_readiness": task_two_readiness,
        "reservation": observed_action.map_or("none", reservation_label),
        "invalidated_paths": invalidated_paths(result),
        "cursor_effect": cursor_effect(result, prior_status, raw_status),
        "last_error": normalized_last_error(result)
    })
}

fn accepted_task_review(actions: &[Value], path: &str) -> bool {
    actions.iter().any(|action| {
        action.get("path").and_then(Value::as_str) == Some(path)
            && action.get("stage").and_then(Value::as_str) == Some("task_review")
            && action.get("state").and_then(Value::as_str) == Some("accepted")
    })
}

fn action_dependencies_ready(actions: &[Value], action: &Value) -> bool {
    action
        .get("dependencies")
        .and_then(Value::as_array)
        .is_some_and(|dependencies| {
            dependencies.iter().all(|dependency| {
                dependency
                    .as_str()
                    .is_some_and(|path| accepted_task_review(actions, path))
            })
        })
}

fn compare_stable_rejection(
    expected: StableRejection,
    normalized_arguments: &Value,
    oracle: &LifecycleOracle,
    result: &Value,
    public_state: Option<&Value>,
) -> Result<(), (Value, Value, String)> {
    let expected =
        normalized_expected_stable_rejection(expected, normalized_arguments, oracle, public_state);
    let observed = normalized_stable_error(result);
    if expected == observed {
        Ok(())
    } else {
        Err((
            expected,
            observed,
            "exact normalized stable rejection fields differ".to_owned(),
        ))
    }
}

fn normalized_expected_stable_rejection(
    rejection: StableRejection,
    normalized_arguments: &Value,
    oracle: &LifecycleOracle,
    public_state: Option<&Value>,
) -> Value {
    let code = rejection.code();
    let path = matches!(
        code,
        StableErrorCode::AuthorizationDenied | StableErrorCode::StaleGeneration
    )
    .then(|| normalized_arguments.get("path").cloned())
    .flatten()
    .unwrap_or(Value::Null);
    let expected_generation = (code == StableErrorCode::StaleGeneration)
        .then(|| {
            oracle
                .observation()
                .eligible_action()
                .map(|action| json!(action.generation()))
        })
        .flatten()
        .unwrap_or(Value::Null);
    let observed_generation = (code == StableErrorCode::StaleGeneration)
        .then(|| normalized_arguments.get("generation").cloned())
        .flatten()
        .unwrap_or(Value::Null);
    let actor_workspace = (code == StableErrorCode::AuthorizationDenied)
        .then(|| {
            public_state
                .and_then(|status| status.pointer("/structuredContent/workspace/workspace_key"))
                .cloned()
        })
        .flatten()
        .unwrap_or(Value::Null);
    json!({
        "code": code.public_code(),
        "message": "<nonempty>",
        "retryable": rejection.retryable(),
        "path": path,
        "expected_generation": expected_generation,
        "observed_generation": observed_generation,
        "actor_workspace": actor_workspace,
        "target_workspace": null
    })
}

fn normalized_stable_error(result: &Value) -> Value {
    let failure = result.get("structuredContent").unwrap_or(&Value::Null);
    json!({
        "code": failure.get("code").cloned().unwrap_or(Value::Null),
        "message": failure
            .get("message")
            .and_then(Value::as_str)
            .filter(|message| !message.is_empty())
            .map_or(Value::Null, |_| json!("<nonempty>")),
        "retryable": failure.get("retryable").cloned().unwrap_or(Value::Null),
        "path": failure.get("path").cloned().unwrap_or(Value::Null),
        "expected_generation": failure
            .get("expected_generation")
            .cloned()
            .unwrap_or(Value::Null),
        "observed_generation": failure
            .get("observed_generation")
            .cloned()
            .unwrap_or(Value::Null),
        "actor_workspace": failure
            .get("actor_workspace")
            .cloned()
            .unwrap_or(Value::Null),
        "target_workspace": failure
            .get("target_workspace")
            .cloned()
            .unwrap_or(Value::Null)
    })
}

fn normalized_last_error(result: &Value) -> Value {
    match result
        .pointer("/structuredContent/code")
        .and_then(Value::as_str)
    {
        Some("coordination_rejected") => json!("CoordinationRejected"),
        Some("stale_generation") => json!("StaleGeneration"),
        Some("authorization_denied") => json!("AuthorizationDenied"),
        Some(code) => json!(code),
        None => Value::Null,
    }
}

fn normalize_request_for_oracle(
    tool: &str,
    arguments: &Value,
    oracle: &LifecycleOracle,
    selected_action: Option<&Value>,
) -> Value {
    let mut normalized = arguments.clone();
    if matches!(
        tool,
        "coordinator_submit" | "coordinator_verify" | "worker_verify" | "reviewer_verify"
    ) && let (Some(request_generation), Some(public_generation), Some(oracle_action)) = (
        arguments.get("generation").and_then(Value::as_u64),
        selected_action
            .and_then(|action| action.get("generation"))
            .and_then(Value::as_u64),
        oracle.observation().eligible_action(),
    ) && request_generation == public_generation
        && selected_action
            .is_some_and(|action| public_action_identity_matches(action, oracle_action))
    {
        normalized["generation"] = json!(oracle_action.generation());
    }
    normalized
}

fn oracle_intent_call(tool: &str) -> bool {
    matches!(
        tool,
        "coordinator_start"
            | "coordinator_next"
            | "coordinator_prompt"
            | "coordinator_submit"
            | "coordinator_verify"
            | "worker_prompt"
            | "worker_verify"
            | "reviewer_prompt"
            | "reviewer_verify"
            | "coordinator_generate"
            | "coordinator_publish"
    )
}

fn oracle_observation_call(tool: &str) -> bool {
    oracle_intent_call(tool) || tool == "coordinator_status"
}

fn normalized_lifecycle_generation(stage: &str, actions: &[Value]) -> u64 {
    if stage == "not_started" {
        return 0;
    }
    let accepted = |wanted_stage: &str, path_suffix: Option<&str>| {
        actions.iter().any(|action| {
            action.get("stage").and_then(Value::as_str) == Some(wanted_stage)
                && path_suffix.is_none_or(|suffix| {
                    action
                        .get("path")
                        .and_then(Value::as_str)
                        .is_some_and(|path| path.ends_with(suffix))
                })
                && action.get("state").and_then(Value::as_str) == Some("accepted")
        })
    };
    let present = |wanted_stage: &str, path_suffix: &str| {
        actions.iter().any(|action| {
            action.get("stage").and_then(Value::as_str) == Some(wanted_stage)
                && action
                    .get("path")
                    .and_then(Value::as_str)
                    .is_some_and(|path| path.ends_with(path_suffix))
        })
    };
    let mut generation = 1;
    generation += u64::from(accepted("authored_planning", None));
    generation += u64::from(accepted("planning_review", None));
    generation +=
        u64::from(accepted("implementation", Some("/T01")) || present("task_review", "/T01"));
    generation += u64::from(accepted("task_review", Some("/T01")));
    generation +=
        u64::from(accepted("implementation", Some("/T02")) || present("task_review", "/T02"));
    generation += u64::from(accepted("task_review", Some("/T02")));
    generation += u64::from(accepted("holistic_cycle_review", None));
    generation += u64::from(accepted("initiative_sprawl_review", None));
    generation += u64::from(accepted("semver_classification", None));
    generation += u64::from(accepted("generated_planning_snapshot", None));
    generation + u64::from(accepted("authorized_publication", None))
}

fn public_cursor(status: &Value) -> Option<u64> {
    status
        .pointer("/structuredContent/workspace/cursor")
        .or_else(|| status.pointer("/structuredContent/workspace_cursor"))
        .and_then(Value::as_u64)
}

fn cursor_effect(result: &Value, prior_status: Option<&Value>, raw_status: &Value) -> &'static str {
    let prior = prior_status
        .and_then(public_cursor)
        .or_else(|| public_cursor(result));
    match (prior, public_cursor(raw_status)) {
        (Some(before), Some(after)) if before == after => "unchanged",
        (Some(before), Some(after)) if before.checked_add(1) == Some(after) => "advanced_once",
        (Some(_), Some(_)) => "changed",
        _ => "unknown",
    }
}

fn invalidated_paths(result: &Value) -> Vec<&'static str> {
    result
        .pointer("/structuredContent/invalidated_paths")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(normalize_path)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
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

fn normalized_action_value_for_expected(
    value: &Value,
    expected: Option<&super::lifecycle_oracle::EligibleAction>,
) -> Value {
    let mut normalized = normalized_action_value(value);
    if normalized["kind"] == json!("unknown")
        && let Some(expected) = expected
        && public_assignment_matches(value, expected)
    {
        normalized["kind"] = json!(action_kind_label(expected.kind()));
    }
    normalized
}

fn public_action_identity_matches(
    value: &Value,
    expected: &super::lifecycle_oracle::EligibleAction,
) -> bool {
    let normalized = normalized_action_value_for_expected(value, Some(expected));
    let expected = action_value(expected);
    normalized.get("role") == expected.get("role")
        && normalized.get("kind") == expected.get("kind")
        && normalized.get("path") == expected.get("path")
}

fn public_assignment_matches(
    value: &Value,
    expected: &super::lifecycle_oracle::EligibleAction,
) -> bool {
    let Some(assignment) = expected.publication_assignment() else {
        return false;
    };
    let expected_wire = match assignment {
        PublicationAssignment::InitiativeSprawlReview => {
            ("reviewer", "review", "initiative_sprawl_review")
        }
        PublicationAssignment::SemverClassification => {
            ("coordinator", "verify", "semver_classification")
        }
        PublicationAssignment::GeneratedPlanningSnapshot => {
            ("coordinator", "generate", "generated_planning_snapshot")
        }
        PublicationAssignment::AuthorizedPublication => {
            ("coordinator", "publish", "authorized_publication")
        }
    };
    value.get("role").and_then(Value::as_str) == Some(expected_wire.0)
        && value.get("action").and_then(Value::as_str) == Some(expected_wire.1)
        && value.get("stage").and_then(Value::as_str) == Some(expected_wire.2)
        && normalize_path(value.get("path").and_then(Value::as_str).unwrap_or(""))
            == path_label(expected.path())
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
        "cursor_effect": cursor_effect_label(observation.cursor_effect()),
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

const fn cursor_effect_label(state: super::lifecycle_oracle::CursorEffect) -> &'static str {
    match state {
        super::lifecycle_oracle::CursorEffect::Unchanged => "unchanged",
        super::lifecycle_oracle::CursorEffect::AdvancedOnce => "advanced_once",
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
    if action
        .pointer("/reservation/active")
        .and_then(Value::as_bool)
        == Some(true)
    {
        return "reserved";
    }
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
    let (expected, observed, detail) = compare_public_observation(
        &mutated,
        &json!({"isError": false, "structuredContent": {"workspace_cursor": 0}}),
        None,
        None,
        raw_status,
    )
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

#[cfg(test)]
fn composed_observation_for_mutation_test(
    expected: &PublicObservation,
    result: &Value,
    prior_status: Option<&Value>,
    raw_status: &Value,
) -> Value {
    parse_public_observation(
        expected.eligible_action(),
        result,
        None,
        prior_status,
        raw_status,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conformance::lifecycle_oracle::FixtureMutation;

    fn reserved_author() -> PublicObservation {
        let started = LifecycleOracle::initial()
            .transition(LifecycleAction::start_fresh())
            .expect_accepted("start fixture");
        let action = started
            .observation()
            .eligible_action()
            .cloned()
            .expect("author action");
        started
            .transition(LifecycleAction::reserve(action))
            .expect_accepted("reserve fixture")
            .observation()
    }

    fn status(stage: &str, cursor: u64, actions: Value) -> Value {
        json!({
            "structuredContent": {
                "workspace": {
                    "cursor": cursor,
                    "workspace_key": "repo-sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
                },
                "scope": {"lifecycle_stage": stage, "actions": actions}
            }
        })
    }

    fn action(
        path: &str,
        generation: u64,
        role: &str,
        kind: &str,
        stage: &str,
        state: &str,
    ) -> Value {
        json!({
            "path": path,
            "generation": generation,
            "role": role,
            "action": kind,
            "stage": stage,
            "state": state,
            "dependencies": [],
            "reservation": null
        })
    }

    fn adapter_with_oracle(oracle: LifecycleOracle) -> LifecycleObservationAdapter {
        LifecycleObservationAdapter {
            oracle,
            receipts: BTreeSet::new(),
            implementation_completion_pending: None,
            selected_action: None,
            last_public_state: None,
        }
    }

    fn reserved_planning_review() -> LifecycleOracle {
        let started = LifecycleOracle::initial()
            .transition(LifecycleAction::start_fresh())
            .expect_accepted("start fixture");
        let author = started
            .observation()
            .eligible_action()
            .cloned()
            .expect("author action");
        let planning = started
            .transition(LifecycleAction::reserve(author.clone()))
            .expect_accepted("reserve author")
            .transition(LifecycleAction::complete(author))
            .expect_accepted("complete author");
        let review = planning
            .observation()
            .eligible_action()
            .cloned()
            .expect("planning review action");
        planning
            .transition(LifecycleAction::reserve(review))
            .expect_accepted("reserve planning review")
    }

    #[test]
    fn p04_c03_t02_raw_generation_and_selection_do_not_substitute_oracle_values() {
        let planning = LifecycleOracle::initial()
            .transition(LifecycleAction::start_fresh())
            .expect_accepted("start fixture");
        let author = planning
            .observation()
            .eligible_action()
            .cloned()
            .expect("author");
        let planning = planning
            .transition(LifecycleAction::reserve(author.clone()))
            .expect_accepted("reserve author")
            .transition(LifecycleAction::complete(author))
            .expect_accepted("complete author")
            .observation();
        let raw = status(
            "planning_review",
            5,
            json!([
                action(
                    "P01",
                    1,
                    "coordinator",
                    "author",
                    "authored_planning",
                    "accepted"
                ),
                action("P01", 2, "reviewer", "review", "planning_review", "pending")
            ]),
        );
        let ordinary = composed_observation_for_mutation_test(
            &planning,
            &json!({"isError": false}),
            None,
            &raw,
        );
        let substituted_generation = composed_observation_for_mutation_test(
            &planning.clone().mutated(FixtureMutation::Generation),
            &json!({"isError": false}),
            None,
            &raw,
        );
        assert_eq!(ordinary["generation"], json!(2));
        assert_eq!(ordinary, substituted_generation);
        let mut changed_generation = raw.clone();
        changed_generation["structuredContent"]["scope"]["actions"][0]["state"] = json!("pending");
        let changed_generation = composed_observation_for_mutation_test(
            &planning,
            &json!({"isError": false}),
            None,
            &changed_generation,
        );
        assert_eq!(changed_generation["generation"], json!(1));

        let substituted = composed_observation_for_mutation_test(
            &planning.mutated(FixtureMutation::Action),
            &json!({"isError": false}),
            None,
            &raw,
        );
        assert_eq!(ordinary, substituted);
        assert_eq!(
            ordinary["eligible_action"]["kind"],
            json!("planning_review")
        );
    }

    #[test]
    fn p04_c03_t02_raw_dependency_and_reservation_axes_reject_mutations() {
        let expected = reserved_author();
        let mut ready = action(
            "P01/I01/S01/C01/T02",
            3,
            "worker",
            "implement",
            "implementation",
            "pending",
        );
        ready["reservation"] = json!({"active": true, "worktree_root": "/tmp/worktree"});
        let raw = status("implementation", 5, json!([ready]));
        let parsed = composed_observation_for_mutation_test(
            &expected,
            &json!({"isError": false}),
            None,
            &raw,
        );
        assert_eq!(parsed["task_two_readiness"], json!("ready"));
        assert_eq!(parsed["reservation"], json!("reserved"));
    }

    #[test]
    fn p04_c03_t02_raw_invalidation_cursor_and_error_axes_reject_mutations() {
        let expected = reserved_author();
        let task_two = action(
            "P01/I01/S01/C01/T02",
            3,
            "worker",
            "implement",
            "implementation",
            "pending",
        );
        let prior = status("implementation", 5, json!([task_two]));
        let after = status("implementation", 6, json!([]));
        let rejected = json!({
            "isError": true,
            "structuredContent": {
                "code": "coordination_rejected",
                "message": "stable rejection",
                "retryable": false,
                "invalidated_paths": ["P01/I01/S01/C01/T02"]
            }
        });
        let parsed =
            composed_observation_for_mutation_test(&expected, &rejected, Some(&prior), &after);
        assert_eq!(parsed["invalidated_paths"], json!(["task_two"]));
        assert_eq!(parsed["cursor_effect"], json!("advanced_once"));
        assert_eq!(parsed["last_error"], json!("CoordinationRejected"));
    }

    #[test]
    fn p04_c03_t02_raw_stage_and_task_progress_mutations_change_observation() {
        let expected = reserved_author();
        let base = status(
            "task_review",
            5,
            json!([
                action(
                    "P01",
                    1,
                    "coordinator",
                    "author",
                    "authored_planning",
                    "accepted"
                ),
                action(
                    "P01",
                    2,
                    "reviewer",
                    "review",
                    "planning_review",
                    "accepted"
                ),
                action(
                    "P01/I01/S01/C01/T01",
                    3,
                    "worker",
                    "implement",
                    "implementation",
                    "accepted"
                ),
                action(
                    "P01/I01/S01/C01/T01",
                    4,
                    "reviewer",
                    "review",
                    "task_review",
                    "accepted"
                ),
                action(
                    "P01/I01/S01/C01/T02",
                    5,
                    "worker",
                    "implement",
                    "implementation",
                    "accepted"
                ),
                action(
                    "P01/I01/S01/C01/T02",
                    6,
                    "reviewer",
                    "review",
                    "task_review",
                    "pending"
                )
            ]),
        );
        let parsed = composed_observation_for_mutation_test(
            &expected,
            &json!({"isError": false}),
            None,
            &base,
        );
        let mut mutations = Vec::new();
        let mut stage = base.clone();
        stage["structuredContent"]["scope"]["lifecycle_stage"] = json!("complete");
        mutations.push(("stage", stage));
        let mut task_one_implementation = base.clone();
        task_one_implementation["structuredContent"]["scope"]["actions"][2]["state"] =
            json!("pending");
        task_one_implementation["structuredContent"]["scope"]["actions"][3]["action"] =
            json!("unknown");
        mutations.push(("task_one_implementation", task_one_implementation));
        let mut task_one_review = base.clone();
        task_one_review["structuredContent"]["scope"]["actions"][3]["state"] = json!("pending");
        mutations.push(("task_one_review", task_one_review));
        let mut task_two_implementation = base.clone();
        task_two_implementation["structuredContent"]["scope"]["actions"][4]["state"] =
            json!("pending");
        task_two_implementation["structuredContent"]["scope"]["actions"][5]["action"] =
            json!("unknown");
        mutations.push(("task_two_implementation", task_two_implementation));
        let mut task_two_review = base.clone();
        task_two_review["structuredContent"]["scope"]["actions"][5]["state"] = json!("accepted");
        mutations.push(("task_two_review", task_two_review));
        for (axis, mutated) in mutations {
            let observed = composed_observation_for_mutation_test(
                &expected,
                &json!({"isError": false}),
                None,
                &mutated,
            );
            assert_ne!(parsed, observed, "raw {axis} mutation was ignored");
        }
    }

    #[test]
    fn p04_c03_t02_post_holistic_and_final_completion_remain_observed() {
        let expected = reserved_author();
        let actions = json!([
            action(
                "P01",
                1,
                "coordinator",
                "author",
                "authored_planning",
                "accepted"
            ),
            action(
                "P01",
                2,
                "reviewer",
                "review",
                "planning_review",
                "accepted"
            ),
            action(
                "P01/I01/S01/C01/T01",
                3,
                "worker",
                "implement",
                "implementation",
                "accepted"
            ),
            action(
                "P01/I01/S01/C01/T01",
                4,
                "reviewer",
                "review",
                "task_review",
                "accepted"
            ),
            action(
                "P01/I01/S01/C01/T02",
                5,
                "worker",
                "implement",
                "implementation",
                "accepted"
            ),
            action(
                "P01/I01/S01/C01/T02",
                6,
                "reviewer",
                "review",
                "task_review",
                "accepted"
            ),
            action(
                "P01/I01/S01/C01",
                7,
                "reviewer",
                "review",
                "holistic_cycle_review",
                "accepted"
            ),
            action(
                "P01/I01/S01/C01",
                8,
                "reviewer",
                "review",
                "initiative_sprawl_review",
                "pending"
            )
        ]);
        let eligible = status("initiative_sprawl_review", 5, actions.clone());
        let mut complete_actions = actions;
        complete_actions[7]["state"] = json!("accepted");
        complete_actions.as_array_mut().expect("actions").extend([
            action(
                "P01/I01",
                1,
                "coordinator",
                "verify",
                "semver_classification",
                "accepted",
            ),
            action(
                "P01",
                1,
                "coordinator",
                "generate",
                "generated_planning_snapshot",
                "accepted",
            ),
            action(
                "P01",
                1,
                "coordinator",
                "publish",
                "authorized_publication",
                "accepted",
            ),
        ]);
        let complete = status("complete", 5, complete_actions);
        let eligible = composed_observation_for_mutation_test(
            &expected,
            &json!({"isError": false}),
            None,
            &eligible,
        );
        let complete = composed_observation_for_mutation_test(
            &expected,
            &json!({"isError": false}),
            None,
            &complete,
        );
        assert_eq!(eligible["stage"], json!("publication_eligible"));
        assert_eq!(eligible["generation"], json!(8));
        assert_eq!(complete["stage"], json!("published"));
        assert_eq!(complete["generation"], json!(12));
        assert_ne!(eligible, complete);
    }

    #[test]
    fn p04_c03_t01_public_observation_adapter_consumes_every_post_holistic_assignment() {
        use crate::conformance::lifecycle_oracle::PublicationAssignment;

        let cases = [
            (
                PublicationAssignment::InitiativeSprawlReview,
                "reviewer",
                "review",
                "initiative_sprawl_review",
            ),
            (
                PublicationAssignment::SemverClassification,
                "coordinator",
                "verify",
                "semver_classification",
            ),
            (
                PublicationAssignment::GeneratedPlanningSnapshot,
                "coordinator",
                "generate",
                "generated_planning_snapshot",
            ),
            (
                PublicationAssignment::AuthorizedPublication,
                "coordinator",
                "publish",
                "authorized_publication",
            ),
        ];

        for (assignment, role, kind, stage) in cases {
            let oracle = LifecycleOracle::fixtures_for_each_stage()
                .into_iter()
                .find(|candidate| {
                    let observation = candidate.observation();
                    observation.reservation() == ReservationState::Available
                        && observation.eligible_action().is_some_and(|action| {
                            action.publication_assignment() == Some(assignment)
                        })
                })
                .expect("post-holistic oracle fixture");
            let expected = oracle.observation();
            let raw = status(
                stage,
                5,
                json!([action("P01", 1, role, kind, stage, "pending")]),
            );
            let observed = composed_observation_for_mutation_test(
                &expected,
                &json!({"isError": false}),
                None,
                &raw,
            );

            assert_eq!(
                observed["eligible_action"],
                action_value(expected.eligible_action().expect("eligible assignment")),
                "adapter filtered oracle-owned assignment {assignment:?}"
            );
        }
    }

    #[test]
    fn p04_c03_t01_request_generation_normalization_requires_assignment_identity() {
        let oracle = LifecycleOracle::fixtures_for_each_stage()
            .into_iter()
            .find(|candidate| {
                candidate
                    .observation()
                    .eligible_action()
                    .is_some_and(|action| {
                        action.publication_assignment()
                            == Some(PublicationAssignment::InitiativeSprawlReview)
                    })
            })
            .expect("initiative sprawl oracle fixture");
        let oracle_generation = oracle
            .observation()
            .eligible_action()
            .expect("eligible assignment")
            .generation();
        let arguments = json!({"generation": 1, "outcome": "accepted"});
        let selected = action(
            "P01",
            1,
            "reviewer",
            "review",
            "initiative_sprawl_review",
            "pending",
        );

        assert_eq!(
            normalize_request_for_oracle(
                "coordinator_submit",
                &arguments,
                &oracle,
                Some(&selected),
            )["generation"],
            json!(oracle_generation)
        );

        let mut wrong_assignment = selected;
        wrong_assignment["role"] = json!("coordinator");
        assert_eq!(
            normalize_request_for_oracle(
                "coordinator_submit",
                &arguments,
                &oracle,
                Some(&wrong_assignment),
            )["generation"],
            json!(1),
            "a coincidental public generation must not select oracle semantics"
        );
    }

    #[test]
    fn p04_c03_t01_lifecycle_observation_capability_ignores_scenario_id_label() {
        let fixture = std::path::Path::new(
            "tests/conformance/scenario_cases/schema-v1/canonical-lifecycle-oracle.json",
        );
        let mut renamed: Value = serde_json::from_str(include_str!(
            "scenario_cases/schema-v1/canonical-lifecycle-oracle.json"
        ))
        .expect("canonical lifecycle scenario");
        renamed["id"] = json!("renamed-lifecycle-fixture");
        for (index, step) in renamed["steps"]
            .as_array_mut()
            .expect("scenario steps")
            .iter_mut()
            .enumerate()
        {
            step["id"] = json!(format!("renamed-step-{index:04}"));
        }
        let renamed = serde_json::to_vec(&renamed).expect("renamed scenario JSON");
        let validated =
            crate::conformance::scenario_loader::parse_scenario_bytes(fixture, &renamed)
                .expect("renamed labels remain a valid scenario");
        assert_eq!(validated.document().id(), "renamed-lifecycle-fixture");
        assert!(LifecycleObservationAdapter::for_fixture(validated.source()).is_some());
        assert!(
            LifecycleObservationAdapter::for_fixture(std::path::Path::new(
                "tests/conformance/scenario_cases/schema-v1/runner-controls.json"
            ))
            .is_none(),
            "unrelated fixtures must not acquire lifecycle semantics"
        );
    }

    #[test]
    fn p04_c03_t01_failed_request_rejection_ignores_step_id_label() {
        let oracle = reserved_planning_review();
        let arguments = json!({"path":"P01", "format":"json"});
        let result = json!({
            "isError": true,
            "structuredContent": {
                "code": "authorization_denied",
                "message": "reserved by a reviewer",
                "retryable": false,
                "path": "P01"
            }
        });
        let before = oracle.observation();
        let mut observations = Vec::new();

        for step_id in [
            "reject-stale-coordinator-prompt-after-author",
            "arbitrary-renamed-step",
            "label-with-no-semantic-hint",
        ] {
            let mut adapter = adapter_with_oracle(oracle.clone());
            adapter
                .observe(step_id, "coordinator_prompt", &arguments, &result, None)
                .expect("request-derived authorization rejection");
            observations.push((adapter.oracle.observation(), adapter.receipts.clone()));
        }

        assert!(observations.iter().all(|(next, _)| next == &before));
        assert!(observations.windows(2).all(|pair| pair[0] == pair[1]));
    }

    #[test]
    fn p04_c03_t01_failed_request_receipts_ignore_step_id_label() {
        let oracle = reserved_planning_review();
        let arguments = json!({"path":"P01", "format":"json"});
        let lowered = lower_mcp_intent("coordinator_prompt", &arguments, &oracle);
        let mut canonical = adapter_with_oracle(oracle.clone());
        let mut renamed = adapter_with_oracle(oracle);

        canonical.observe_semantic_receipts(&lowered, false);
        renamed.observe_semantic_receipts(&lowered, false);

        assert_eq!(renamed.receipts(), canonical.receipts());
        assert_eq!(
            renamed.receipts(),
            &BTreeSet::from(["stale-prompt".to_owned()])
        );
    }

    #[test]
    fn p04_c03_t01_rejection_and_receipts_change_only_with_request_or_pre_state() {
        let planning = reserved_planning_review();
        let project = json!({"path":"P01", "format":"json"});
        let task = json!({"path":"P01/I01/S01/C01/T01", "format":"json"});
        let stale = lower_mcp_intent("coordinator_prompt", &project, &planning);
        let wrong_tool = lower_mcp_intent("worker_prompt", &project, &planning);
        let wrong_path = lower_mcp_intent("coordinator_prompt", &task, &planning);

        assert_eq!(
            stale
                .clone()
                .expect_rejected("reserved stale coordinator prompt")
                .stable_rejection()
                .expect("stable rejection")
                .code(),
            StableErrorCode::AuthorizationDenied
        );
        for changed in [wrong_tool.clone(), wrong_path] {
            assert_eq!(
                changed
                    .expect_rejected("request mutation changes the rejection")
                    .stable_rejection()
                    .expect("stable rejection")
                    .code(),
                StableErrorCode::CoordinationRejected
            );
        }

        let started = LifecycleOracle::initial()
            .transition(LifecycleAction::start_fresh())
            .expect_accepted("start fixture");
        let author = started
            .observation()
            .eligible_action()
            .cloned()
            .expect("author action");
        let reserved_author = started
            .transition(LifecycleAction::reserve(author))
            .expect_accepted("reserve author");
        assert!(
            lower_mcp_intent("coordinator_prompt", &project, &reserved_author).is_action(),
            "pre-state mutation must change rejection to an admitted intent"
        );

        let mut stale_receipts = adapter_with_oracle(planning.clone());
        stale_receipts.observe_semantic_receipts(&stale, false);
        let mut wrong_tool_receipts = adapter_with_oracle(planning);
        wrong_tool_receipts.observe_semantic_receipts(&wrong_tool, false);
        assert_eq!(
            stale_receipts.receipts(),
            &BTreeSet::from(["stale-prompt".to_owned()])
        );
        assert_eq!(
            wrong_tool_receipts.receipts(),
            &BTreeSet::from(["illegal-role-stage".to_owned()])
        );
    }

    #[test]
    fn p04_c03_t02_every_stable_rejection_field_is_compared_exactly() {
        let public_state = status("planning_review", 5, json!([]));
        let oracle = reserved_planning_review();
        let arguments = json!({"path":"P01", "format":"json"});
        let rejection = lower_mcp_intent("coordinator_prompt", &arguments, &oracle)
            .expect_rejected("reserved stale coordinator prompt")
            .stable_rejection()
            .expect("stable rejection");
        let base = json!({
            "isError": true,
            "structuredContent": {
                "code": "authorization_denied",
                "message": "wrong role",
                "retryable": false,
                "path": "P01",
                "actor_workspace": public_state["structuredContent"]["workspace"]["workspace_key"]
            }
        });
        for (pointer, replacement) in [
            ("/structuredContent/code", json!("coordination_rejected")),
            ("/structuredContent/message", json!("")),
            ("/structuredContent/retryable", json!(true)),
            ("/structuredContent/path", Value::Null),
            ("/structuredContent/expected_generation", json!(1)),
            ("/structuredContent/observed_generation", json!(2)),
            ("/structuredContent/actor_workspace", Value::Null),
            (
                "/structuredContent/target_workspace",
                json!("repo-sha256:changed"),
            ),
        ] {
            let mut mutated = base.clone();
            if let Some(slot) = mutated.pointer_mut(pointer) {
                *slot = replacement;
            } else {
                let field = pointer.rsplit('/').next().expect("field");
                mutated["structuredContent"][field] = replacement;
            }
            assert!(
                compare_stable_rejection(
                    rejection,
                    &arguments,
                    &oracle,
                    &mutated,
                    Some(&public_state),
                )
                .is_err(),
                "stable rejection mutation at {pointer} was ignored"
            );
        }
    }
}
