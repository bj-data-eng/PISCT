use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use super::scenario_normalization::normalize_public_value;

use super::lifecycle_oracle::{
    FixtureRequestAuthority, ImportFixtureAuthority, IntentLowering,
    LifecycleAction as OracleLifecycleAction, LifecycleOracle, LifecycleRequestExpectation,
    LifecycleRequestOutcome, PublicActionWireExpectation, PublicActionWireKey, PublicObservation,
    PublicReadbackWireExpectation, PublicationAssignment, RawPromptWireShape,
    RawSuccessWireExpectation, RawSuccessWireKind, ReadbackRequirement, ReadbackSource,
    StableRejectionWireExpectation, lower_mcp_intent,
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
    assignment_keys: BTreeMap<(String, String, String, u64), String>,
    generated_workspace_aliases: BTreeMap<String, String>,
    bind_generated_preexecution_facts: bool,
    prepared: Option<PreparedLifecycleIntent>,
    last_public_state: Option<Value>,
}

#[derive(Debug, Clone)]
struct PreparedLifecycleIntent {
    step: String,
    tool: String,
    arguments: Value,
    expectation: LifecycleRequestExpectation,
    selected: Option<Value>,
    assignment_workspace: Option<String>,
}

#[derive(Debug, Clone)]
pub(super) struct PreparedLifecycleReceiptIntent {
    step: String,
    tool: String,
    arguments: Value,
    oracle_revision_before: u64,
    oracle_public_pre_state: Value,
}

impl PreparedLifecycleReceiptIntent {
    pub(super) fn step(&self) -> &str {
        &self.step
    }

    pub(super) fn tool(&self) -> &str {
        &self.tool
    }

    pub(super) fn arguments(&self) -> &Value {
        &self.arguments
    }

    pub(super) const fn oracle_revision_before(&self) -> u64 {
        self.oracle_revision_before
    }

    pub(super) fn oracle_public_pre_state(&self) -> &Value {
        &self.oracle_public_pre_state
    }
}

#[derive(Debug, Clone)]
pub(super) struct ClosedLifecycleObservation {
    transition: Value,
    closed_assignment_ledger: Value,
    raw_result_compared: bool,
    pending_expectation_closed: bool,
}

impl ClosedLifecycleObservation {
    pub(super) fn transition(&self) -> &Value {
        &self.transition
    }

    pub(super) fn closed_assignment_ledger(&self) -> &Value {
        &self.closed_assignment_ledger
    }

    pub(super) const fn raw_result_compared(&self) -> bool {
        self.raw_result_compared
    }

    pub(super) const fn pending_expectation_closed(&self) -> bool {
        self.pending_expectation_closed
    }

    pub(super) fn bind_explicit_readback(&mut self, readback: &Value) {
        self.transition["normalized_public_after"] = normalize_public_value(readback);
    }
}

impl LifecycleObservationAdapter {
    pub(crate) fn for_fixture(
        fixture_workspace: impl Into<String>,
        import_authority: Option<ImportFixtureAuthority>,
    ) -> Self {
        Self {
            oracle: LifecycleOracle::initial_for_fixture_authority(
                fixture_workspace,
                import_authority,
            ),
            receipts: BTreeSet::new(),
            assignment_keys: BTreeMap::new(),
            generated_workspace_aliases: BTreeMap::new(),
            bind_generated_preexecution_facts: false,
            prepared: None,
            last_public_state: None,
        }
    }

    pub(crate) fn for_generated_receipt_case(
        oracle: LifecycleOracle,
        last_public_state: Value,
    ) -> Self {
        Self {
            oracle,
            receipts: BTreeSet::new(),
            assignment_keys: BTreeMap::new(),
            generated_workspace_aliases: BTreeMap::new(),
            bind_generated_preexecution_facts: true,
            prepared: None,
            last_public_state: Some(last_public_state),
        }
    }

    pub(crate) fn seed_generated_assignment_key(
        &mut self,
        workspace: String,
        path: String,
        action: String,
        generation: u64,
        context_digest: String,
    ) {
        self.assignment_keys
            .insert((workspace, path, action, generation), context_digest);
    }

    pub(crate) fn seed_generated_workspace_alias(
        &mut self,
        assignment_workspace: String,
        public_workspace: String,
    ) {
        self.generated_workspace_aliases
            .insert(assignment_workspace, public_workspace);
    }

