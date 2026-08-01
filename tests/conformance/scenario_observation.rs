use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::lifecycle_oracle::{
    ActionKind, CreateEffect, ImportEffect, ImportFixtureAuthority, IntentBranch, IntentLowering,
    LifecycleAction, LifecycleOracle, McpSemanticAction, MutationEffect, OracleStage, Path,
    PublicActionWireExpectation, PublicActionWireKey, PublicObservation,
    PublicReadbackWireExpectation, PublicResult, PublicationAssignment, PurgeEffect,
    ReservationState, Role, StableErrorCode, StableRejection, lower_mcp_intent,
};
use super::scenario_model::{ScenarioDocument, StateEffect, Step};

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
    prepared: Option<PreparedLifecycleIntent>,
    last_public_state: Option<Value>,
}

#[derive(Debug, Clone)]
struct PreparedLifecycleIntent {
    step: String,
    tool: String,
    arguments: Value,
    before: LifecycleOracle,
    lowered: Option<IntentLowering>,
    readback_before: PublicReadbackWireExpectation,
    successor: Option<PreparedOracleSuccessor>,
}

#[derive(Debug, Clone)]
struct PreparedOracleSuccessor {
    oracle: LifecycleOracle,
    transition_result: Option<PublicResult>,
    readback: PublicObservation,
    wire_readback: PublicReadbackWireExpectation,
}

fn prepare_oracle_successor(
    before: &LifecycleOracle,
    action: &McpSemanticAction,
    arguments: &Value,
    assignment_workspace: Option<&str>,
    public_readback_scoped: bool,
) -> PreparedOracleSuccessor {
    let mut readback = None;
    let (oracle, transition_result) = match action.mutation_effect() {
        Some(MutationEffect::Lifecycle(action)) => {
            if let LifecycleAction::Complete(completed) = action
                && matches!(
                    completed.kind(),
                    ActionKind::Implement | ActionKind::Correct
                )
                && arguments.get("outcome").and_then(Value::as_str) == Some("completed")
            {
                readback = Some(before.pending_completion_observation(completed));
            }
            let transition = before.clone().transition(action.clone());
            let transition_result = transition.result();
            (
                transition.expect_accepted("normalized admitted action has an oracle successor"),
                transition_result,
            )
        }
        Some(_effect) => (
            before
                .clone()
                .apply_request_effect(action)
                .expect("normalized administrative action has an oracle successor"),
            None,
        ),
        None => (before.clone(), None),
    };
    let readback = readback.unwrap_or_else(|| oracle.observation());
    let wire_readback = before.public_wire_expectation_for_request(
        &readback,
        Some(action),
        arguments,
        assignment_workspace,
        public_readback_scoped,
    );
    PreparedOracleSuccessor {
        oracle,
        transition_result,
        readback,
        wire_readback,
    }
}

impl LifecycleObservationAdapter {
    pub(crate) fn for_scenario(
        scenario: &ScenarioDocument,
        fixture_workspace: &std::path::Path,
        import_authority: Option<ImportFixtureAuthority>,
    ) -> Option<Self> {
        scenario_supports_lifecycle_oracle(scenario).then(|| Self {
            oracle: LifecycleOracle::initial_for_fixture_authority(
                fixture_workspace.to_string_lossy().into_owned(),
                import_authority,
            ),
            receipts: BTreeSet::new(),
            prepared: None,
            last_public_state: None,
        })
    }

    pub(crate) fn receipts(&self) -> &BTreeSet<String> {
        &self.receipts
    }

    pub(crate) fn prepare(
        &mut self,
        step: &str,
        tool: &str,
        arguments: &Value,
    ) -> Result<(), OracleMismatch> {
        self.prepare_in_workspace(step, tool, arguments, None, true)
    }

    pub(crate) fn prepare_in_workspace(
        &mut self,
        step: &str,
        tool: &str,
        arguments: &Value,
        assignment_workspace: Option<&str>,
        public_readback_scoped: bool,
    ) -> Result<(), OracleMismatch> {
        if self.prepared.is_some() {
            return Err(OracleMismatch {
                prior: oracle_value(&self.oracle.observation()),
                expected: json!({"pending_expectation":"closed before the next request"}),
                observed: json!({"step":step, "tool":tool, "arguments":arguments}),
                detail: "a lifecycle request was issued before its typed expectation closed"
                    .to_owned(),
            });
        }
        let before = self.oracle.clone();
        let readback_before = before.public_wire_expectation_for_request(
            &before.observation(),
            None,
            arguments,
            assignment_workspace,
            public_readback_scoped,
        );
        let normalized_arguments = arguments.clone();
        let lowered = oracle_intent_call(tool)
            .then(|| lower_mcp_intent(tool, &normalized_arguments, &before));
        let successor = lowered.as_ref().and_then(|lowered| match lowered {
            IntentLowering::Action(action) => Some(prepare_oracle_successor(
                &before,
                action,
                &normalized_arguments,
                assignment_workspace,
                public_readback_scoped,
            )),
            IntentLowering::Rejected(_) => None,
        });
        self.prepared = Some(PreparedLifecycleIntent {
            step: step.to_owned(),
            tool: tool.to_owned(),
            arguments: normalized_arguments,
            before,
            lowered,
            readback_before,
            successor,
        });
        Ok(())
    }

    pub(crate) fn observe(
        &mut self,
        step: &str,
        tool: &str,
        arguments: &Value,
        result: &Value,
        public_state: Option<&Value>,
    ) -> Result<(), OracleMismatch> {
        self.observe_prepared(step, tool, arguments, result, public_state)
    }

    pub(crate) fn observe_prepared(
        &mut self,
        step: &str,
        tool: &str,
        arguments: &Value,
        result: &Value,
        public_state: Option<&Value>,
    ) -> Result<(), OracleMismatch> {
        let Some(prepared) = self.prepared.clone() else {
            return Err(OracleMismatch {
                prior: oracle_value(&self.oracle.observation()),
                expected: json!({
                    "pre_execution_expectation": "prepared before transport execution"
                }),
                observed: json!({"step":step, "tool":tool, "arguments":arguments}),
                detail: "executed lifecycle request had no pre-execution expectation".to_owned(),
            });
        };
        if prepared.step != step || prepared.tool != tool || prepared.arguments != *arguments {
            return Err(OracleMismatch {
                prior: oracle_value(&prepared.before.observation()),
                expected: json!({
                    "step": prepared.step,
                    "tool": prepared.tool,
                    "arguments": prepared.arguments,
                }),
                observed: json!({"step":step, "tool":tool, "arguments":arguments}),
                detail: "executed request did not match its pre-execution lifecycle expectation"
                    .to_owned(),
            });
        }
        let prior = prepared.before.observation();
        let readback_before = prepared.readback_before.clone();
        let successful = result.get("isError").and_then(Value::as_bool) != Some(true);
        let normalized_arguments = prepared.arguments;
        let lowered = prepared.lowered;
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
                &prepared.before,
                result,
                public_state.or(self.last_public_state.as_ref()),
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
                let expected_wire = readback_before
                    .clone()
                    .with_last_error(stable_rejection.code());
                compare_public_observation_value_in_workspace(
                    expected,
                    &expected_wire,
                    result,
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
            self.observe_semantic_receipts(&IntentLowering::Rejected(rejection), false);
            self.prepared = None;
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
        let prepared_successor = prepared
            .successor
            .unwrap_or_else(|| PreparedOracleSuccessor {
                oracle: prepared.before,
                transition_result: None,
                readback: prior.clone(),
                wire_readback: readback_before,
            });
        let wire_readback = prepared_successor.wire_readback.clone();
        let expected_oracle = prepared_successor.oracle;
        let transition_result = prepared_successor.transition_result;

        if tool == "coordinator_next" {
            let action = wire_readback.action().ok_or_else(|| OracleMismatch {
                prior: oracle_value(&prior),
                expected: wire_readback.value(),
                observed: Value::Null,
                detail: format!("oracle has no raw assignment selection key at {step}"),
            })?;
            self.assert_assignment_result_in_workspace(step, action, result, &prior)?;
        }
        if let Some(action) = semantic.as_ref() {
            compare_raw_success(action, transition_result, &prior, arguments, result).map_err(
                |(expected, observed, detail)| OracleMismatch {
                    prior: oracle_value(&prior),
                    expected,
                    observed,
                    detail: format!("raw success divergence at {step}: {detail}"),
                },
            )?;
        }

        if let Some(effect) = semantic
            .as_ref()
            .and_then(McpSemanticAction::mutation_effect)
            .filter(|effect| {
                matches!(
                    effect,
                    MutationEffect::Create(_)
                        | MutationEffect::Import(_)
                        | MutationEffect::Purge(_)
                )
            })
        {
            let Some(public_state) = public_state else {
                return Err(OracleMismatch {
                    prior: oracle_value(&prior),
                    expected: json!({"public_readback":"required before administrative successor commit"}),
                    observed: Value::Null,
                    detail: format!(
                        "administrative expectation at {step} has no explicit public readback"
                    ),
                });
            };
            compare_administrative_readback(
                effect,
                &expected_oracle,
                &wire_readback,
                result,
                self.last_public_state.as_ref(),
                public_state,
            )
            .map_err(|(expected, observed, detail)| OracleMismatch {
                prior: oracle_value(&prior),
                expected,
                observed,
                detail: format!("administrative readback divergence at {step}: {detail}"),
            })?;
            self.oracle = expected_oracle;
            self.last_public_state = Some(public_state.clone());
            self.prepared = None;
            if let Some(lowered) = semantic
                .as_ref()
                .map(|action| IntentLowering::Action(action.clone()))
            {
                self.observe_semantic_receipts(&lowered, true);
            }
            return Ok(());
        }

        if !oracle_observation_call(tool) {
            self.oracle = expected_oracle;
            if let Some(public_state) = public_state {
                self.last_public_state = Some(public_state.clone());
            }
            if let Some(lowered) = semantic
                .as_ref()
                .map(|action| IntentLowering::Action(action.clone()))
            {
                self.observe_semantic_receipts(&lowered, true);
            }
            self.prepared = None;
            return Ok(());
        }

        let Some(public_state) = public_state else {
            if expected_oracle == self.oracle {
                if let Some(lowered) = semantic
                    .as_ref()
                    .map(|action| IntentLowering::Action(action.clone()))
                {
                    self.observe_semantic_receipts(&lowered, true);
                }
                self.prepared = None;
                return Ok(());
            }
            return Err(OracleMismatch {
                prior: oracle_value(&prior),
                expected: json!({"public_readback":"required before successor commit"}),
                observed: Value::Null,
                detail: format!("lifecycle expectation at {step} has no public readback"),
            });
        };
        let expected = prepared_successor.readback;
        let comparison = compare_public_observation_value_in_workspace(
            oracle_value(&expected),
            &wire_readback,
            result,
            self.last_public_state.as_ref(),
            public_state,
        );
        comparison.map_err(|(expected, observed, detail)| OracleMismatch {
            prior: oracle_value(&prior),
            expected,
            observed,
            detail: format!("oracle divergence at {step}: {detail}"),
        })?;
        self.oracle = expected_oracle;
        self.last_public_state = Some(public_state.clone());
        if let Some(lowered) = semantic
            .as_ref()
            .map(|action| IntentLowering::Action(action.clone()))
        {
            self.observe_semantic_receipts(&lowered, true);
        }
        self.prepared = None;
        Ok(())
    }

    pub(crate) fn ensure_closed(&self) -> Result<(), OracleMismatch> {
        if self.prepared.is_none() {
            return Ok(());
        }
        Err(OracleMismatch {
            prior: oracle_value(&self.oracle.observation()),
            expected: json!({"pending_expectation":"closed before scenario completion"}),
            observed: json!({
                "prepared": self.prepared.as_ref().map(|prepared| prepared.step.as_str())
            }),
            detail: "scenario completed with an open typed lifecycle expectation".to_owned(),
        })
    }

    #[cfg(test)]
    fn observe_prepared_for_test(
        &mut self,
        step: &str,
        tool: &str,
        arguments: &Value,
        result: &Value,
        public_state: Option<&Value>,
    ) -> Result<(), OracleMismatch> {
        self.prepare(step, tool, arguments)?;
        self.observe(step, tool, arguments, result, public_state)
    }

    #[cfg(test)]
    fn observe_prepared_for_test_with_scope(
        &mut self,
        step: &str,
        tool: &str,
        arguments: &Value,
        result: &Value,
        public_state: Option<&Value>,
        public_readback_scoped: bool,
    ) -> Result<(), OracleMismatch> {
        self.prepare_in_workspace(step, tool, arguments, None, public_readback_scoped)?;
        self.observe(step, tool, arguments, result, public_state)
    }

    #[cfg(test)]
    fn assert_assignment_result(
        &self,
        step: &str,
        _expected: &super::lifecycle_oracle::EligibleAction,
        result: &Value,
        prior: &PublicObservation,
    ) -> Result<(), OracleMismatch> {
        let wire = prior.public_wire_expectation(None, false);
        let expected = wire.action().ok_or_else(|| OracleMismatch {
            prior: oracle_value(prior),
            expected: wire.value(),
            observed: Value::Null,
            detail: format!("oracle has no raw assignment selection key at {step}"),
        })?;
        self.assert_assignment_result_in_workspace(step, expected, result, prior)
    }

    fn assert_assignment_result_in_workspace(
        &self,
        step: &str,
        expected: &PublicActionWireExpectation,
        result: &Value,
        prior: &PublicObservation,
    ) -> Result<(), OracleMismatch> {
        let structured = result.get("structuredContent").unwrap_or(&Value::Null);
        let observed_action = RawPublicAction::parse(structured);
        let mut observed = observed_action.selected_value();
        let mut expected_value = expected.key().value();
        expected_value["state"] = json!(expected.state());
        if let Some(workspace) = expected.assignment_workspace() {
            observed["assignment_workspace"] = structured
                .pointer("/repository/repository_root")
                .cloned()
                .unwrap_or(Value::Null);
            expected_value["assignment_workspace"] = json!(workspace);
        }
        if observed == expected_value {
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
                    IntentBranch::AdminImport => {
                        self.receipts.insert("administrative-import".to_owned());
                    }
                    IntentBranch::AdminPurge => match action.mutation_effect() {
                        Some(MutationEffect::Purge(PurgeEffect::Preview { .. })) => {
                            self.receipts
                                .insert("administrative-purge-preview".to_owned());
                        }
                        Some(MutationEffect::Purge(PurgeEffect::Execute { .. })) => {
                            self.receipts
                                .insert("administrative-purge-apply".to_owned());
                        }
                        _ => {}
                    },
                    _ => {}
                }
                if let Some(lifecycle) = action.lifecycle_action() {
                    match lifecycle {
                        LifecycleAction::StartImportedCandidate => {
                            self.receipts.insert("imported-review-seed".to_owned());
                        }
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

fn scenario_supports_lifecycle_oracle(scenario: &ScenarioDocument) -> bool {
    let calls = scenario
        .steps()
        .iter()
        .filter_map(|step| match step {
            Step::McpCall {
                tool, state_effect, ..
            }
            | Step::Readback {
                tool, state_effect, ..
            } => Some((tool.as_str(), state_effect)),
            Step::GitCommit { .. }
            | Step::GitDirty { .. }
            | Step::GitClean { .. }
            | Step::ServerRestart { .. }
            | Step::LeaderKill { .. }
            | Step::Parallel { .. }
            | Step::Barrier { .. } => None,
        })
        .collect::<Vec<_>>();
    let has = |tool: &str| calls.iter().any(|(candidate, _)| *candidate == tool);
    let has_readback = |tool: &str| {
        calls.iter().any(|(candidate, effect)| {
            *candidate == tool
                && matches!(
                    effect,
                    StateEffect::Readback {
                        tool,
                        ..
                    } if tool == "coordinator_status"
                )
        })
    };

    let canonical_lifecycle = !has("admin_import")
        && !has("admin_purge")
        && [
            "coordinator_create",
            "coordinator_start",
            "coordinator_next",
            "coordinator_submit",
            "coordinator_status",
            "worker_prompt",
            "worker_verify",
            "reviewer_prompt",
            "reviewer_verify",
        ]
        .into_iter()
        .all(has);
    let administrative_lifecycle = !has("coordinator_create")
        && [
            "admin_import",
            "coordinator_start",
            "coordinator_next",
            "coordinator_status",
            "admin_purge",
        ]
        .into_iter()
        .all(has)
        && has_readback("admin_import")
        && has_readback("coordinator_start")
        && calls
            .iter()
            .filter(|(tool, _)| *tool == "admin_purge")
            .count()
            == 2
        && calls
            .iter()
            .filter(|(tool, effect)| {
                *tool == "admin_purge"
                    && matches!(
                        effect,
                        StateEffect::Readback {
                            tool,
                            ..
                        } if tool == "coordinator_status"
                    )
            })
            .count()
            == 2;

    canonical_lifecycle || administrative_lifecycle
}

pub(crate) fn compare_public_observation(
    expected: &PublicObservation,
    result: &Value,
    prior_status: Option<&Value>,
    raw_status: &Value,
) -> Result<(), (Value, Value, String)> {
    let expected_value = oracle_value(expected);
    let wire = expected.public_wire_expectation(None, false);
    compare_public_wire_observation(&expected_value, &wire, result, prior_status, raw_status)
}

fn compare_public_observation_value_in_workspace(
    expected_value: Value,
    wire: &PublicReadbackWireExpectation,
    result: &Value,
    prior_status: Option<&Value>,
    raw_status: &Value,
) -> Result<(), (Value, Value, String)> {
    compare_public_wire_observation(&expected_value, wire, result, prior_status, raw_status)
}

fn compare_public_wire_observation(
    expected_value: &Value,
    wire: &PublicReadbackWireExpectation,
    result: &Value,
    prior_status: Option<&Value>,
    raw_status: &Value,
) -> Result<(), (Value, Value, String)> {
    let expected = public_readback_comparison(expected_value, wire);
    let observed = parse_public_observation(wire, result, prior_status, raw_status);
    if expected == observed.value {
        Ok(())
    } else {
        Err((
            json!({
                "oracle": expected_value,
                "wire": expected,
            }),
            observed.value,
            observed.selection_issue.unwrap_or_else(|| {
                "expected oracle-owned wire fields and typed raw public readback differ".to_owned()
            }),
        ))
    }
}

fn parse_public_observation(
    expected: &PublicReadbackWireExpectation,
    result: &Value,
    prior_status: Option<&Value>,
    raw_status: &Value,
) -> ParsedPublicObservation {
    parse_public_observation_in_workspace(expected, result, prior_status, raw_status)
}

#[derive(Debug)]
struct ParsedPublicObservation {
    value: Value,
    selection_issue: Option<String>,
}

#[derive(Debug, Clone, Copy)]
struct RawPublicAction<'a> {
    source: &'a Value,
    role: Option<&'a str>,
    action: Option<&'a str>,
    stage: Option<&'a str>,
    path: Option<&'a str>,
    generation: Option<u64>,
    state: Option<&'a str>,
}

impl<'a> RawPublicAction<'a> {
    fn parse(source: &'a Value) -> Self {
        Self {
            source,
            role: source.get("role").and_then(Value::as_str),
            action: source.get("action").and_then(Value::as_str),
            stage: source.get("stage").and_then(Value::as_str),
            path: source.get("path").and_then(Value::as_str),
            generation: source.get("generation").and_then(Value::as_u64),
            state: source.get("state").and_then(Value::as_str),
        }
    }

    fn has_key(self, expected: &PublicActionWireKey) -> bool {
        self.role == Some(expected.role())
            && self.action == Some(expected.action())
            && self.stage == Some(expected.stage())
            && self.path == Some(expected.path())
            && self.generation == Some(expected.generation())
    }

    fn key_value(self) -> Value {
        json!({
            "role": self.role,
            "action": self.action,
            "stage": self.stage,
            "path": self.path,
            "generation": self.generation,
        })
    }

    fn selected_value(self) -> Value {
        let mut value = self.key_value();
        value["state"] = self.state.map_or(Value::Null, Value::from);
        value
    }

    fn dependencies(self) -> Value {
        self.source
            .get("dependencies")
            .cloned()
            .unwrap_or(Value::Null)
    }

    fn reservation_active(self) -> Value {
        self.source
            .pointer("/reservation/active")
            .cloned()
            .unwrap_or(Value::Null)
    }

    fn assignment_workspace(self) -> Value {
        self.source
            .pointer("/assignment/repository/repository_root")
            .cloned()
            .unwrap_or(Value::Null)
    }
}

fn parse_public_observation_in_workspace(
    expected: &PublicReadbackWireExpectation,
    result: &Value,
    prior_status: Option<&Value>,
    raw_status: &Value,
) -> ParsedPublicObservation {
    let scope = raw_status
        .pointer("/structuredContent/scope")
        .unwrap_or(&Value::Null);
    let actions = scope
        .get("actions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(RawPublicAction::parse)
        .collect::<Vec<_>>();
    let selection = select_raw_public_action(&actions, expected.action(), expected);
    let (selected, selection_issue) = match selection {
        Ok(selected) => (selected, None),
        Err(issue) => (None, Some(issue)),
    };
    let mut observation = json!({
        "public_readback_stage": scope.get("lifecycle_stage").cloned().unwrap_or(Value::Null),
        "eligible_action": selected.map_or(Value::Null, RawPublicAction::selected_value),
        "eligible_dependencies": selected.map_or_else(|| json!([]), RawPublicAction::dependencies),
        "reservation": selected.map_or(Value::Null, RawPublicAction::reservation_active),
        "invalidated_paths": invalidated_paths(result),
        "cursor_effect": cursor_effect(result, prior_status, raw_status),
        "last_error": raw_last_error(result)
    });
    if expected
        .action()
        .and_then(PublicActionWireExpectation::assignment_workspace)
        .is_some()
    {
        observation["assignment_workspace"] =
            selected.map_or(Value::Null, RawPublicAction::assignment_workspace);
    }
    ParsedPublicObservation {
        value: observation,
        selection_issue,
    }
}

fn public_readback_comparison(expected: &Value, wire: &PublicReadbackWireExpectation) -> Value {
    let expected_action = wire.action();
    let expected_selected = expected_action.map(|action| {
        let mut value = action.key().value();
        value["state"] = json!(action.state());
        value
    });
    let mut comparable = json!({
        "public_readback_stage": wire.lifecycle_stage(),
        "eligible_action": expected_selected,
        "eligible_dependencies": expected_action.map_or_else(|| json!([]), |action| json!(action.dependencies())),
        "reservation": expected_action.and_then(PublicActionWireExpectation::reservation_active),
        "invalidated_paths": expected
            .get("invalidated_paths")
            .cloned()
            .unwrap_or(Value::Null),
        "cursor_effect": expected
            .get("cursor_effect")
            .cloned()
            .unwrap_or(Value::Null),
        "last_error": wire.last_error()
    });
    if let Some(workspace) =
        expected_action.and_then(PublicActionWireExpectation::assignment_workspace)
    {
        comparable["assignment_workspace"] = json!(workspace);
    }
    comparable
}

fn select_raw_public_action<'a>(
    actions: &'a [RawPublicAction<'a>],
    expected: Option<&PublicActionWireExpectation>,
    readback: &PublicReadbackWireExpectation,
) -> Result<Option<RawPublicAction<'a>>, String> {
    let Some(expected) = expected else {
        let unexpected = actions
            .iter()
            .copied()
            .filter(|action| readback.action_row_is_selectable(action.state))
            .collect::<Vec<_>>();
        return if unexpected.is_empty() {
            Ok(None)
        } else {
            Err(format!(
                "oracle-owned raw action selection has extra rows: observed={}",
                Value::Array(
                    unexpected
                        .iter()
                        .map(|action| action.selected_value())
                        .collect()
                )
            ))
        };
    };
    let matching = actions
        .iter()
        .copied()
        .filter(|action| action.has_key(expected.key()))
        .collect::<Vec<_>>();
    match matching.as_slice() {
        [selected] => Ok(Some(*selected)),
        [] => Err(format!(
            "oracle-owned raw action key is missing: expected={} observed_keys={}",
            expected.key().value(),
            Value::Array(actions.iter().map(|action| action.key_value()).collect())
        )),
        _ => Err(format!(
            "oracle-owned raw action key is ambiguous: expected={} matching_rows={}",
            expected.key().value(),
            matching.len()
        )),
    }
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

fn compare_raw_success(
    action: &McpSemanticAction,
    transition_result: Option<PublicResult>,
    prior: &PublicObservation,
    arguments: &Value,
    result: &Value,
) -> Result<(), (Value, Value, String)> {
    let expected = expected_raw_success(action, transition_result, prior, arguments);
    let observed = observed_raw_success(action, transition_result, result);
    if expected == observed {
        Ok(())
    } else {
        Err((
            expected,
            observed,
            "exact request-derived raw success fields differ".to_owned(),
        ))
    }
}

fn expected_raw_success(
    action: &McpSemanticAction,
    transition_result: Option<PublicResult>,
    prior: &PublicObservation,
    arguments: &Value,
) -> Value {
    if let Some(effect) = action.mutation_effect() {
        match effect {
            MutationEffect::Create(effect) => return expected_create_success(effect),
            MutationEffect::Import(effect) => return expected_import_success(effect),
            MutationEffect::Purge(effect) => return expected_purge_success(effect),
            MutationEffect::None | MutationEffect::Lifecycle(_) => {}
        }
    }
    let branch = action.branch();
    let path = request_path(branch, arguments);
    let operation = expected_operation(branch);
    let detail = expected_submit_detail(branch);
    let prompt = matches!(
        branch,
        IntentBranch::CoordinatorPrompt | IntentBranch::WorkerPrompt | IntentBranch::ReviewerPrompt
    )
    .then(|| {
        prior
            .public_wire_expectation(None, false)
            .action()
            .map(|action| action.key().value())
    })
    .flatten()
    .unwrap_or(Value::Null);
    json!({
        "is_error": false,
        "semantic_result": transition_result.map(public_result_label),
        "path": path,
        "operation": operation,
        "detail": detail,
        "prompt_assignment": prompt
    })
}

fn observed_raw_success(
    action: &McpSemanticAction,
    transition_result: Option<PublicResult>,
    result: &Value,
) -> Value {
    if let Some(effect) = action.mutation_effect() {
        match effect {
            MutationEffect::Create(_) => return observed_create_success(result),
            MutationEffect::Import(_) => return observed_import_success(result),
            MutationEffect::Purge(effect) => return observed_purge_success(effect, result),
            MutationEffect::None | MutationEffect::Lifecycle(_) => {}
        }
    }
    let branch = action.branch();
    let structured = result.get("structuredContent").unwrap_or(&Value::Null);
    let prompt = match branch {
        IntentBranch::CoordinatorPrompt => structured.get("prompt").unwrap_or(&Value::Null),
        IntentBranch::WorkerPrompt | IntentBranch::ReviewerPrompt => structured,
        _ => &Value::Null,
    };
    let prompt_assignment = if prompt.is_null() {
        Value::Null
    } else {
        json!({
            "role": prompt.get("role").cloned().unwrap_or(Value::Null),
            "action": prompt.get("action").cloned().unwrap_or(Value::Null),
            "stage": prompt.get("stage").cloned().unwrap_or(Value::Null),
            "path": prompt.get("path").cloned().unwrap_or(Value::Null),
            "generation": prompt
                .pointer("/return_contract/exact_generation")
                .or_else(|| prompt.get("generation"))
                .cloned()
                .unwrap_or(Value::Null)
        })
    };
    json!({
        "is_error": result.get("isError").and_then(Value::as_bool).unwrap_or(false),
        "semantic_result": transition_result.map(public_result_label),
        "path": if request_branch_has_raw_path(branch) {
            structured.get("path").cloned().unwrap_or(Value::Null)
        } else {
            Value::Null
        },
        "operation": if expected_operation(branch).is_null() {
            Value::Null
        } else {
            structured.get("operation").cloned().unwrap_or(Value::Null)
        },
        "detail": if expected_submit_detail(branch).is_null() {
            Value::Null
        } else {
            structured.get("detail").cloned().unwrap_or(Value::Null)
        },
        "prompt_assignment": prompt_assignment
    })
}

fn expected_create_success(effect: &CreateEffect) -> Value {
    json!({
        "is_error": false,
        "field_count": 5,
        "kind": effect.kind().public_label(),
        "path": effect.path().normalized(),
        "workspace_cursor": effect.resulting_cursor(),
        "actor_workspace": "<same-canonical-workspace>",
        "target_workspace": "<same-canonical-workspace>"
    })
}

fn observed_create_success(result: &Value) -> Value {
    let structured = result.get("structuredContent").unwrap_or(&Value::Null);
    let actor = structured.get("actor_workspace").and_then(Value::as_str);
    let target = structured.get("target_workspace").and_then(Value::as_str);
    let same_workspace = actor == target && actor.is_some_and(canonical_workspace_key);
    json!({
        "is_error": result.get("isError").and_then(Value::as_bool).unwrap_or(false),
        "field_count": structured.as_object().map(|object| object.len()),
        "kind": structured.get("kind").cloned().unwrap_or(Value::Null),
        "path": structured.get("path").cloned().unwrap_or(Value::Null),
        "workspace_cursor": structured.get("workspace_cursor").cloned().unwrap_or(Value::Null),
        "actor_workspace": if same_workspace { json!("<same-canonical-workspace>") } else { actor.map_or(Value::Null, Value::from) },
        "target_workspace": if same_workspace { json!("<same-canonical-workspace>") } else { target.map_or(Value::Null, Value::from) }
    })
}

fn expected_import_success(effect: &ImportEffect) -> Value {
    json!({
        "is_error": false,
        "field_count": 6,
        "workspace": "<canonical-workspace>",
        "project_path": effect.project_path().normalized(),
        "packet_digest": effect.packet_digest(),
        "workspace_cursor": effect.resulting_cursor(),
        "document_count": effect.document_count(),
        "retired_allocation_count": effect.retired_allocation_count()
    })
}

fn observed_import_success(result: &Value) -> Value {
    let structured = result.get("structuredContent").unwrap_or(&Value::Null);
    let workspace = structured.get("workspace").and_then(Value::as_str);
    json!({
        "is_error": result.get("isError").and_then(Value::as_bool).unwrap_or(false),
        "field_count": structured.as_object().map(|object| object.len()),
        "workspace": if workspace.is_some_and(canonical_workspace_key) { json!("<canonical-workspace>") } else { workspace.map_or(Value::Null, Value::from) },
        "project_path": structured.get("project_path").cloned().unwrap_or(Value::Null),
        "packet_digest": structured.get("packet_digest").cloned().unwrap_or(Value::Null),
        "workspace_cursor": structured.get("workspace_cursor").cloned().unwrap_or(Value::Null),
        "document_count": structured.get("document_count").cloned().unwrap_or(Value::Null),
        "retired_allocation_count": structured.get("retired_allocation_count").cloned().unwrap_or(Value::Null)
    })
}

fn expected_purge_success(effect: &PurgeEffect) -> Value {
    json!({
        "is_error": false,
        "field_count": 6,
        "workspace": "<canonical-workspace>",
        "incarnation": "<nonempty>",
        "cursor": effect.cursor(),
        "project_paths": [effect.project_path().normalized()],
        "confirmation": "<bound-confirmation>",
        "purged": effect.purged()
    })
}

fn observed_purge_success(effect: &PurgeEffect, result: &Value) -> Value {
    let structured = result.get("structuredContent").unwrap_or(&Value::Null);
    let workspace = structured.get("workspace").and_then(Value::as_str);
    let incarnation = structured.get("incarnation").and_then(Value::as_str);
    let confirmation = structured.get("confirmation").and_then(Value::as_str);
    let expected_confirmation = effect.confirmation().map(str::to_owned).or_else(|| {
        Some(format!(
            "purge:{}#{}@{}",
            workspace?,
            incarnation?,
            effect.cursor()
        ))
    });
    json!({
        "is_error": result.get("isError").and_then(Value::as_bool).unwrap_or(false),
        "field_count": structured.as_object().map(|object| object.len()),
        "workspace": if workspace.is_some_and(canonical_workspace_key) { json!("<canonical-workspace>") } else { workspace.map_or(Value::Null, Value::from) },
        "incarnation": if incarnation.is_some_and(|value| !value.is_empty()) { json!("<nonempty>") } else { Value::Null },
        "cursor": structured.get("cursor").cloned().unwrap_or(Value::Null),
        "project_paths": structured.get("project_paths").cloned().unwrap_or(Value::Null),
        "confirmation": if confirmation == expected_confirmation.as_deref() { json!("<bound-confirmation>") } else { confirmation.map_or(Value::Null, Value::from) },
        "purged": structured.get("purged").cloned().unwrap_or(Value::Null)
    })
}

fn canonical_workspace_key(value: &str) -> bool {
    value.strip_prefix("repo-sha256:").is_some_and(|digest| {
        digest.len() == 64
            && digest
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    })
}

fn compare_administrative_readback(
    effect: &MutationEffect,
    expected_oracle: &LifecycleOracle,
    expected_wire: &PublicReadbackWireExpectation,
    result: &Value,
    prior_status: Option<&Value>,
    public_state: &Value,
) -> Result<(), (Value, Value, String)> {
    let structured = result.get("structuredContent").unwrap_or(&Value::Null);
    let workspace = public_state
        .pointer("/structuredContent/workspace")
        .unwrap_or(&Value::Null);
    let raw_workspace = match effect {
        MutationEffect::Create(_) => structured
            .get("actor_workspace")
            .filter(|actor| Some(*actor) == structured.get("target_workspace")),
        MutationEffect::Import(_) | MutationEffect::Purge(_) => structured.get("workspace"),
        MutationEffect::None | MutationEffect::Lifecycle(_) => None,
    };
    let observed_workspace = workspace.get("workspace_key").and_then(Value::as_str);
    let workspace_matches = raw_workspace
        .and_then(Value::as_str)
        .is_some_and(|raw| observed_workspace == Some(raw) && canonical_workspace_key(raw));
    let observed_lifecycle =
        parse_public_observation_in_workspace(expected_wire, result, prior_status, public_state);
    let observed_lifecycle = observed_lifecycle.value;
    let observed = json!({
        "registered": workspace.get("registered").cloned().unwrap_or(Value::Null),
        "cursor": workspace.get("cursor").cloned().unwrap_or(Value::Null),
        "workspace_key": if workspace_matches { json!("<raw-readback-canonical-workspace>") } else { workspace.get("workspace_key").cloned().unwrap_or(Value::Null) },
        "project_paths": workspace.get("project_paths").cloned().unwrap_or(Value::Null),
        "lifecycle_stage": observed_lifecycle["public_readback_stage"],
        "eligible_action": observed_lifecycle["eligible_action"],
        "assignment_workspace": observed_lifecycle.get("assignment_workspace").cloned().unwrap_or(Value::Null)
    });
    let expected = match effect {
        MutationEffect::Create(_)
        | MutationEffect::Import(_)
        | MutationEffect::Purge(PurgeEffect::Preview { .. })
        | MutationEffect::Purge(PurgeEffect::Execute { .. }) => json!({
            "registered": expected_oracle.registered(),
            "cursor": expected_oracle.allocation_cursor(),
            "workspace_key": "<raw-readback-canonical-workspace>",
            "project_paths": expected_oracle.project_paths().iter().map(|path| path.normalized()).collect::<Vec<_>>(),
            "lifecycle_stage": expected_wire.lifecycle_stage(),
            "eligible_action": expected_wire.action().map(|action| {
                let mut value = action.key().value();
                value["state"] = json!(action.state());
                value
            }),
            "assignment_workspace": expected_wire.action().and_then(PublicActionWireExpectation::assignment_workspace)
        }),
        MutationEffect::None | MutationEffect::Lifecycle(_) => {
            return Ok(());
        }
    };
    if expected == observed {
        Ok(())
    } else {
        Err((
            expected,
            observed,
            "raw administrative result did not close against exact public workspace/lifecycle readback"
                .to_owned(),
        ))
    }
}

fn request_path(branch: IntentBranch, arguments: &Value) -> Value {
    if !request_branch_has_raw_path(branch) {
        return Value::Null;
    }
    match branch {
        IntentBranch::CoordinatorPublishPreparePush
        | IntentBranch::CoordinatorPublishPrepareFsck
        | IntentBranch::CoordinatorPublishAttestationPush
        | IntentBranch::CoordinatorPublishAttestationFsck => arguments
            .pointer("/command/path")
            .cloned()
            .unwrap_or(Value::Null),
        _ => arguments.get("path").cloned().unwrap_or(Value::Null),
    }
}

const fn request_branch_has_raw_path(branch: IntentBranch) -> bool {
    matches!(
        branch,
        IntentBranch::CoordinatorStart
            | IntentBranch::CoordinatorSubmitBlocked
            | IntentBranch::CoordinatorSubmitReturned
            | IntentBranch::CoordinatorSubmitCompleted
            | IntentBranch::CoordinatorSubmitAccepted
            | IntentBranch::CoordinatorPublishPreparePush
            | IntentBranch::CoordinatorPublishPrepareFsck
            | IntentBranch::CoordinatorPublishAttestationPush
            | IntentBranch::CoordinatorPublishAttestationFsck
    )
}

fn expected_operation(branch: IntentBranch) -> Value {
    match branch {
        IntentBranch::CoordinatorStart => json!("coordinator_start"),
        IntentBranch::CoordinatorSubmitBlocked
        | IntentBranch::CoordinatorSubmitReturned
        | IntentBranch::CoordinatorSubmitCompleted
        | IntentBranch::CoordinatorSubmitAccepted => json!("coordinator_submit"),
        IntentBranch::CoordinatorPublishPreparePush
        | IntentBranch::CoordinatorPublishPrepareFsck => json!("publication_prepare"),
        IntentBranch::CoordinatorPublishAttestationPush
        | IntentBranch::CoordinatorPublishAttestationFsck => json!("authorized_publication"),
        _ => Value::Null,
    }
}

fn expected_submit_detail(branch: IntentBranch) -> Value {
    match branch {
        IntentBranch::CoordinatorSubmitBlocked => json!("Blocked"),
        IntentBranch::CoordinatorSubmitReturned => json!("Returned"),
        IntentBranch::CoordinatorSubmitCompleted => json!("Completed"),
        IntentBranch::CoordinatorSubmitAccepted => json!("Accepted"),
        _ => Value::Null,
    }
}

const fn public_result_label(result: PublicResult) -> &'static str {
    match result {
        PublicResult::LifecycleStarted => "lifecycle_started",
        PublicResult::ImportedReviewSeeded => "imported_review_seeded",
        PublicResult::AssignmentReserved => "assignment_reserved",
        PublicResult::AssignmentReturned => "assignment_returned",
        PublicResult::SubmissionAccepted => "submission_accepted",
        PublicResult::ReviewAccepted => "review_accepted",
        PublicResult::CorrectionRequested => "correction_requested",
        PublicResult::AssignmentsInvalidated => "assignments_invalidated",
        PublicResult::PublicationAttested => "publication_attested",
        PublicResult::Published => "published",
    }
}

fn raw_last_error(result: &Value) -> Value {
    result
        .pointer("/structuredContent/code")
        .cloned()
        .unwrap_or(Value::Null)
}

fn oracle_intent_call(tool: &str) -> bool {
    matches!(
        tool,
        "coordinator_create"
            | "coordinator_edit"
            | "coordinator_start"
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
            | "admin_correct"
            | "admin_import"
            | "admin_purge"
    )
}

fn oracle_observation_call(tool: &str) -> bool {
    matches!(
        tool,
        "admin_correct"
            | "coordinator_start"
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
            | "coordinator_status"
    )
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

fn invalidated_paths(result: &Value) -> Value {
    result
        .pointer("/structuredContent/invalidated_paths")
        .cloned()
        .unwrap_or_else(|| json!([]))
}

fn oracle_value(observation: &PublicObservation) -> Value {
    observation.diagnostic_value()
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
        &expected.public_wire_expectation(None, false),
        result,
        prior_status,
        raw_status,
    )
    .value
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conformance::lifecycle_oracle::FixtureMutation;

    #[test]
    fn p04_c03_t01_raw_observation_boundary_cannot_own_lifecycle_vocabulary() {
        let source = include_str!("scenario_observation.rs");
        let boundary = source
            .split_once("struct ParsedPublicObservation")
            .expect("typed raw observation boundary")
            .1
            .split_once("fn compare_stable_rejection")
            .expect("stable rejection boundary")
            .0;

        for required in [
            "RawPublicAction",
            "PublicReadbackWireExpectation",
            "PublicActionWireKey",
            "expected.role()",
            "expected.action()",
            "expected.stage()",
            "expected.path()",
            "expected.generation()",
        ] {
            assert!(
                boundary.contains(required),
                "raw observation boundary lost exact oracle-key comparison: {required}"
            );
        }
        for forbidden in [
            "ActionKind",
            "OracleStage",
            "Path::normalize",
            "PublicationAssignment",
            "ReservationState",
            "TaskReadiness",
            "WorkState",
            "normalize_",
            "raw_action_is_active",
            "unexpected_active_action",
            "\"pending\"",
            "\"checked_out\"",
            "\"completed\"",
            "\"returned\"",
            "\"eligible\"",
            "\"reserved\"",
        ] {
            assert!(
                !boundary.contains(forbidden),
                "raw observation boundary retained lifecycle interpretation: {forbidden}"
            );
        }
    }

    #[test]
    fn p04_c03_t01_public_readback_compares_exact_raw_assignment_state() {
        let expected = reserved_author();
        let expected_action = expected
            .eligible_action()
            .expect("reserved author assignment");
        let mut checked_out_action = action(
            "P01",
            expected_action.generation(),
            "coordinator",
            "author",
            "authored_planning",
            "checked_out",
        );
        checked_out_action["reservation"] = json!({"active": true});
        let checked_out = status("authored_planning", 5, json!([checked_out_action]));
        compare_public_observation(
            &expected,
            &json!({"isError": false}),
            Some(&checked_out),
            &checked_out,
        )
        .expect("the exact checked-out wire state matches the oracle expectation");

        let mut completed_action = action(
            "P01",
            expected_action.generation(),
            "coordinator",
            "author",
            "authored_planning",
            "completed",
        );
        completed_action["reservation"] = json!({"active": true});
        let completed = status("authored_planning", 5, json!([completed_action]));
        compare_public_observation(
            &expected,
            &json!({"isError": false}),
            Some(&checked_out),
            &completed,
        )
        .expect_err("a semantic-equivalent but raw-different assignment state must diverge");
    }

    #[test]
    fn p04_c03_t01_oracle_raw_key_fails_precisely_for_missing_ambiguous_and_extra_rows() {
        let expected = reserved_author();
        let expected_action = expected
            .eligible_action()
            .expect("reserved author assignment");
        let mut selected = action(
            "P01",
            expected_action.generation(),
            "coordinator",
            "author",
            "authored_planning",
            "checked_out",
        );
        selected["reservation"] = json!({"active": true});
        let wire = expected.public_wire_expectation(None, false);

        let missing = parse_public_observation(
            &wire,
            &json!({"isError": false}),
            None,
            &status("authored_planning", 5, json!([])),
        );
        assert!(
            missing
                .selection_issue
                .as_deref()
                .is_some_and(|issue| issue.contains("raw action key is missing")),
            "missing keyed row was not diagnosed exactly: {:?}",
            missing.selection_issue
        );

        let duplicate = parse_public_observation(
            &wire,
            &json!({"isError": false}),
            None,
            &status("authored_planning", 5, json!([selected.clone(), selected])),
        );
        assert!(
            duplicate
                .selection_issue
                .as_deref()
                .is_some_and(|issue| issue.contains("raw action key is ambiguous")),
            "duplicate keyed rows were not diagnosed exactly: {:?}",
            duplicate.selection_issue
        );

        let no_action = LifecycleOracle::initial().observation();
        let no_action_wire = no_action.public_wire_expectation(None, false);
        let extra = parse_public_observation(
            &no_action_wire,
            &json!({"isError": false}),
            None,
            &status(
                "not_started",
                0,
                json!([action(
                    "P01",
                    1,
                    "coordinator",
                    "author",
                    "authored_planning",
                    "pending"
                )]),
            ),
        );
        assert!(
            extra
                .selection_issue
                .as_deref()
                .is_some_and(|issue| issue.contains("action selection has extra rows")),
            "extra selectable row was not diagnosed exactly: {:?}",
            extra.selection_issue
        );
    }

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
                    "registered": true,
                    "cursor": cursor,
                    "workspace_key": "repo-sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                    "project_paths": ["P01"]
                },
                "scope": {"lifecycle_stage": stage, "actions": actions}
            }
        })
    }

    fn unscoped_status(cursor: Option<u64>, project_paths: Value) -> Value {
        json!({
            "structuredContent": {
                "workspace": {
                    "registered": cursor.is_some(),
                    "cursor": cursor,
                    "workspace_key": "repo-sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                    "project_paths": project_paths
                },
                "scope": null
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

    fn expected_selected_wire(observation: &PublicObservation) -> Value {
        let wire = observation.public_wire_expectation(None, false);
        let action = wire.action().expect("selected wire action");
        let mut value = action.key().value();
        value["state"] = json!(action.state());
        value
    }

    fn adapter_with_oracle(oracle: LifecycleOracle) -> LifecycleObservationAdapter {
        LifecycleObservationAdapter {
            oracle,
            receipts: BTreeSet::new(),
            prepared: None,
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

    fn return_planning_review_arguments() -> Value {
        json!({
            "correction": {
                "operation": "return_assignment",
                "path": "P01",
                "generation": 1,
                "context_digest": "sha256:fixture-context",
                "reason": "fixture return"
            }
        })
    }

    #[test]
    fn p04_c03_t01_observation_without_pre_execution_prepare_fails_closed() {
        let initial = LifecycleOracle::initial();
        let mut adapter = adapter_with_oracle(initial.clone());
        let mismatch = adapter
            .observe(
                "start-without-prepare",
                "coordinator_start",
                &json!({"path":"P01"}),
                &json!({
                    "isError": false,
                    "structuredContent": {
                        "path": "P01",
                        "operation": "coordinator_start",
                        "detail": "accepted"
                    }
                }),
                Some(&status(
                    "authored_planning",
                    0,
                    json!([action(
                        "P01",
                        1,
                        "coordinator",
                        "author",
                        "authored_planning",
                        "pending"
                    )]),
                )),
            )
            .expect_err("post-execution observation must not derive a missing expectation");

        assert!(mismatch.detail.contains("no pre-execution expectation"));
        assert_eq!(adapter.oracle, initial);
        assert!(adapter.prepared.is_none());
    }

    #[test]
    fn p04_c03_t01_admin_correct_requires_exact_post_state_readback_before_commit() {
        let before = reserved_planning_review();
        let arguments = return_planning_review_arguments();
        let result = json!({"isError": false, "structuredContent": {}});
        let planning_actions = |state| {
            let mut review = action("P01", 1, "reviewer", "review", "planning_review", state);
            review["reservation"] = match state {
                "checked_out" => json!({"active": true}),
                "returned" => json!({"active": false}),
                _ => Value::Null,
            };
            json!([
                action(
                    "P01",
                    1,
                    "coordinator",
                    "author",
                    "authored_planning",
                    "accepted"
                ),
                review
            ])
        };
        let checked_out = status("planning_review", 5, planning_actions("checked_out"));
        let returned = status("planning_review", 5, planning_actions("returned"));

        let mut missing = adapter_with_oracle(before.clone());
        missing.last_public_state = Some(checked_out.clone());
        missing
            .prepare("missing-correction-readback", "admin_correct", &arguments)
            .expect("correction expectation");
        missing
            .observe(
                "missing-correction-readback",
                "admin_correct",
                &arguments,
                &result,
                None,
            )
            .expect_err("admitted correction must retain its successor until readback");
        assert_eq!(missing.oracle, before);

        for (label, crossed) in [
            ("wrong-stage", status("authored_planning", 5, json!([]))),
            ("wrong-action", checked_out.clone()),
        ] {
            let mut adapter = adapter_with_oracle(before.clone());
            adapter.last_public_state = Some(checked_out.clone());
            adapter
                .observe_prepared_for_test(
                    label,
                    "admin_correct",
                    &arguments,
                    &result,
                    Some(&crossed),
                )
                .expect_err("divergent correction post-state must not commit");
            assert_eq!(adapter.oracle, before, "{label} committed a successor");
        }

        let mut closed = adapter_with_oracle(before.clone());
        closed.last_public_state = Some(checked_out);
        closed
            .observe_prepared_for_test(
                "closed-correction-readback",
                "admin_correct",
                &arguments,
                &result,
                Some(&returned),
            )
            .expect("exact returned correction readback closes");
        assert_ne!(closed.oracle, before);
        assert_eq!(
            closed.oracle.observation().reservation(),
            ReservationState::Returned
        );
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
                action("P01", 1, "reviewer", "review", "planning_review", "pending")
            ]),
        );
        let ordinary = composed_observation_for_mutation_test(
            &planning,
            &json!({"isError": false}),
            None,
            &raw,
        );
        let substituted_generation = composed_observation_for_mutation_test(
            &planning.clone().mutated(FixtureMutation::LifecycleRevision),
            &json!({"isError": false}),
            None,
            &raw,
        );
        assert!(ordinary.get("lifecycle_revision").is_none());
        assert_eq!(ordinary, substituted_generation);
        let mut changed_generation = raw.clone();
        changed_generation["structuredContent"]["scope"]["actions"][0]["state"] = json!("pending");
        let changed_generation = composed_observation_for_mutation_test(
            &planning,
            &json!({"isError": false}),
            None,
            &changed_generation,
        );
        assert_eq!(ordinary, changed_generation);

        let substituted = composed_observation_for_mutation_test(
            &planning.mutated(FixtureMutation::Action),
            &json!({"isError": false}),
            None,
            &raw,
        );
        assert_ne!(ordinary, substituted);
        assert_eq!(ordinary["eligible_action"]["action"], json!("review"));
        assert_eq!(
            ordinary["eligible_action"]["stage"],
            json!("planning_review")
        );
        assert_eq!(substituted["eligible_action"], Value::Null);
    }

    #[test]
    fn p04_c03_t02_raw_dependency_and_reservation_axes_reject_mutations() {
        let oracle = LifecycleOracle::fixtures_for_each_stage()
            .into_iter()
            .find(|candidate| {
                let observation = candidate.observation();
                observation.reservation() == ReservationState::Reserved
                    && observation.eligible_action().is_some_and(|action| {
                        action.path() == Path::TaskTwo
                            && matches!(action.kind(), ActionKind::Implement | ActionKind::Correct)
                    })
            })
            .expect("reserved task-two fixture");
        let expected = oracle.observation();
        let expected_action = expected.eligible_action().expect("task two action");
        let wire = expected.public_wire_expectation(None, false);
        let key = wire.action().expect("task two wire action").key();
        let mut ready = action(
            "P01/I01/S01/C01/T02",
            expected_action.generation(),
            key.role(),
            key.action(),
            key.stage(),
            "checked_out",
        );
        ready["dependencies"] = json!(["P01/I01/S01/C01/T01"]);
        ready["reservation"] = json!({"active": true, "worktree_root": "/tmp/worktree"});
        let raw = status("implementation", 5, json!([ready]));
        let parsed = composed_observation_for_mutation_test(
            &expected,
            &json!({"isError": false}),
            None,
            &raw,
        );
        assert_eq!(
            parsed["eligible_dependencies"],
            json!(["P01/I01/S01/C01/T01"])
        );
        assert_eq!(parsed["reservation"], json!(true));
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
        assert_eq!(parsed["invalidated_paths"], json!(["P01/I01/S01/C01/T02"]));
        assert_eq!(parsed["cursor_effect"], json!("advanced_once"));
        assert_eq!(parsed["last_error"], json!("coordination_rejected"));
    }

    #[test]
    fn p04_c03_t02_raw_stage_and_current_assignment_mutations_change_observation() {
        let oracle = LifecycleOracle::fixtures_for_each_stage()
            .into_iter()
            .find(|candidate| {
                candidate
                    .observation()
                    .eligible_action()
                    .is_some_and(|action| {
                        action.path() == Path::TaskTwo && action.kind() == ActionKind::TaskReview
                    })
            })
            .expect("task-two review fixture");
        let expected = oracle.observation();
        let current = expected.eligible_action().expect("task-two review");
        let base = status(
            expected.public_readback_stage(),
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
                    current.generation(),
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
        let mut compared_mutations = Vec::new();
        let mut stage = base.clone();
        stage["structuredContent"]["scope"]["lifecycle_stage"] = json!("complete");
        compared_mutations.push(("stage", stage));
        let mut task_one_implementation = base.clone();
        task_one_implementation["structuredContent"]["scope"]["actions"][2]["state"] =
            json!("pending");
        task_one_implementation["structuredContent"]["scope"]["actions"][3]["action"] =
            json!("unknown");
        assert_eq!(
            parsed,
            composed_observation_for_mutation_test(
                &expected,
                &json!({"isError": false}),
                None,
                &task_one_implementation,
            ),
            "historical implementation rows must not reconstruct oracle state"
        );
        let mut task_one_review = base.clone();
        task_one_review["structuredContent"]["scope"]["actions"][3]["state"] = json!("pending");
        assert_eq!(
            parsed,
            composed_observation_for_mutation_test(
                &expected,
                &json!({"isError": false}),
                None,
                &task_one_review,
            ),
            "historical review rows must not reconstruct oracle state"
        );
        let mut task_two_implementation = base.clone();
        task_two_implementation["structuredContent"]["scope"]["actions"][4]["state"] =
            json!("pending");
        assert_eq!(
            parsed,
            composed_observation_for_mutation_test(
                &expected,
                &json!({"isError": false}),
                None,
                &task_two_implementation,
            ),
            "historical task-two implementation must not select the current expectation"
        );
        let mut task_two_review = base.clone();
        task_two_review["structuredContent"]["scope"]["actions"][5]["state"] = json!("accepted");
        compared_mutations.push(("current_task_two_review", task_two_review));
        for (axis, mutated) in compared_mutations {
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
                "P01/I01",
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
        assert_eq!(
            eligible["public_readback_stage"],
            json!("initiative_sprawl_review")
        );
        assert_eq!(complete["public_readback_stage"], json!("complete"));
        assert!(eligible.get("lifecycle_revision").is_none());
        assert!(complete.get("lifecycle_revision").is_none());
        assert_ne!(eligible, complete);
    }

    #[test]
    fn p04_c03_t01_public_observation_adapter_consumes_every_post_holistic_assignment() {
        use crate::conformance::lifecycle_oracle::PublicationAssignment;

        let cases = [
            (
                PublicationAssignment::InitiativeSprawlReview,
                "P01/I01",
                "reviewer",
                "review",
                "initiative_sprawl_review",
            ),
            (
                PublicationAssignment::SemverClassification,
                "P01/I01",
                "coordinator",
                "verify",
                "semver_classification",
            ),
            (
                PublicationAssignment::GeneratedPlanningSnapshot,
                "P01",
                "coordinator",
                "generate",
                "generated_planning_snapshot",
            ),
            (
                PublicationAssignment::AuthorizedPublication,
                "P01",
                "coordinator",
                "publish",
                "authorized_publication",
            ),
        ];

        for (assignment, path, role, kind, stage) in cases {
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
                json!([action(path, 1, role, kind, stage, "pending")]),
            );
            let observed = composed_observation_for_mutation_test(
                &expected,
                &json!({"isError": false}),
                None,
                &raw,
            );

            assert_eq!(
                observed["eligible_action"],
                expected_selected_wire(&expected),
                "adapter filtered oracle-owned assignment {assignment:?}"
            );
        }
    }

    #[test]
    fn p04_c03_t01_observed_generation_cannot_rewrite_stale_request_generation() {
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
        let arguments = json!({"generation": 0, "outcome": "accepted"});
        assert_eq!(oracle_generation, 1);
        let mut adapter = adapter_with_oracle(oracle);
        adapter
            .prepare("stale-request", "coordinator_submit", &arguments)
            .expect("request is lowered before any observation");
        assert_eq!(
            adapter
                .prepared
                .as_ref()
                .expect("typed pending expectation")
                .arguments["generation"],
            json!(0),
            "pre-execution lowering must retain the submitted stale generation"
        );
        assert!(!include_str!("scenario_observation.rs").contains(concat!("selected_", "action")));
    }

    #[test]
    fn p04_c03_t01_shifted_selected_generation_is_not_masked() {
        let oracle = reserved_planning_review();
        let expected = oracle
            .observation()
            .eligible_action()
            .cloned()
            .expect("reserved planning review assignment");
        let observed = action(
            "P01",
            expected.generation() + 1,
            "reviewer",
            "review",
            "planning_review",
            "checked_out",
        );
        let adapter = adapter_with_oracle(oracle);

        adapter
            .assert_assignment_result(
                "shifted-selected-generation",
                &expected,
                &json!({"isError": false, "structuredContent": observed}),
                &adapter.oracle.observation(),
            )
            .expect_err("exact selected assignment generation must be compared");
    }

    #[test]
    fn p04_c03_t01_raw_next_and_public_readback_divergence_prevent_successor_commit() {
        let available = LifecycleOracle::initial()
            .transition(LifecycleAction::start_fresh())
            .expect_accepted("author assignment");
        let before = available.observation();
        let request = json!({"path":"P01"});
        let correct = action(
            "P01",
            1,
            "coordinator",
            "author",
            "authored_planning",
            "checked_out",
        );
        let correct_status = status("authored_planning", 1, json!([correct.clone()]));

        let mut raw_divergence = adapter_with_oracle(available.clone());
        raw_divergence
            .prepare("raw-divergence", "coordinator_next", &request)
            .expect("pre-execution expectation");
        let mut shifted_result = correct.clone();
        shifted_result["generation"] = json!(2);
        raw_divergence
            .observe(
                "raw-divergence",
                "coordinator_next",
                &request,
                &json!({"isError":false, "structuredContent":shifted_result}),
                Some(&correct_status),
            )
            .expect_err("raw coordinator_next divergence must fail");
        assert_eq!(raw_divergence.oracle.observation(), before);

        let mut readback_divergence = adapter_with_oracle(available.clone());
        readback_divergence
            .prepare("readback-divergence", "coordinator_next", &request)
            .expect("pre-execution expectation");
        let mut shifted_readback = correct_status.clone();
        shifted_readback["structuredContent"]["scope"]["actions"][0]["generation"] = json!(2);
        readback_divergence
            .observe(
                "readback-divergence",
                "coordinator_next",
                &request,
                &json!({"isError":false, "structuredContent":correct}),
                Some(&shifted_readback),
            )
            .expect_err("public readback divergence must fail");
        assert_eq!(readback_divergence.oracle.observation(), before);

        for substituted in Path::ALL.into_iter().filter(|path| *path != Path::Project) {
            let mut wrong_selected = correct.clone();
            wrong_selected["path"] = json!(substituted.normalized());
            let mut raw_path_divergence = adapter_with_oracle(available.clone());
            raw_path_divergence
                .prepare("raw-path-divergence", "coordinator_next", &request)
                .expect("pre-execution expectation");
            raw_path_divergence
                .observe(
                    "raw-path-divergence",
                    "coordinator_next",
                    &request,
                    &json!({"isError":false, "structuredContent":wrong_selected}),
                    Some(&correct_status),
                )
                .expect_err("raw selected path substitution must fail");
            assert_eq!(raw_path_divergence.oracle.observation(), before);

            let mut wrong_readback = correct_status.clone();
            wrong_readback["structuredContent"]["scope"]["actions"][0]["path"] =
                json!(substituted.normalized());
            let mut readback_path_divergence = adapter_with_oracle(available.clone());
            readback_path_divergence
                .prepare("readback-path-divergence", "coordinator_next", &request)
                .expect("pre-execution expectation");
            readback_path_divergence
                .observe(
                    "readback-path-divergence",
                    "coordinator_next",
                    &request,
                    &json!({"isError":false, "structuredContent":correct.clone()}),
                    Some(&wrong_readback),
                )
                .expect_err("public readback path substitution must fail");
            assert_eq!(readback_path_divergence.oracle.observation(), before);
        }
    }

    #[test]
    fn p04_c03_t01_create_changed_or_missing_cursor_is_oracle_divergence() {
        let request = json!({
            "parent": null,
            "title": "Fixture Project",
            "expected_workspace_cursor": 0,
            "authorization": null
        });
        let readback = status("not_started", 1, json!([]));
        let raw = json!({
            "isError": false,
            "structuredContent": {
                "kind": "project",
                "path": "P01",
                "workspace_cursor": 0,
                "actor_workspace": "repo-sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                "target_workspace": "repo-sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
            }
        });
        for (label, mutated) in [
            ("changed-create-cursor", raw.clone()),
            ("missing-create-cursor", {
                let mut missing = raw.clone();
                missing["structuredContent"]
                    .as_object_mut()
                    .expect("structured result")
                    .remove("workspace_cursor");
                missing
            }),
        ] {
            let mut adapter = adapter_with_oracle(LifecycleOracle::initial());
            adapter
                .observe_prepared_for_test(
                    label,
                    "coordinator_create",
                    &request,
                    &mutated,
                    Some(&readback),
                )
                .expect_err("create cursor is an independent oracle expectation");
        }
    }

    #[test]
    fn p04_c03_t01_import_missing_cursor_and_seed_cannot_commit() {
        let request = json!({
            "project_folder": "plans/P01-fixture",
            "expected_workspace_cursor": 0
        });
        let raw = json!({
            "isError": false,
            "structuredContent": {
                "workspace": "repo-sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                "project_path": "P01",
                "packet_digest": "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                "document_count": 1,
                "retired_allocation_count": 0
            }
        });
        let readback = unscoped_status(Some(1), json!(["P01"]));
        for (label, mutated) in [
            ("missing-import-cursor", raw.clone()),
            ("changed-import-cursor", {
                let mut changed = raw.clone();
                changed["structuredContent"]["workspace_cursor"] = json!(2);
                changed
            }),
        ] {
            let mut adapter = adapter_with_oracle(LifecycleOracle::initial());
            adapter
                .observe_prepared_for_test(
                    label,
                    "admin_import",
                    &request,
                    &mutated,
                    Some(&readback),
                )
                .expect_err("import cursor and imported-candidate state must close together");
        }
    }

    #[test]
    fn p04_c03_t01_import_raw_readback_and_start_close_planning_review_seed() {
        let request = json!({
            "project_folder": "plans/P01-fixture",
            "expected_workspace_cursor": 0
        });
        let raw = json!({
            "isError": false,
            "structuredContent": {
                "workspace": "repo-sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                "project_path": "P01",
                "packet_digest": "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                "workspace_cursor": 1,
                "document_count": 1,
                "retired_allocation_count": 0
            }
        });
        let readback = unscoped_status(Some(1), json!(["P01"]));
        let mut adapter = adapter_with_oracle(LifecycleOracle::initial());
        adapter
            .observe_prepared_for_test_with_scope(
                "import",
                "admin_import",
                &request,
                &raw,
                Some(&readback),
                false,
            )
            .expect("exact import raw/readback closes");
        assert!(adapter.oracle.is_imported_candidate());
        assert_eq!(adapter.oracle.observation().lifecycle_revision(), 0);
        assert_eq!(adapter.oracle.assignment_ledger_len(), 0);

        let start_request = json!({"path":"P01"});
        let review = action("P01", 1, "reviewer", "review", "planning_review", "pending");
        let started = status("planning_review", 1, json!([review]));
        adapter
            .observe_prepared_for_test(
                "start-imported",
                "coordinator_start",
                &start_request,
                &json!({
                    "isError":false,
                    "structuredContent": {
                        "path":"P01",
                        "operation":"coordinator_start",
                        "workspace_cursor":1,
                        "context_digest":null,
                        "detail":"Started"
                    }
                }),
                Some(&started),
            )
            .expect("actual start request seeds planning review");
        let observation = adapter.oracle.observation();
        assert_eq!(observation.stage(), OracleStage::PlanningReview);
        let seeded = observation.eligible_action().expect("planning reviewer");
        assert_eq!(seeded.role(), Role::Reviewer);
        assert_eq!(seeded.kind(), ActionKind::PlanningReview);
        assert_eq!(seeded.path(), Path::Project);

        for (label, raw_mutation, readback_mutation) in [
            (
                "wrong-import-path",
                Some(("project_path", json!("P02"))),
                None,
            ),
            (
                "raw-readback-workspace-mismatch",
                Some((
                    "workspace",
                    json!(
                        "repo-sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
                    ),
                )),
                None,
            ),
            (
                "wrong-imported-state",
                None,
                Some(("project_paths", json!(["P02"]))),
            ),
        ] {
            let mut wrong_raw = raw.clone();
            if let Some((field, value)) = raw_mutation {
                wrong_raw["structuredContent"][field] = value;
            }
            let mut wrong_readback = readback.clone();
            if let Some((field, value)) = readback_mutation {
                wrong_readback["structuredContent"]["workspace"][field] = value;
            }
            let mut rejected = adapter_with_oracle(LifecycleOracle::initial());
            rejected
                .observe_prepared_for_test(
                    label,
                    "admin_import",
                    &request,
                    &wrong_raw,
                    Some(&wrong_readback),
                )
                .expect_err("wrong import target/path/state cannot commit");
            assert_eq!(rejected.oracle, LifecycleOracle::initial());
        }
    }

    #[test]
    fn p04_c03_t01_imported_start_rejects_stage_revision_and_seed_action_mutations() {
        let import_request = json!({
            "project_folder": "plans/P01-fixture",
            "expected_workspace_cursor": 0
        });
        let import_raw = json!({
            "isError": false,
            "structuredContent": {
                "workspace": "repo-sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                "project_path": "P01",
                "packet_digest": "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                "workspace_cursor": 1,
                "document_count": 1,
                "retired_allocation_count": 0
            }
        });
        let import_readback = unscoped_status(Some(1), json!(["P01"]));
        let start_request = json!({"path":"P01"});
        let start_raw = json!({
            "isError": false,
            "structuredContent": {
                "path":"P01",
                "operation":"coordinator_start",
                "workspace_cursor":1,
                "context_digest":null,
                "detail":"accepted"
            }
        });
        let review = action("P01", 1, "reviewer", "review", "planning_review", "pending");
        let revision_noise = status(
            "planning_review",
            1,
            json!([
                action(
                    "P01",
                    1,
                    "coordinator",
                    "author",
                    "authored_planning",
                    "accepted"
                ),
                review.clone()
            ]),
        );
        let wrong_readbacks = [
            (
                "wrong-imported-stage",
                status(
                    "authored_planning",
                    1,
                    json!([action(
                        "P01",
                        1,
                        "coordinator",
                        "author",
                        "authored_planning",
                        "pending"
                    )]),
                ),
            ),
            (
                "wrong-imported-seed-action",
                status(
                    "planning_review",
                    1,
                    json!([action(
                        "P01",
                        1,
                        "worker",
                        "implement",
                        "planning_review",
                        "pending"
                    )]),
                ),
            ),
        ];

        for (label, wrong_readback) in wrong_readbacks {
            let mut adapter = adapter_with_oracle(LifecycleOracle::initial());
            adapter
                .observe_prepared_for_test_with_scope(
                    "import",
                    "admin_import",
                    &import_request,
                    &import_raw,
                    Some(&import_readback),
                    false,
                )
                .expect("import fixture");
            let imported = adapter.oracle.clone();
            adapter
                .observe_prepared_for_test(
                    label,
                    "coordinator_start",
                    &start_request,
                    &start_raw,
                    Some(&wrong_readback),
                )
                .expect_err("wrong imported planning-review seed must not commit");
            assert_eq!(adapter.oracle, imported, "{label} committed the start");
        }

        let mut revision_authority = adapter_with_oracle(LifecycleOracle::initial());
        revision_authority
            .observe_prepared_for_test_with_scope(
                "import",
                "admin_import",
                &import_request,
                &import_raw,
                Some(&import_readback),
                false,
            )
            .expect("import fixture");
        revision_authority
            .observe_prepared_for_test(
                "history-cannot-supply-revision",
                "coordinator_start",
                &start_request,
                &start_raw,
                Some(&revision_noise),
            )
            .expect("typed current readback closes without replaying history");
        assert_eq!(
            revision_authority.oracle.observation().lifecycle_revision(),
            1,
            "only the prepared oracle successor owns lifecycle revision"
        );
    }

    #[test]
    fn p04_c03_t01_purge_preview_rejects_cursor_and_lifecycle_residual_mutations() {
        let import = lower_mcp_intent(
            "admin_import",
            &json!({
                "project_folder": "plans/P01-fixture",
                "expected_workspace_cursor": 0
            }),
            &LifecycleOracle::initial(),
        )
        .expect_action("fixture import");
        let imported = LifecycleOracle::initial()
            .apply_mutation_effect(import.mutation_effect().expect("import effect"))
            .expect("imported oracle");
        let planning = imported
            .transition(LifecycleAction::start_imported_candidate())
            .expect_accepted("planning review seed");
        let review = planning
            .observation()
            .eligible_action()
            .cloned()
            .expect("planning review");
        let reserved = planning
            .transition(LifecycleAction::reserve(review))
            .expect_accepted("reserved planning review");
        let request = json!({"path":"P01"});
        let raw = json!({
            "isError": false,
            "structuredContent": {
                "workspace": "repo-sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                "incarnation": "fixture",
                "cursor": 1,
                "project_paths": ["P01"],
                "confirmation": "purge:repo-sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa#fixture@1",
                "purged": false
            }
        });
        let correct_action = action(
            "P01",
            1,
            "reviewer",
            "review",
            "planning_review",
            "checked_out",
        );
        let correct = status("planning_review", 1, json!([correct_action.clone()]));
        let mut wrong_cursor = correct.clone();
        wrong_cursor["structuredContent"]["workspace"]["cursor"] = json!(2);
        let mut residual_after_execute = correct.clone();
        residual_after_execute["structuredContent"]["workspace"]["registered"] = json!(false);
        residual_after_execute["structuredContent"]["workspace"]["project_paths"] = json!([]);
        let wrong_revision = status(
            "planning_review",
            1,
            json!([
                action(
                    "P01",
                    1,
                    "coordinator",
                    "author",
                    "authored_planning",
                    "accepted"
                ),
                correct_action
            ]),
        );

        for (label, readback) in [
            ("preview-cursor", wrong_cursor),
            ("preview-residual", residual_after_execute),
            ("preview-action", status("planning_review", 1, json!([]))),
        ] {
            let mut adapter = adapter_with_oracle(reserved.clone());
            adapter.last_public_state = Some(correct.clone());
            adapter
                .observe_prepared_for_test(label, "admin_purge", &request, &raw, Some(&readback))
                .expect_err("purge preview mutation must not commit");
            assert_eq!(adapter.oracle, reserved, "{label} changed the oracle");
        }

        let mut revision_authority = adapter_with_oracle(reserved.clone());
        revision_authority.last_public_state = Some(correct);
        revision_authority
            .observe_prepared_for_test(
                "preview-history-cannot-supply-revision",
                "admin_purge",
                &request,
                &raw,
                Some(&wrong_revision),
            )
            .expect("purge preview compares typed current fields without replaying history");
        assert_eq!(revision_authority.oracle, reserved);
    }

    #[test]
    fn p04_c03_t01_purge_retained_workspace_is_oracle_divergence() {
        let create = lower_mcp_intent(
            "coordinator_create",
            &json!({
                "parent": null,
                "title": "Fixture Project",
                "expected_workspace_cursor": 0,
                "authorization": null
            }),
            &LifecycleOracle::initial(),
        )
        .expect_action("fixture create effect");
        let oracle = LifecycleOracle::initial()
            .apply_mutation_effect(create.mutation_effect().expect("typed create effect"))
            .expect("fixture create successor");
        let request = json!({
            "path": "P01",
            "confirmation": "purge:repo-sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa#fixture@1"
        });
        let raw = json!({
            "isError": false,
            "structuredContent": {
                "workspace": "repo-sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                "incarnation": "fixture",
                "cursor": 1,
                "project_paths": ["P01"],
                "confirmation": request["confirmation"],
                "purged": true
            }
        });
        let retained = status("not_started", 1, json!([]));
        let mut adapter = adapter_with_oracle(oracle);

        adapter
            .observe_prepared_for_test(
                "partial-purge",
                "admin_purge",
                &request,
                &raw,
                Some(&retained),
            )
            .expect_err("confirmed purge must remove workspace, cursor, and lifecycle state");
    }

    #[test]
    fn p04_c03_t01_purge_execute_closes_against_unregistered_public_readback() {
        let create = lower_mcp_intent(
            "coordinator_create",
            &json!({
                "parent": null,
                "title": "Fixture Project",
                "expected_workspace_cursor": 0,
                "authorization": null
            }),
            &LifecycleOracle::initial(),
        )
        .expect_action("fixture create effect");
        let oracle = LifecycleOracle::initial()
            .apply_mutation_effect(create.mutation_effect().expect("typed create effect"))
            .expect("fixture create successor");
        let request = json!({
            "path": "P01",
            "confirmation": "purge:repo-sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa#fixture@1"
        });
        let raw = json!({
            "isError": false,
            "structuredContent": {
                "workspace": "repo-sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                "incarnation": "fixture",
                "cursor": 1,
                "project_paths": ["P01"],
                "confirmation": request["confirmation"],
                "purged": true
            }
        });
        let removed = unscoped_status(None, json!([]));
        let mut adapter = adapter_with_oracle(oracle);

        adapter
            .observe_prepared_for_test_with_scope(
                "purge",
                "admin_purge",
                &request,
                &raw,
                Some(&removed),
                false,
            )
            .expect("confirmed purge closes only after exact unregistered readback");
        assert_eq!(adapter.oracle, LifecycleOracle::initial());
    }

    #[test]
    fn p04_c03_t01_create_expectation_cannot_cross_the_next_mutation() {
        let create = json!({
            "parent": null,
            "title": "Fixture Project",
            "expected_workspace_cursor": 0,
            "authorization": null
        });
        let raw = json!({
            "isError": false,
            "structuredContent": {
                "kind": "project",
                "path": "P01",
                "workspace_cursor": 1,
                "actor_workspace": "repo-sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                "target_workspace": "repo-sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
            }
        });
        let mut adapter = adapter_with_oracle(LifecycleOracle::initial());

        adapter
            .observe_prepared_for_test(
                "create-without-readback",
                "coordinator_create",
                &create,
                &raw,
                None,
            )
            .expect_err("create successor requires explicit public readback");
        adapter
            .prepare(
                "next-mutation",
                "admin_import",
                &json!({
                    "project_folder": "plans/P01-fixture",
                    "expected_workspace_cursor": 1
                }),
            )
            .expect_err("the unclosed create expectation must block the next mutation");
    }

    #[test]
    fn p04_c03_t01_request_seam_routes_all_34_branches_across_every_pre_state() {
        let inventory = crate::conformance::lifecycle_oracle::intent_branch_inventory();
        let states = LifecycleOracle::fixtures_for_each_stage();
        let mut routed = 0;

        for entry in &inventory {
            assert!(
                oracle_intent_call(entry.tool()),
                "request seam bypasses {:?}",
                entry.branch()
            );
            for state in &states {
                let mut adapter = adapter_with_oracle(state.clone());
                adapter
                    .prepare("inventory-cell", entry.tool(), entry.normalized_arguments())
                    .expect("every inventory cell enters the pre-execution seam");
                let prepared = adapter.prepared.as_ref().expect("typed intent expectation");
                assert_eq!(prepared.arguments, *entry.normalized_arguments());
                let lowering = prepared.lowered.as_ref().expect("closed inventory tool");
                let branch = match lowering {
                    IntentLowering::Action(action) => action.branch(),
                    IntentLowering::Rejected(rejection) => {
                        rejection.branch().expect("parsed branch is retained")
                    }
                };
                assert_eq!(branch, entry.branch());
                routed += 1;
            }
        }

        let correction_branches = inventory
            .iter()
            .filter(|entry| {
                matches!(
                    entry.branch(),
                    IntentBranch::AdminCorrectReturnAssignment
                        | IntentBranch::AdminCorrectReopenAccepted
                        | IntentBranch::AdminCorrectResolveFinding
                        | IntentBranch::AdminCorrectReleaseReservation
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(correction_branches.len(), 4);
        assert!(
            correction_branches
                .iter()
                .all(|entry| oracle_observation_call(entry.tool())),
            "every admitted administrative correction branch requires observation closure"
        );
        assert_eq!(routed, 34 * states.len());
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
        assert!(
            LifecycleObservationAdapter::for_scenario(
                validated.document(),
                std::path::Path::new("fixture-workspace/renamed"),
                None,
            )
            .is_some()
        );
        let unrelated = crate::conformance::scenario_loader::load_scenario_file(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/conformance/scenario_cases/schema-v1/runner-controls.json"),
        )
        .expect("unrelated scenario");
        assert!(
            LifecycleObservationAdapter::for_scenario(
                unrelated.document(),
                std::path::Path::new("fixture-workspace/unrelated"),
                None,
            )
            .is_none(),
            "unrelated fixtures must not acquire lifecycle semantics"
        );

        let mut administrative: Value = serde_json::from_str(include_str!(
            "scenario_cases/schema-v1/admin-import-contract.json"
        ))
        .expect("administrative lifecycle scenario");
        administrative["id"] = json!("renamed-administrative-fixture");
        let administrative = serde_json::to_vec(&administrative).expect("administrative JSON");
        let administrative =
            crate::conformance::scenario_loader::parse_scenario_bytes(fixture, &administrative)
                .expect("renamed administrative scenario");
        assert!(
            LifecycleObservationAdapter::for_scenario(
                administrative.document(),
                std::path::Path::new("fixture-workspace/administrative"),
                administrative.import_authority("main").cloned(),
            )
            .is_some(),
            "administrative stdio/readback capabilities must activate the oracle"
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
                .observe_prepared_for_test(step_id, "coordinator_prompt", &arguments, &result, None)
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
    fn p04_c03_t01_raw_selection_key_distinguishes_every_target_path() {
        let paths = [
            "P01",
            "P01/I01",
            "P01/I01/S01",
            "P01/I01/S01/C01",
            "P01/I01/S01/C01/T01",
            "P01/I01/S01/C01/T02",
        ];
        let raw_keys = paths.map(|path| {
            RawPublicAction::parse(&action(
                path,
                1,
                "coordinator",
                "author",
                "authored_planning",
                "checked_out",
            ))
            .key_value()
        });

        for left in 0..paths.len() {
            for right in (left + 1)..paths.len() {
                assert_ne!(
                    raw_keys[left], raw_keys[right],
                    "selected assignment paths {} and {} aliased",
                    paths[left], paths[right]
                );
            }
        }
    }

    #[test]
    fn p04_c03_t01_selected_and_readback_paths_reject_every_target_substitution() {
        let targets = [
            Path::Project,
            Path::Initiative,
            Path::Cycle,
            Path::TaskOne,
            Path::TaskTwo,
        ];

        for target in targets {
            let oracle = LifecycleOracle::fixtures_for_each_stage()
                .into_iter()
                .find(|candidate| {
                    let observation = candidate.observation();
                    observation.reservation() == ReservationState::Available
                        && observation
                            .eligible_action()
                            .is_some_and(|action| action.path() == target)
                })
                .unwrap_or_else(|| panic!("available fixture assignment for {target:?}"));
            let expected = oracle
                .observation()
                .eligible_action()
                .cloned()
                .expect("available assignment");
            let (role, kind, stage) = match expected.publication_assignment() {
                Some(PublicationAssignment::InitiativeSprawlReview) => {
                    ("reviewer", "review", "initiative_sprawl_review")
                }
                Some(PublicationAssignment::SemverClassification) => {
                    ("coordinator", "verify", "semver_classification")
                }
                Some(PublicationAssignment::GeneratedPlanningSnapshot) => {
                    ("coordinator", "generate", "generated_planning_snapshot")
                }
                Some(PublicationAssignment::AuthorizedPublication) => {
                    ("coordinator", "publish", "authorized_publication")
                }
                None => match expected.kind() {
                    ActionKind::Author => ("coordinator", "author", "authored_planning"),
                    ActionKind::PlanningReview => ("reviewer", "review", "planning_review"),
                    ActionKind::Implement => ("worker", "implement", "implementation"),
                    ActionKind::TaskReview => ("reviewer", "review", "task_review"),
                    ActionKind::Correct => ("worker", "correct", "implementation"),
                    ActionKind::HolisticReview => ("reviewer", "review", "holistic_cycle_review"),
                },
            };
            let adapter = adapter_with_oracle(oracle);
            let prior = adapter.oracle.observation();

            for substituted in Path::ALL {
                if substituted == target {
                    continue;
                }
                let raw = action(
                    substituted.normalized(),
                    expected.generation(),
                    role,
                    kind,
                    stage,
                    "pending",
                );
                adapter
                    .assert_assignment_result(
                        "path-substitution",
                        &expected,
                        &json!({"isError": false, "structuredContent": raw.clone()}),
                        &prior,
                    )
                    .expect_err("selected assignment path substitution must fail");

                let readback = status(stage, 1, json!([raw]));
                let wire = prior.public_wire_expectation(None, false);
                let observed =
                    parse_public_observation(&wire, &json!({"isError": false}), None, &readback);
                assert!(
                    observed.selection_issue.is_some(),
                    "readback substituted {substituted:?} for {target:?}"
                );
            }
        }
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

    #[test]
    fn p04_c03_t02_public_readback_is_compared_by_the_prepared_action_key() {
        let expected = reserved_author();
        let expected_action = expected
            .eligible_action()
            .expect("reserved author assignment");
        let raw = status(
            "authored_planning",
            5,
            json!([
                action(
                    "P01",
                    expected_action.generation(),
                    "coordinator",
                    "author",
                    "authored_planning",
                    "completed"
                ),
                action(
                    "P01/I01/S01/C01/T01",
                    expected_action.generation(),
                    "coordinator",
                    "author",
                    "authored_planning",
                    "checked_out"
                )
            ]),
        );

        let observed = composed_observation_for_mutation_test(
            &expected,
            &json!({"isError": false}),
            None,
            &raw,
        );

        assert_eq!(
            observed["eligible_action"],
            json!({
                "role": "coordinator",
                "action": "author",
                "stage": "authored_planning",
                "path": "P01",
                "generation": expected_action.generation(),
                "state": "completed"
            }),
            "the prepared key must select its exact raw row without replaying lifecycle state"
        );
    }

    #[test]
    fn p04_c03_t02_implementation_completion_commits_only_after_its_readback_closes() {
        let started = LifecycleOracle::initial()
            .transition(LifecycleAction::start_fresh())
            .expect_accepted("author assignment");
        let author = started
            .observation()
            .eligible_action()
            .cloned()
            .expect("author");
        let planning_review = started
            .transition(LifecycleAction::reserve(author.clone()))
            .expect_accepted("reserve author")
            .transition(LifecycleAction::complete(author))
            .expect_accepted("complete author");
        let review = planning_review
            .observation()
            .eligible_action()
            .cloned()
            .expect("planning review");
        let implementation = planning_review
            .transition(LifecycleAction::reserve(review.clone()))
            .expect_accepted("reserve planning review")
            .transition(LifecycleAction::accept_review(review))
            .expect_accepted("accept planning review");
        let implementation_action = implementation
            .observation()
            .eligible_action()
            .cloned()
            .expect("implementation");
        let implementation = implementation
            .transition(LifecycleAction::reserve(implementation_action))
            .expect_accepted("reserve implementation");
        let completed = implementation
            .observation()
            .eligible_action()
            .cloned()
            .expect("implementation assignment");
        let arguments = json!({
            "path": completed.path().normalized(),
            "generation": completed.generation(),
            "context_digest": "sha256:fixture-context",
            "outcome": "completed"
        });
        let mut completed_implementation = action(
            completed.path().normalized(),
            completed.generation(),
            "worker",
            "implement",
            "implementation",
            "completed",
        );
        completed_implementation["reservation"] = json!({"active": false});
        let mut raw_actions = vec![
            action(
                "P01",
                1,
                "coordinator",
                "author",
                "authored_planning",
                "accepted",
            ),
            action(
                "P01",
                1,
                "reviewer",
                "review",
                "planning_review",
                "accepted",
            ),
            completed_implementation,
        ];
        raw_actions.push(action(
            completed.path().normalized(),
            1,
            "reviewer",
            "review",
            "task_review",
            "pending",
        ));
        let public_readback = status("implementation", 5, Value::Array(raw_actions));
        let mut adapter = adapter_with_oracle(implementation);
        adapter.last_public_state = Some(status("implementation", 5, json!([])));

        adapter
            .prepare("complete-implementation", "coordinator_submit", &arguments)
            .expect("request-derived completion expectation");
        adapter
            .observe(
                "complete-implementation",
                "coordinator_submit",
                &arguments,
                &json!({
                    "isError": false,
                    "structuredContent": {
                        "path": completed.path().normalized(),
                        "operation": "coordinator_submit",
                        "detail": "Completed"
                    }
                }),
                Some(&public_readback),
            )
            .expect("completion response and explicit readback close together");

        assert_eq!(
            adapter.oracle.observation().stage(),
            OracleStage::TaskReview,
            "the compared completion successor remained deferred across the next mutation"
        );
        adapter
            .ensure_closed()
            .expect("a typed readback expectation remained open after its public readback");
    }

    #[test]
    fn p04_c03_t02_assignment_workspace_corruption_changes_public_observation() {
        let mut selected = action(
            "P01",
            1,
            "coordinator",
            "author",
            "authored_planning",
            "checked_out",
        );
        selected["assignment"] = json!({
            "repository": {
                "repository_root": "/fixture/repository-one",
                "worktree_root": "/fixture/repository-one"
            }
        });
        let ordinary = status("authored_planning", 5, json!([selected.clone()]));
        selected["assignment"]["repository"]["repository_root"] = json!("/fixture/repository-two");
        let corrupted = status("authored_planning", 5, json!([selected]));
        let expected =
            reserved_author().public_wire_expectation(Some("/fixture/repository-one"), false);

        let ordinary = parse_public_observation_in_workspace(
            &expected,
            &json!({"isError": false}),
            None,
            &ordinary,
        )
        .value;
        let corrupted = parse_public_observation_in_workspace(
            &expected,
            &json!({"isError": false}),
            None,
            &corrupted,
        )
        .value;

        assert_ne!(
            ordinary, corrupted,
            "assignment workspace corruption was normalized out of public readback"
        );
    }
}