    pub(crate) fn public_state_for_prepared_request<'a>(
        &self,
        result: &'a Value,
        captured: Option<&'a Value>,
    ) -> Option<&'a Value> {
        let outcome = self.prepared.as_ref()?.expectation.outcome();
        let source = match outcome {
            LifecycleRequestOutcome::Untracked => return None,
            LifecycleRequestOutcome::Rejected {
                readback_source, ..
            }
            | LifecycleRequestOutcome::Accepted {
                readback_source, ..
            } => *readback_source,
        };
        match source {
            ReadbackSource::None => None,
            ReadbackSource::Result => Some(result),
            ReadbackSource::Captured => captured,
            ReadbackSource::OptionalCapturedScope | ReadbackSource::OptionalCapturedWorkspace => {
                captured.filter(|candidate| source.recognizes_optional_candidate(candidate))
            }
        }
    }

    pub(crate) fn prepare_in_workspace(
        &mut self,
        step: &str,
        tool: &str,
        arguments: &Value,
        authority: FixtureRequestAuthority<'_>,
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
        let normalized_arguments = arguments.clone();
        let selected = observed_lifecycle_selection(&lower_mcp_intent(
            tool,
            &normalized_arguments,
            &self.oracle,
        ));
        let mut expectation = self
            .oracle
            .prepare_request(tool, &normalized_arguments, authority);
        if self.bind_generated_preexecution_facts {
            expectation.bind_generated_preexecution_facts(
                &normalized_arguments,
                self.last_public_state.as_ref(),
            );
        }
        self.prepared = Some(PreparedLifecycleIntent {
            step: step.to_owned(),
            tool: tool.to_owned(),
            arguments: normalized_arguments,
            expectation,
            selected,
            assignment_workspace: match authority {
                FixtureRequestAuthority::CanonicalWorkspace(workspace)
                | FixtureRequestAuthority::GeneratedWrongAssignmentKey(workspace)
                | FixtureRequestAuthority::GeneratedStaleGeneration(workspace)
                | FixtureRequestAuthority::GeneratedWrongWorkspace(workspace) => {
                    Some(workspace.to_owned())
                }
                FixtureRequestAuthority::Unavailable => None,
            },
        });
        Ok(())
    }

    pub(super) fn prepared_receipt_intent(
        &self,
        step: &str,
        tool: &str,
        arguments: &Value,
    ) -> Option<PreparedLifecycleReceiptIntent> {
        let prepared = self.prepared.as_ref()?;
        if prepared.step != step || prepared.tool != tool || prepared.arguments != *arguments {
            return None;
        }
        let before = prepared.expectation.before().observation();
        Some(PreparedLifecycleReceiptIntent {
            step: prepared.step.clone(),
            tool: prepared.tool.clone(),
            arguments: normalize_public_value(&prepared.arguments),
            oracle_revision_before: before.lifecycle_revision(),
            oracle_public_pre_state: self
                .last_public_state
                .as_ref()
                .map(normalize_public_value)
                .unwrap_or(Value::Null),
        })
    }

    pub(crate) fn observe_prepared(
        &mut self,
        step: &str,
        tool: &str,
        arguments: &Value,
        result: &Value,
        public_state: Option<&Value>,
    ) -> Result<ClosedLifecycleObservation, OracleMismatch> {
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
                prior: oracle_value(&prepared.expectation.before().observation()),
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
        let prior = prepared.expectation.before().observation();
        let normalized_public_before = self
            .last_public_state
            .as_ref()
            .map(normalize_public_value)
            .unwrap_or(Value::Null);
        let successful = result.get("isError").and_then(Value::as_bool) != Some(true);
        let outcome = match prepared.expectation.outcome() {
            LifecycleRequestOutcome::Untracked => "untracked",
            LifecycleRequestOutcome::Rejected { .. } => "rejected",
            LifecycleRequestOutcome::Accepted { .. } => "accepted",
        };
        match prepared.expectation.outcome() {
            LifecycleRequestOutcome::Untracked => {
                if let Some(public_state) = public_state {
                    self.last_public_state = Some(public_state.clone());
                }
            }
            LifecycleRequestOutcome::Rejected {
                expectation,
                readback,
                readback_source: _,
                receipts,
            } => {
                if successful {
                    return Err(OracleMismatch {
                        prior: oracle_value(&prior),
                        expected: expectation.expected().clone(),
                        observed: result.clone(),
                        detail: format!(
                            "production accepted an oracle-rejected normalized request at {step}"
                        ),
                    });
                }
                compare_stable_rejection(expectation, result).map_err(
                    |(expected, observed, detail)| OracleMismatch {
                        prior: oracle_value(&prior),
                        expected,
                        observed,
                        detail: format!("oracle divergence at {step}: {detail}"),
                    },
                )?;
                if let Some(public_state) = public_state {
                    compare_public_wire_observation(
                        readback,
                        result,
                        self.last_public_state.as_ref(),
                        public_state,
                    )
                    .map_err(|(expected, observed, detail)| {
                        OracleMismatch {
                            prior: oracle_value(&prior),
                            expected,
                            observed,
                            detail: format!("oracle divergence at {step}: {detail}"),
                        }
                    })?;
                    self.last_public_state = Some(public_state.clone());
                }
                self.receipts
                    .extend(receipts.iter().map(|receipt| (*receipt).to_owned()));
            }
            LifecycleRequestOutcome::Accepted {
                raw_success,
                successor,
                readback,
                readback_requirement,
                readback_source: _,
                receipts,
            } => {
                if !successful {
                    return Err(OracleMismatch {
                        prior: oracle_value(&prior),
                        expected: raw_success.as_ref().map_or_else(
                            || json!({"is_error":false}),
                            |wire| wire.expected().clone(),
                        ),
                        observed: normalized_stable_error(result),
                        detail: format!(
                            "production rejected an oracle-admitted normalized request at {step}"
                        ),
                    });
                }
                if raw_success
                    .as_ref()
                    .is_some_and(RawSuccessWireExpectation::selects_assignment)
                {
                    let action = readback.action().ok_or_else(|| OracleMismatch {
                        prior: oracle_value(&prior),
                        expected: readback.value(),
                        observed: Value::Null,
                        detail: format!("oracle has no raw assignment selection key at {step}"),
                    })?;
                    self.assert_assignment_result_in_workspace(step, action, result, &prior)?;
                }
                if let Some(raw_success) = raw_success {
                    compare_raw_success(raw_success, result).map_err(
                        |(expected, observed, detail)| OracleMismatch {
                            prior: oracle_value(&prior),
                            expected,
                            observed,
                            detail: format!("raw success divergence at {step}: {detail}"),
                        },
                    )?;
                }
                match (readback_requirement, public_state) {
                    (ReadbackRequirement::None, _) => {}
                    (
                        ReadbackRequirement::Exact | ReadbackRequirement::Administrative,
                        Some(state),
                    ) => {
                        compare_public_wire_observation(
                            readback,
                            result,
                            self.last_public_state.as_ref(),
                            state,
                        )
                        .map_err(|(expected, observed, detail)| {
                            OracleMismatch {
                                prior: oracle_value(&prior),
                                expected,
                                observed,
                                detail: format!("oracle divergence at {step}: {detail}"),
                            }
                        })?;
                    }
                    (ReadbackRequirement::Exact, None) => {
                        return Err(OracleMismatch {
                            prior: oracle_value(&prior),
                            expected: json!({"public_readback":"required before successor commit"}),
                            observed: Value::Null,
                            detail: format!(
                                "lifecycle expectation at {step} has no public readback"
                            ),
                        });
                    }
                    (ReadbackRequirement::Administrative, None) => {
                        return Err(OracleMismatch {
                            prior: oracle_value(&prior),
                            expected: json!({"public_readback":"required before administrative successor commit"}),
                            observed: Value::Null,
                            detail: format!(
                                "administrative expectation at {step} has no explicit public readback"
                            ),
                        });
                    }
                }
                self.oracle = successor.clone();
                if let Some(public_state) = public_state {
                    self.last_public_state = Some(public_state.clone());
                }
                self.receipts
                    .extend(receipts.iter().map(|receipt| (*receipt).to_owned()));
            }
        }
        self.prepared = None;
        let successor = self.oracle.observation();
        if successful
            && let (Some(workspace), Some(path), Some(generation), Some(context_digest)) = (
                prepared.assignment_workspace.as_ref(),
                result
                    .pointer("/structuredContent/path")
                    .and_then(Value::as_str),
                result
                    .pointer("/structuredContent/generation")
                    .and_then(Value::as_u64),
                result
                    .pointer("/structuredContent/context_digest")
                    .and_then(Value::as_str),
            )
            && let Some(action) = successor
                .diagnostic_value()
                .pointer("/eligible_action/kind")
                .and_then(Value::as_str)
        {
            self.assignment_keys.insert(
                (
                    workspace.clone(),
                    path.to_owned(),
                    action.to_owned(),
                    generation,
                ),
                context_digest.to_owned(),
            );
        }
        let mut closed_assignment_ledger = self.oracle.assignment_ledger_value();
        if let Some(entries) = closed_assignment_ledger.as_array_mut() {
            for entry in entries {
                let assignment_workspace = entry
                    .get("workspace")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let public_workspace = self
                    .generated_workspace_aliases
                    .get(assignment_workspace)
                    .map(String::as_str)
                    .unwrap_or(assignment_workspace)
                    .to_owned();
                entry["workspace"] = json!(public_workspace);
                let key = (
                    public_workspace,
                    entry
                        .get("path")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                    entry
                        .get("action")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                    entry
                        .get("generation")
                        .and_then(Value::as_u64)
                        .unwrap_or_default(),
                );
                if let Some(assignment_key) = self.assignment_keys.get(&key) {
                    entry["assignment_key"] = json!(assignment_key);
                }
            }
        }
        let normalized_public_after = self
            .last_public_state
            .as_ref()
            .map(normalize_public_value)
            .unwrap_or(Value::Null);
        Ok(ClosedLifecycleObservation {
            transition: json!({
                "outcome": outcome,
                "before": oracle_value(&prior),
                "after": oracle_value(&successor),
                "selected": prepared.selected,
                "selection_basis": {
                    "imported_candidate": prepared.expectation.before().is_imported_candidate(),
                },
                "normalized_public_before": normalized_public_before,
                "normalized_public_after": normalized_public_after,
            }),
            closed_assignment_ledger,
            raw_result_compared: outcome != "untracked",
            pending_expectation_closed: true,
        })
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
}

fn compare_public_wire_observation(
    wire: &PublicReadbackWireExpectation,
    result: &Value,
    prior_status: Option<&Value>,
    raw_status: &Value,
) -> Result<(), (Value, Value, String)> {
    let expected = wire.comparison_value();
    let observed = parse_public_observation(wire, result, prior_status, raw_status);
    if expected == observed.value {
        Ok(())
    } else {
        Err((
            expected,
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
        "cursor_before": expected.workspace().map_or(Value::Null, |_| prior_status.and_then(public_cursor).or_else(|| expected.cursor_before_result_pointer().and_then(|pointer| result.pointer(pointer)).and_then(Value::as_u64)).map_or(Value::Null, Value::from)),
        "cursor_after": expected.workspace().map_or(Value::Null, |_| public_cursor(raw_status).map_or(Value::Null, Value::from)),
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
    if expected.workspace().is_some() {
        let workspace = raw_status
            .pointer("/structuredContent/workspace")
            .unwrap_or(&Value::Null);
        let workspace_key = workspace.get("workspace_key").and_then(Value::as_str);
        let result_workspace_key = expected
            .workspace_result_pointer()
            .and_then(|pointer| result.pointer(pointer))
            .and_then(Value::as_str);
        observation["workspace"] = json!({
            "registered": workspace.get("registered").cloned().unwrap_or(Value::Null),
            "cursor": workspace.get("cursor").cloned().unwrap_or(Value::Null),
            "workspace_key": expected.canonical_workspace_value(workspace_key, result_workspace_key),
            "project_paths": workspace.get("project_paths").cloned().unwrap_or(Value::Null),
        });
    }
    ParsedPublicObservation {
        value: observation,
        selection_issue,
    }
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
        [selected] if readback.action_scope_exclusive() => {
            let replacement_is_exact = actions.len() == 1
                && selected.dependencies() == json!(expected.dependencies())
                && ["assignment", "persisted_gate", "reservation"]
                    .into_iter()
                    .all(|key| selected.source.get(key).is_some_and(Value::is_null));
            if replacement_is_exact {
                Ok(Some(*selected))
            } else {
                Err(format!(
                    "oracle-owned invalidation closure retained or misstated active action rows: expected={} observed_keys={}",
                    expected.value(),
                    Value::Array(actions.iter().map(|action| action.key_value()).collect())
                ))
            }
        }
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
    expected: &StableRejectionWireExpectation,
    result: &Value,
) -> Result<(), (Value, Value, String)> {
    let mut observed = normalized_stable_error(result);
    expected.canonical_actor_workspace_value(&mut observed);
    if expected.expected() == &observed {
        Ok(())
    } else {
        Err((
            expected.expected().clone(),
            observed,
            "exact normalized stable rejection fields differ".to_owned(),
        ))
    }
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
    expectation: &RawSuccessWireExpectation,
    result: &Value,
) -> Result<(), (Value, Value, String)> {
    let observed = observed_raw_success(expectation, result);
    if expectation.expected() == &observed {
        Ok(())
    } else {
        Err((
            expectation.expected().clone(),
            observed,
            "exact request-derived raw success fields differ".to_owned(),
        ))
    }
}

fn observed_raw_success(expectation: &RawSuccessWireExpectation, result: &Value) -> Value {
    let RawSuccessWireKind::Generic {
        path_key,
        operation_key,
        detail_key,
        prompt,
    } = expectation.kind()
    else {
        return match expectation.kind() {
            RawSuccessWireKind::Create => observed_create_success(expectation, result),
            RawSuccessWireKind::Import => observed_import_success(expectation, result),
            RawSuccessWireKind::Purge { .. } => observed_purge_success(expectation, result),
            RawSuccessWireKind::Generic { .. } => unreachable!("matched above"),
        };
    };
    let structured = result.get("structuredContent").unwrap_or(&Value::Null);
    let prompt = match prompt {
        RawPromptWireShape::CoordinatorEnvelope => structured.get("prompt").unwrap_or(&Value::Null),
        RawPromptWireShape::DirectEnvelope => structured,
        RawPromptWireShape::None => &Value::Null,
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
        "is_error": result.get("isError").cloned().unwrap_or(Value::Null),
        "path": path_key.and_then(|key| structured.get(key)).cloned().unwrap_or(Value::Null),
        "operation": operation_key.and_then(|key| structured.get(key)).cloned().unwrap_or(Value::Null),
        "detail": detail_key.and_then(|key| structured.get(key)).cloned().unwrap_or(Value::Null),
        "prompt_assignment": prompt_assignment
    })
}

fn observed_create_success(expectation: &RawSuccessWireExpectation, result: &Value) -> Value {
    let structured = result.get("structuredContent").unwrap_or(&Value::Null);
    let actor = structured.get("actor_workspace").and_then(Value::as_str);
    let target = structured.get("target_workspace").and_then(Value::as_str);
    let (actor_workspace, target_workspace) = expectation.create_workspace_values(actor, target);
    json!({
        "is_error": result.get("isError").cloned().unwrap_or(Value::Null),
        "field_count": structured.as_object().map(|object| object.len()),
        "kind": structured.get("kind").cloned().unwrap_or(Value::Null),
        "path": structured.get("path").cloned().unwrap_or(Value::Null),
        "workspace_cursor": structured.get("workspace_cursor").cloned().unwrap_or(Value::Null),
        "actor_workspace": actor_workspace,
        "target_workspace": target_workspace
    })
}

fn observed_import_success(expectation: &RawSuccessWireExpectation, result: &Value) -> Value {
    let structured = result.get("structuredContent").unwrap_or(&Value::Null);
    let workspace = structured.get("workspace").and_then(Value::as_str);
    json!({
        "is_error": result.get("isError").cloned().unwrap_or(Value::Null),
        "field_count": structured.as_object().map(|object| object.len()),
        "workspace": expectation.canonical_success_workspace_value("workspace", workspace),
        "project_path": structured.get("project_path").cloned().unwrap_or(Value::Null),
        "packet_digest": structured.get("packet_digest").cloned().unwrap_or(Value::Null),
        "workspace_cursor": structured.get("workspace_cursor").cloned().unwrap_or(Value::Null),
        "document_count": structured.get("document_count").cloned().unwrap_or(Value::Null),
        "retired_allocation_count": structured.get("retired_allocation_count").cloned().unwrap_or(Value::Null)
    })
}

fn observed_purge_success(expectation: &RawSuccessWireExpectation, result: &Value) -> Value {
    let structured = result.get("structuredContent").unwrap_or(&Value::Null);
    let workspace = structured.get("workspace").and_then(Value::as_str);
    let incarnation = structured.get("incarnation").and_then(Value::as_str);
    let confirmation = structured.get("confirmation").and_then(Value::as_str);
    json!({
        "is_error": result.get("isError").cloned().unwrap_or(Value::Null),
        "field_count": structured.as_object().map(|object| object.len()),
        "workspace": expectation.canonical_success_workspace_value("workspace", workspace),
        "incarnation": if incarnation.is_some_and(|value| !value.is_empty()) { json!("<nonempty>") } else { Value::Null },
        "cursor": structured.get("cursor").cloned().unwrap_or(Value::Null),
        "project_paths": structured.get("project_paths").cloned().unwrap_or(Value::Null),
        "confirmation": expectation.purge_confirmation_value(workspace, incarnation, confirmation),
        "purged": structured.get("purged").cloned().unwrap_or(Value::Null)
    })
}

fn raw_last_error(result: &Value) -> Value {
    result
        .pointer("/structuredContent/code")
        .cloned()
        .unwrap_or(Value::Null)
}

fn public_cursor(status: &Value) -> Option<u64> {
    status
        .pointer("/structuredContent/workspace/cursor")
        .or_else(|| status.pointer("/structuredContent/workspace_cursor"))
        .and_then(Value::as_u64)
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

fn observed_lifecycle_selection(lowered: &IntentLowering) -> Option<Value> {
    let action = match lowered {
        IntentLowering::Action(action) => action.lifecycle_action()?,
        IntentLowering::Rejected(rejection) => rejection.requested_lifecycle_action()?,
    };
    let (name, role, target) = match action {
        OracleLifecycleAction::StartFresh => ("fresh_start", "coordinator", "P01"),
        OracleLifecycleAction::StartImportedCandidate => {
            ("imported_candidate_start", "coordinator", "P01")
        }
        OracleLifecycleAction::ReopenParent { path, .. } => {
            ("reopen", "coordinator", path.normalized())
        }
        OracleLifecycleAction::Reserve(inner) => (
            "reserve",
            observed_role(inner.role()),
            inner.path().normalized(),
        ),
        OracleLifecycleAction::Reseed(inner) => (
            "reseed",
            observed_role(inner.role()),
            inner.path().normalized(),
        ),
        OracleLifecycleAction::RecordCompletion(inner) => (
            "record_completion",
            observed_role(inner.role()),
            inner.path().normalized(),
        ),
        OracleLifecycleAction::Complete(inner) => (
            if inner.publication_assignment() == Some(PublicationAssignment::AuthorizedPublication)
            {
                "publish"
            } else {
                "complete"
            },
            observed_role(inner.role()),
            inner.path().normalized(),
        ),
        OracleLifecycleAction::AcceptReview(inner) => (
            "accept_review",
            observed_role(inner.role()),
            inner.path().normalized(),
        ),
        OracleLifecycleAction::RequestCorrection(inner) => (
            "request_correction",
            observed_role(inner.role()),
            inner.path().normalized(),
        ),
        OracleLifecycleAction::ReturnAssignment(inner) => (
            "return_assignment",
            observed_role(inner.role()),
            inner.path().normalized(),
        ),
        OracleLifecycleAction::InvalidateFrom(path) => {
            ("invalidate", "coordinator", path.normalized())
        }
        OracleLifecycleAction::AttestPublication => ("attest_publication", "coordinator", "P01"),
    };
    Some(json!({"action": name, "role": role, "target": target}))
}

const fn observed_role(role: super::lifecycle_oracle::Role) -> &'static str {
    match role {
        super::lifecycle_oracle::Role::Coordinator => "coordinator",
        super::lifecycle_oracle::Role::Worker => "worker",
        super::lifecycle_oracle::Role::Reviewer => "reviewer",
    }
}
