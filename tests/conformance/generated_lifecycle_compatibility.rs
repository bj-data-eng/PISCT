use std::{collections::BTreeMap, fmt::Write};

use serde_json::{Value, json};

use super::{
    generated_lifecycle_model::{
        AuthoredLifecycleTuple, AuthorityMode, Axis, AxisValue, CompatibilityResult,
        CompatibleLifecycleCase, CrossAxisPair, FrozenSeed, GeneratedLifecycleAxes,
        Incompatibility, LifecycleAction, PathKind, ResultClass, Role, Stage, TemplateFamily,
        TemplatePrefix, all_cross_axis_pairs,
    },
    generated_lifecycle_templates::{
        CapabilityCell, GeneratedTemplates, GenerationError, generated_templates,
    },
    lifecycle_oracle::{
        ActionKind, CursorEffect, EligibleAction, IntentLowering, LifecycleAction as OracleAction,
        LifecycleMatrixCase, LifecycleOracle, OracleStage, Path as OraclePath, PublicObservation,
        PublicationAssignment, ReservationState, Role as OracleRole, StableErrorCode,
        TaskReadiness, WorkState, lower_mcp_intent,
    },
    scenario_model::{
        Assertion, ExpectedResult, PublicCallContract, StateEffect, ValidatedScenario,
    },
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum CompatibilityBuildError {
    Template(GenerationError),
    MissingCall {
        family: TemplateFamily,
        action: LifecycleAction,
    },
    MissingReadback {
        family: TemplateFamily,
        action: LifecycleAction,
    },
    OracleCellMissing {
        family: TemplateFamily,
        action: LifecycleAction,
    },
    AxisValueWithoutCompatibleWitness(AxisValue),
    UnclassifiedPair(CrossAxisPair),
    DoubleClassifiedPair(CrossAxisPair),
    RequiredPairWithoutWitness(CrossAxisPair),
}

impl From<GenerationError> for CompatibilityBuildError {
    fn from(error: GenerationError) -> Self {
        Self::Template(error)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct StaticCompatibilityCell {
    values: [AxisValue; 6],
    family: TemplateFamily,
    prefix: TemplatePrefix,
    oracle_stage: Stage,
    prestate_certified: bool,
    lowered_action: Option<LifecycleAction>,
    action_certified: bool,
    request_role: Option<Role>,
    role_certified: bool,
    target_kind: Option<PathKind>,
    authority_mode: Option<AuthorityMode>,
    authority_preserves_action: bool,
    result_class: Option<ResultClass>,
    raw_result_matches: bool,
    readback_closes: bool,
    authoritative_record: Option<AuthoritativeCompatibilityRecord>,
    record_closed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct AuthoritativeCompatibilityRecord {
    replayed_request: Value,
    client_workspace: String,
    assignment_key: Option<ReplayedAssignmentLedgerEntry>,
    replayed_before: Value,
    selected_matrix_row: LifecycleMatrixCase,
    replayed_matrix_next: Value,
    matrix_readback: Value,
    replayed_readback: Value,
}

impl StaticCompatibilityCell {
    fn authoritative_record_is_closed(&self) -> bool {
        let Some(record) = self.authoritative_record.as_ref() else {
            return false;
        };
        record
            .replayed_request
            .get("tool")
            .is_some_and(Value::is_string)
            && record
                .replayed_request
                .get("arguments")
                .is_some_and(Value::is_object)
            && !record.client_workspace.is_empty()
            && record
                .assignment_key
                .as_ref()
                .is_none_or(ReplayedAssignmentLedgerEntry::is_complete)
            && record
                .selected_matrix_row
                .before()
                .observation()
                .diagnostic_value()
                == record.replayed_before
            && record
                .selected_matrix_row
                .expected_next()
                .observation()
                .diagnostic_value()
                == record.replayed_matrix_next
            && record.matrix_readback == record.replayed_readback
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CompatibilityInputs {
    seed: FrozenSeed,
    cells: Vec<StaticCompatibilityCell>,
}

#[cfg(test)]
impl CompatibilityInputs {
    pub(super) fn retain_family_for_test(&mut self, family: TemplateFamily) {
        self.cells.retain(|cell| cell.family == family);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ExcludedPair {
    pair: CrossAxisPair,
    reason: Incompatibility,
    reason_witness: AuthoredLifecycleTuple,
    completion_count: usize,
    compatible_completion: Option<AuthoredLifecycleTuple>,
}

impl ExcludedPair {
    pub(super) const fn pair(&self) -> CrossAxisPair {
        self.pair
    }

    pub(super) const fn reason(&self) -> Incompatibility {
        self.reason
    }

    pub(super) const fn reason_witness(&self) -> &AuthoredLifecycleTuple {
        &self.reason_witness
    }

    pub(super) const fn completion_count(&self) -> usize {
        self.completion_count
    }

    pub(super) const fn compatible_completion(&self) -> Option<&AuthoredLifecycleTuple> {
        self.compatible_completion.as_ref()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PairInventories {
    compatible_cases: Vec<CompatibleLifecycleCase>,
    required_pairs: Vec<CrossAxisPair>,
    required_witnesses: Vec<(CrossAxisPair, AuthoredLifecycleTuple)>,
    excluded_pairs: Vec<ExcludedPair>,
    report_bytes: Vec<u8>,
}

impl PairInventories {
    pub(super) fn compatible_cases(&self) -> &[CompatibleLifecycleCase] {
        &self.compatible_cases
    }

    pub(super) fn required_pairs(&self) -> &[CrossAxisPair] {
        &self.required_pairs
    }

    pub(super) fn excluded_pairs(&self) -> &[ExcludedPair] {
        &self.excluded_pairs
    }

    pub(super) fn report_bytes(&self) -> &[u8] {
        &self.report_bytes
    }

    #[cfg(test)]
    pub(super) fn remove_first_classification_for_test(&mut self) -> CrossAxisPair {
        if let Some(pair) = self.required_pairs.first().copied() {
            self.required_pairs.remove(0);
            self.required_witnesses.remove(0);
            pair
        } else {
            self.excluded_pairs.remove(0).pair
        }
    }

    #[cfg(test)]
    pub(super) fn double_classify_first_required_for_test(&mut self) -> CrossAxisPair {
        let pair = self.required_pairs[0];
        let reason_witness = self.required_witnesses[0].1;
        self.excluded_pairs.push(ExcludedPair {
            pair,
            reason: Incompatibility::MissingReadbackClosure,
            reason_witness,
            completion_count: 1,
            compatible_completion: Some(reason_witness),
        });
        self.excluded_pairs.sort_by_key(|excluded| excluded.pair);
        pair
    }

    #[cfg(test)]
    pub(super) fn validate_for_test(&self) -> Result<(), CompatibilityBuildError> {
        validate_inventories(self)
    }
}

pub(super) fn derive_pair_inventories() -> Result<PairInventories, CompatibilityBuildError> {
    derive_pair_inventories_from(build_compatibility_inputs(
        generated_templates()?,
        &LifecycleOracle::closed_action_matrix(),
    )?)
}

#[cfg(test)]
pub(super) fn compatibility_inputs_for_test() -> Result<CompatibilityInputs, CompatibilityBuildError>
{
    build_compatibility_inputs(
        generated_templates()?,
        &LifecycleOracle::closed_action_matrix(),
    )
}

#[cfg(test)]
pub(super) fn compatibility_inputs_from_sources_for_test(
    templates: GeneratedTemplates,
    oracle_matrix: &[LifecycleMatrixCase],
) -> Result<CompatibilityInputs, CompatibilityBuildError> {
    build_compatibility_inputs(templates, oracle_matrix)
}

#[cfg(test)]
pub(super) fn derive_authority_mode_for_test(
    arguments: &serde_json::Map<String, Value>,
    request_client: &str,
    readback_client: &str,
    ledger_workspace: &str,
) -> Option<AuthorityMode> {
    let _ = readback_client;
    if request_client != ledger_workspace {
        return Some(AuthorityMode::WrongWorkspace);
    }
    derive_authority_mode_from_authored_sources(arguments)
}

pub(super) fn derive_pair_inventories_from(
    inputs: CompatibilityInputs,
) -> Result<PairInventories, CompatibilityBuildError> {
    let axes = GeneratedLifecycleAxes::new(inputs.seed);
    let mut compatible_cases = Vec::new();
    for authored in authored_tuples(axes) {
        if let Ok(compatible) = evaluate_authored_tuple(&authored, &inputs) {
            compatible_cases.push(compatible);
        }
    }

    for axis in Axis::ALL {
        for value in AxisValue::all_for(axis) {
            if !compatible_cases
                .iter()
                .any(|case| case.authored().values().contains(value))
            {
                return Err(CompatibilityBuildError::AxisValueWithoutCompatibleWitness(
                    *value,
                ));
            }
        }
    }

    let mut required_pairs = Vec::new();
    let mut required_witnesses = Vec::new();
    let mut excluded_pairs = Vec::new();
    for pair in all_cross_axis_pairs() {
        let completions = authored_completions(axes, pair);
        let mut first_compatible = None;
        let mut first_failure = None;
        for completion in &completions {
            match evaluate_authored_tuple(completion, &inputs) {
                Ok(_) => {
                    first_compatible.get_or_insert(*completion);
                }
                Err(reason) => {
                    let candidate = (reason.predicate(), *completion, reason);
                    if first_failure
                        .as_ref()
                        .is_none_or(|current| candidate < *current)
                    {
                        first_failure = Some(candidate);
                    }
                }
            }
        }
        if let Some(witness) = first_compatible {
            required_pairs.push(pair);
            required_witnesses.push((pair, witness));
        } else {
            let (_, reason_witness, reason) =
                first_failure.expect("every closed pair has at least one completion");
            excluded_pairs.push(ExcludedPair {
                pair,
                reason,
                reason_witness,
                completion_count: completions.len(),
                compatible_completion: None,
            });
        }
    }

    let mut inventory = PairInventories {
        compatible_cases,
        required_pairs,
        required_witnesses,
        excluded_pairs,
        report_bytes: Vec::new(),
    };
    validate_inventories(&inventory)?;
    inventory.report_bytes = render_report(&inventory).into_bytes();
    Ok(inventory)
}

pub(super) fn evaluate_authored_tuple(
    authored: &AuthoredLifecycleTuple,
    inputs: &CompatibilityInputs,
) -> CompatibilityResult {
    let [
        AxisValue::LifecycleAction(action),
        AxisValue::Role(role),
        AxisValue::Stage(stage),
        AxisValue::PathKind(path_kind),
        AxisValue::AuthorityMode(authority_mode),
        AxisValue::ResultClass(result_class),
    ] = *authored.values()
    else {
        unreachable!("AuthoredLifecycleTuple construction fixes axis order")
    };

    let reachable = inputs
        .cells
        .iter()
        .filter(|cell| {
            cell.prestate_certified
                && cell.oracle_stage == stage
                && cell.values[2] == AxisValue::Stage(stage)
        })
        .collect::<Vec<_>>();
    if reachable.is_empty() {
        return Err(Incompatibility::UnreachablePreState);
    }
    let action_cells = reachable
        .into_iter()
        .filter(|cell| {
            cell.action_certified
                && cell.lowered_action == Some(action)
                && cell.values[0] == AxisValue::LifecycleAction(action)
        })
        .collect::<Vec<_>>();
    if action_cells.is_empty() {
        return Err(Incompatibility::ActionMismatch);
    }
    let role_cells = action_cells
        .into_iter()
        .filter(|cell| {
            cell.role_certified
                && cell.request_role == Some(role)
                && cell.values[1] == AxisValue::Role(role)
        })
        .collect::<Vec<_>>();
    if role_cells.is_empty() {
        return Err(Incompatibility::RoleMismatch);
    }
    let target_cells = role_cells
        .into_iter()
        .filter(|cell| {
            cell.target_kind == Some(path_kind) && cell.values[3] == AxisValue::PathKind(path_kind)
        })
        .collect::<Vec<_>>();
    if target_cells.is_empty() {
        return Err(Incompatibility::TargetUnavailable);
    }
    let authority_cells = target_cells
        .into_iter()
        .filter(|cell| {
            cell.authority_preserves_action
                && cell.authority_mode == Some(authority_mode)
                && cell.values[4] == AxisValue::AuthorityMode(authority_mode)
        })
        .collect::<Vec<_>>();
    if authority_cells.is_empty() {
        return Err(Incompatibility::AuthorityUnconstructible);
    }
    let result_cells = authority_cells
        .into_iter()
        .filter(|cell| {
            cell.raw_result_matches
                && cell.result_class == Some(result_class)
                && cell.values[5] == AxisValue::ResultClass(result_class)
        })
        .collect::<Vec<_>>();
    if result_cells.is_empty() {
        return Err(Incompatibility::ResultMismatch);
    }
    let selected = result_cells
        .into_iter()
        .filter(|cell| cell.readback_closes && cell.record_closed)
        .min_by_key(|cell| (cell.family, cell.prefix.ordinal()));
    let Some(selected) = selected else {
        return Err(Incompatibility::MissingReadbackClosure);
    };
    Ok(CompatibleLifecycleCase::from_compatibility(
        *authored,
        selected.prefix.clone(),
    ))
}

fn build_compatibility_inputs(
    templates: GeneratedTemplates,
    oracle_matrix: &[LifecycleMatrixCase],
) -> Result<CompatibilityInputs, CompatibilityBuildError> {
    let mut cells = Vec::new();
    for template in templates.families() {
        for (index, (capability, prefix)) in template
            .capabilities()
            .iter()
            .copied()
            .zip(template.prefixes())
            .enumerate()
        {
            let call = prefix
                .document()
                .steps()
                .iter()
                .find(|step| step.id() == capability.call_id())
                .ok_or(CompatibilityBuildError::MissingCall {
                    family: template.family(),
                    action: action(capability),
                })?;
            let readback = prefix
                .document()
                .steps()
                .iter()
                .find(|step| step.id() == capability.readback_id())
                .ok_or(CompatibilityBuildError::MissingReadback {
                    family: template.family(),
                    action: action(capability),
                })?;
            if prefix.document().steps().last().map(|step| step.id())
                != Some(capability.readback_id())
            {
                return Err(CompatibilityBuildError::MissingReadback {
                    family: template.family(),
                    action: action(capability),
                });
            }
            let Some(request_contract) = call.public_call_contract() else {
                return Err(CompatibilityBuildError::MissingCall {
                    family: template.family(),
                    action: action(capability),
                });
            };
            let Some(readback_contract) = readback.public_call_contract() else {
                return Err(CompatibilityBuildError::MissingReadback {
                    family: template.family(),
                    action: action(capability),
                });
            };
            let replay =
                replay_before_call(prefix, capability.call_id(), capability.assignment_source())
                    .ok_or(CompatibilityBuildError::OracleCellMissing {
                        family: template.family(),
                        action: action(capability),
                    })?;
            let authority = derive_authority_mode(
                request_contract.arguments(),
                replay.request["arguments"]
                    .as_object()
                    .expect("replayed public arguments remain an object"),
                &replay.client_workspace,
                replay.assignment_ledger_entry.as_ref(),
                replay.ledger_ambiguous,
                &replay.before,
            );
            let actual_lowered = replay.request.get("arguments").map(|arguments| {
                lower_mcp_intent(request_contract.tool(), arguments, &replay.before)
            });
            let replay_prestate = observation_behavior(&replay.before.observation());
            let prestate_certified = oracle_matrix.iter().any(|case| {
                case.is_self_consistent()
                    && observation_behavior(&case.before().observation()) == replay_prestate
            });
            let selected_oracle_action = match actual_lowered.as_ref() {
                Some(IntentLowering::Action(action)) => action.lifecycle_action().cloned(),
                Some(IntentLowering::Rejected(rejection))
                    if rejection.stable_rejection().is_some() =>
                {
                    rejection.requested_lifecycle_action().cloned()
                }
                Some(IntentLowering::Rejected(_)) | None => None,
            }
            .or_else(|| {
                replay.request.get("arguments").and_then(|arguments| {
                    requested_assignment_action(request_contract.tool(), arguments, &replay.before)
                })
            });
            let derived = selected_oracle_action.as_ref().and_then(oracle_action);
            let lowered_action = derived.map(|(action, _, _)| action);
            let request_role = derived.map(|(_, role, _)| role);
            let target_kind = derived.map(|(_, _, path)| path);
            let authority_preserves_action = authority.is_some_and(|authority| match authority {
                AuthorityMode::Authorized => match actual_lowered.as_ref() {
                    Some(IntentLowering::Action(_)) => {
                        actual_lowered
                            .as_ref()
                            .and_then(lowered_lifecycle_action)
                            .and_then(oracle_action)
                            .map(|(action, _, _)| action)
                            == lowered_action
                    }
                    Some(IntentLowering::Rejected(rejection)) => {
                        rejection.stable_rejection().is_some()
                    }
                    None => false,
                },
                AuthorityMode::StaleGeneration => matches!(
                    actual_lowered.as_ref(),
                    Some(IntentLowering::Rejected(rejection))
                        if rejection.stable_rejection().is_some_and(|stable| {
                            stable.code() == StableErrorCode::StaleGeneration
                        })
                ),
                AuthorityMode::WrongWorkspace | AuthorityMode::WrongAssignmentKey => true,
            });
            let raw_result =
                classify_raw_result(request_contract.expected(), request_contract.assertions());
            let replayed_matrix_next = match actual_lowered.as_ref() {
                Some(IntentLowering::Action(action)) => action
                    .mutation_effect()
                    .and_then(|effect| replay.before.clone().apply_mutation_effect(effect))
                    .unwrap_or_else(|| replay.before.clone()),
                Some(IntentLowering::Rejected(_)) | None => replay.before.clone(),
            };
            let replayed_matrix_next_value = replayed_matrix_next.observation().diagnostic_value();
            let transition = selected_oracle_action.as_ref().and_then(|selected| {
                exact_matrix_cell(
                    oracle_matrix,
                    selected,
                    &replay.before,
                    &replayed_matrix_next_value,
                )
            });
            let exact_transition = selected_oracle_action.as_ref().map(|selected| {
                replay
                    .before
                    .exact_matrix_case_for_compatibility(selected.clone())
            });
            let action_certified = transition.as_ref().is_some_and(|transition| {
                oracle_action(transition.action()).map(|(action, _, _)| action) == lowered_action
            });
            let role_certified = transition.as_ref().is_some_and(|transition| {
                oracle_action(transition.action()).map(|(_, role, _)| role) == request_role
            });
            let result_class = transition
                .as_ref()
                .and_then(|transition| expected_result_class(transition, authority?));
            let result_certified = transition
                .as_ref()
                .is_some_and(|transition| transition.is_self_consistent());
            let raw_result_matches = result_certified
                && raw_result == result_class
                && result_class.is_some_and(|result| {
                    call_effect_matches(request_contract, result, target_kind)
                });
            let completed_assignment = replay
                .request
                .pointer("/arguments/outcome")
                .and_then(Value::as_str)
                == Some("completed");
            let replayed_readback = authority.and_then(|authority| match authority {
                AuthorityMode::Authorized => match raw_result {
                    Some(ResultClass::Success) => Some(
                        replayed_matrix_next
                            .observation()
                            .public_wire_expectation(
                                Some(&replay.ledger_workspace),
                                completed_assignment,
                            )
                            .comparison_value(),
                    ),
                    Some(
                        ResultClass::CoordinationRejected
                        | ResultClass::StaleGeneration
                        | ResultClass::AuthorizationDenied,
                    ) => actual_lowered.as_ref().and_then(|lowered| match lowered {
                        IntentLowering::Rejected(rejection) => {
                            rejection.stable_rejection().map(|stable| {
                                replay.before.normalized_rejection_readback(
                                    stable.code(),
                                    Some(&replay.ledger_workspace),
                                    completed_assignment,
                                )
                            })
                        }
                        IntentLowering::Action(_) => None,
                    }),
                    None => None,
                },
                AuthorityMode::StaleGeneration => {
                    Some(replay.before.normalized_rejection_readback(
                        StableErrorCode::StaleGeneration,
                        Some(&replay.ledger_workspace),
                        completed_assignment,
                    ))
                }
                AuthorityMode::WrongWorkspace => Some(replay.before.normalized_rejection_readback(
                    StableErrorCode::AuthorizationDenied,
                    Some(&replay.ledger_workspace),
                    completed_assignment,
                )),
                AuthorityMode::WrongAssignmentKey => {
                    Some(replay.before.normalized_rejection_readback(
                        StableErrorCode::CoordinationRejected,
                        Some(&replay.ledger_workspace),
                        completed_assignment,
                    ))
                }
            });
            let matrix_readback = exact_transition.as_ref().and_then(|transition| {
                authority.map(|authority| match authority {
                    AuthorityMode::Authorized => transition
                        .expected_observation()
                        .public_wire_expectation(
                            Some(&replay.ledger_workspace),
                            completed_assignment,
                        )
                        .comparison_value(),
                    AuthorityMode::StaleGeneration => replay.before.normalized_rejection_readback(
                        StableErrorCode::StaleGeneration,
                        Some(&replay.ledger_workspace),
                        completed_assignment,
                    ),
                    AuthorityMode::WrongWorkspace => replay.before.normalized_rejection_readback(
                        StableErrorCode::AuthorizationDenied,
                        Some(&replay.ledger_workspace),
                        completed_assignment,
                    ),
                    AuthorityMode::WrongAssignmentKey => {
                        replay.before.normalized_rejection_readback(
                            StableErrorCode::CoordinationRejected,
                            Some(&replay.ledger_workspace),
                            completed_assignment,
                        )
                    }
                })
            });
            let readback_closes = transition.as_ref().is_some_and(|transition| {
                readback_matches_transition(
                    readback_contract,
                    transition,
                    target_kind,
                    matrix_readback.as_ref(),
                )
            });
            let oracle_stage = oracle_stage(replay.before.observation().stage());
            let authoritative_record = match (
                transition.as_ref(),
                exact_transition,
                matrix_readback,
                replayed_readback,
            ) {
                (
                    Some(_),
                    Some(selected_matrix_row),
                    Some(matrix_readback),
                    Some(replayed_readback),
                ) => Some(AuthoritativeCompatibilityRecord {
                    replayed_request: replay.request,
                    client_workspace: replay.client_workspace,
                    assignment_key: replay.assignment_ledger_entry,
                    replayed_before: replay.before.observation().diagnostic_value(),
                    selected_matrix_row,
                    replayed_matrix_next: replayed_matrix_next_value,
                    matrix_readback,
                    replayed_readback,
                }),
                _ => None,
            };
            let values = capability.axis_values();
            let mut cell = StaticCompatibilityCell {
                values,
                family: template.family(),
                prefix: TemplatePrefix::from_compatibility(
                    template.family(),
                    index + 1,
                    prefix.document().id(),
                ),
                oracle_stage,
                prestate_certified,
                lowered_action,
                action_certified,
                request_role,
                role_certified,
                target_kind,
                authority_mode: authority,
                authority_preserves_action,
                result_class,
                raw_result_matches,
                readback_closes,
                authoritative_record,
                record_closed: false,
            };
            cell.record_closed = cell.authoritative_record_is_closed();
            cells.push(cell);
        }
    }
    Ok(CompatibilityInputs {
        seed: FrozenSeed::from_compatibility(),
        cells,
    })
}

struct ReplayedCall {
    before: LifecycleOracle,
    request: Value,
    client_workspace: String,
    ledger_workspace: String,
    assignment_ledger_entry: Option<ReplayedAssignmentLedgerEntry>,
    ledger_ambiguous: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ReplayedAssignmentLedgerEntry {
    source: String,
    workspace: String,
    path: String,
    action_kind: ActionKind,
    context_digest_capture: String,
    generation: u64,
}

impl ReplayedAssignmentLedgerEntry {
    fn is_complete(&self) -> bool {
        !self.source.is_empty()
            && !self.workspace.is_empty()
            && !self.path.is_empty()
            && !self.context_digest_capture.is_empty()
            && matches!(
                self.action_kind,
                ActionKind::Author
                    | ActionKind::PlanningReview
                    | ActionKind::Implement
                    | ActionKind::TaskReview
                    | ActionKind::Correct
                    | ActionKind::HolisticReview
            )
            && self.generation > 0
    }
}

fn replay_before_call(
    prefix: &ValidatedScenario,
    call_id: &str,
    explicit_assignment_source: Option<&str>,
) -> Option<ReplayedCall> {
    let repository = prefix.document().repositories().first()?;
    let authority = prefix.import_authority(repository.id()).cloned();
    let mut oracle =
        LifecycleOracle::initial_for_fixture_authority("fixture-workspace/matrix", authority);
    let mut captures = BTreeMap::<String, Value>::new();
    let mut execution_bindings = BTreeMap::<String, Vec<String>>::new();
    let mut assignment_ledger = Vec::<ReplayedAssignmentLedgerEntry>::new();
    for step in prefix.document().steps() {
        let Some(contract) = step.public_call_contract() else {
            continue;
        };
        if contract.readback_only() {
            continue;
        }
        let arguments = materialize_value(
            &Value::Object(contract.arguments().clone()),
            &captures,
            &oracle,
        )?;
        let request_workspace = client_workspace(prefix, contract.client())?.to_owned();
        if contract.tool() == "coordinator_start" && contract.expected() == ExpectedResult::Success
        {
            let execution_workspace = arguments
                .get("execution_workspace")
                .and_then(Value::as_str)
                .unwrap_or(&request_workspace)
                .to_owned();
            let owners = execution_bindings.entry(execution_workspace).or_default();
            if !owners.contains(&request_workspace) {
                owners.push(request_workspace.clone());
            }
        }
        if step.id() == call_id {
            let assignment_source =
                assignment_capture_source(contract.arguments()).or(explicit_assignment_source);
            let assignment_ledger_entry = match assignment_source {
                Some(source) => Some(
                    assignment_ledger
                        .iter()
                        .find(|entry| entry.source == source)?
                        .clone(),
                ),
                None => None,
            };
            let ledger_workspace = assignment_ledger_entry.as_ref().map_or_else(
                || request_workspace.clone(),
                |entry| entry.workspace.clone(),
            );
            let ledger_ambiguous = execution_bindings
                .get(&ledger_workspace)
                .is_some_and(|owners| owners.len() > 1);
            return Some(ReplayedCall {
                before: oracle,
                request: json!({"tool": contract.tool(), "arguments": arguments}),
                client_workspace: request_workspace,
                ledger_workspace,
                assignment_ledger_entry,
                ledger_ambiguous,
            });
        }
        let before = oracle.clone();
        let lowered = lower_mcp_intent(contract.tool(), &arguments, &before);
        if contract.expected() == ExpectedResult::Success
            && let IntentLowering::Action(action) = &lowered
            && let Some(effect) = action.mutation_effect()
            && let Some(next) = oracle.clone().apply_mutation_effect(effect)
        {
            oracle = next;
        }
        let captured_assignment = if contract.expected() == ExpectedResult::Success
            && contract.tool() == "coordinator_next"
            && let Some(action) = oracle.observation().eligible_action()
        {
            captured_assignment_entry(step.id(), contract.captures(), &request_workspace, action)
        } else {
            None
        };
        if let Some(entry) = captured_assignment.as_ref() {
            assignment_ledger.push(entry.clone());
        }
        publish_static_captures(
            &mut captures,
            contract.captures(),
            &before,
            &oracle,
            &lowered,
            &request_workspace,
            captured_assignment.as_ref(),
        );
    }
    None
}

fn captured_assignment_entry(
    source: &str,
    declarations: &[super::scenario_model::Capture],
    workspace: &str,
    action: &EligibleAction,
) -> Option<ReplayedAssignmentLedgerEntry> {
    let path = declarations
        .iter()
        .find(|capture| capture.pointer() == "/structuredContent/path")?;
    let generation = declarations
        .iter()
        .find(|capture| capture.pointer() == "/structuredContent/generation")?;
    let context = declarations
        .iter()
        .find(|capture| capture.pointer() == "/structuredContent/context_digest")?;
    (path.id() == format!("{source}-path")
        && generation.id() == format!("{source}-generation")
        && context.id() == format!("{source}-context"))
    .then(|| ReplayedAssignmentLedgerEntry {
        source: source.to_owned(),
        workspace: workspace.to_owned(),
        path: action.path().normalized().to_owned(),
        action_kind: action.kind(),
        context_digest_capture: context.id().to_owned(),
        generation: action.generation(),
    })
}

fn assignment_capture_source(arguments: &serde_json::Map<String, Value>) -> Option<&str> {
    let authority = arguments
        .get("correction")
        .and_then(Value::as_object)
        .unwrap_or(arguments);
    [
        ("context_digest", "-context"),
        ("path", "-path"),
        ("generation", "-generation"),
    ]
    .into_iter()
    .find_map(|(field, suffix)| reference_source(authority.get(field)?, suffix))
}

fn client_workspace<'a>(prefix: &'a ValidatedScenario, client_id: &str) -> Option<&'a str> {
    let repository = prefix
        .document()
        .clients()
        .iter()
        .find(|client| client.id() == client_id)?
        .repository();
    Some(repository)
}

fn materialize_value(
    authored: &Value,
    captures: &BTreeMap<String, Value>,
    oracle: &LifecycleOracle,
) -> Option<Value> {
    match authored {
        Value::Object(object) if object.len() == 1 && object.contains_key("$ref") => {
            let reference = object.get("$ref")?.as_str()?;
            captures
                .get(reference)
                .cloned()
                .or_else(|| inferred_reference(reference, oracle))
        }
        Value::Object(object) => object
            .iter()
            .map(|(key, value)| Some((key.clone(), materialize_value(value, captures, oracle)?)))
            .collect::<Option<_>>()
            .map(Value::Object),
        Value::Array(items) => items
            .iter()
            .map(|value| materialize_value(value, captures, oracle))
            .collect::<Option<_>>()
            .map(Value::Array),
        _ => Some(authored.clone()),
    }
}

fn inferred_reference(reference: &str, oracle: &LifecycleOracle) -> Option<Value> {
    if reference.ends_with("-path")
        || reference.ends_with("-generation")
        || reference.ends_with("-context")
    {
        return None;
    }
    let eligible = oracle.observation().eligible_action().cloned();
    if reference.ends_with("-cursor") {
        return Some(json!(eligible.map_or(1, |action| action.generation())));
    }
    if reference.ends_with("-authorization") {
        let action = eligible?;
        return Some(json!({
            "path": action.path().normalized(),
            "generation": action.generation(),
            "context_digest": "<captured-authorization-context>",
        }));
    }
    Some(json!(format!("<captured:{reference}>")))
}

fn publish_static_captures(
    captures: &mut BTreeMap<String, Value>,
    declarations: &[super::scenario_model::Capture],
    before: &LifecycleOracle,
    after: &LifecycleOracle,
    lowered: &IntentLowering,
    request_workspace: &str,
    captured_assignment: Option<&ReplayedAssignmentLedgerEntry>,
) {
    let action = match lowered {
        IntentLowering::Action(action) => action.lifecycle_action().and_then(assignment_action),
        IntentLowering::Rejected(_) => None,
    };
    let after_observation = after.observation();
    let before_observation = before.observation();
    let eligible = after_observation
        .eligible_action()
        .or(action)
        .or_else(|| before_observation.eligible_action());
    for declaration in declarations {
        let pointer = declaration.pointer();
        let value = if captured_assignment.is_some() && pointer == "/structuredContent/path" {
            captured_assignment.map(|entry| json!(entry.path))
        } else if captured_assignment.is_some() && pointer == "/structuredContent/generation" {
            captured_assignment.map(|entry| json!(entry.generation))
        } else if captured_assignment.is_some() && pointer == "/structuredContent/context_digest" {
            captured_assignment
                .map(|entry| json!(format!("<captured:{}>", entry.context_digest_capture)))
        } else if pointer.ends_with("/path") {
            eligible.map(|action| json!(action.path().normalized()))
        } else if pointer.ends_with("/generation") {
            eligible.map(|action| json!(action.generation()))
        } else if pointer.ends_with("/expected_workspace_cursor") {
            Some(json!(after.allocation_cursor().unwrap_or(0)))
        } else if pointer.ends_with("/authorization") {
            eligible.map(|action| {
                json!({
                    "path": action.path().normalized(),
                    "generation": action.generation(),
                    "context_digest": format!("<captured:{}>", declaration.id()),
                })
            })
        } else if pointer.ends_with("/actor_workspace") {
            Some(json!(request_workspace))
        } else {
            Some(json!(format!("<captured:{}>", declaration.id())))
        };
        if let Some(value) = value {
            captures.insert(declaration.id().to_owned(), value);
        }
    }
}

fn assignment_action(action: &OracleAction) -> Option<&EligibleAction> {
    match action {
        OracleAction::Reserve(action)
        | OracleAction::Reseed(action)
        | OracleAction::RecordCompletion(action)
        | OracleAction::Complete(action)
        | OracleAction::AcceptReview(action)
        | OracleAction::RequestCorrection(action)
        | OracleAction::ReturnAssignment(action) => Some(action),
        OracleAction::StartFresh
        | OracleAction::StartImportedCandidate
        | OracleAction::InvalidateFrom(_)
        | OracleAction::AttestPublication
        | OracleAction::Publish => None,
    }
}

fn lowered_lifecycle_action(lowered: &IntentLowering) -> Option<&OracleAction> {
    match lowered {
        IntentLowering::Action(action) => action.lifecycle_action(),
        IntentLowering::Rejected(_) => None,
    }
}

fn requested_assignment_action(
    tool: &str,
    arguments: &Value,
    before: &LifecycleOracle,
) -> Option<OracleAction> {
    if tool != "coordinator_submit"
        || arguments.get("outcome").and_then(Value::as_str) != Some("completed")
    {
        return None;
    }
    let current = before.observation().eligible_action()?.clone();
    (current.kind() == ActionKind::Author).then(|| OracleAction::record_completion(current))
}

fn exact_matrix_cell<'a>(
    matrix: &'a [LifecycleMatrixCase],
    selected: &OracleAction,
    replay_before: &LifecycleOracle,
    replayed_next: &Value,
) -> Option<&'a LifecycleMatrixCase> {
    let exact = replay_before.exact_matrix_case_for_compatibility(selected.clone());
    if exact.expected_next().observation().diagnostic_value() != *replayed_next {
        return None;
    }
    let exact_shape = matrix_transition_shape(&exact);
    let selected_action = oracle_action(selected).map(|(action, _, path)| (action, path));
    let selected_state = oracle_action_state(selected);
    let mut matches = matrix.iter().filter(|case| {
        oracle_action(case.action()).map(|(action, _, path)| (action, path)) == selected_action
            && oracle_action_state(case.action()) == selected_state
            && generation_relation(case) == generation_relation(&exact)
            && matrix_transition_shape(case) == exact_shape
    });
    let first = matches.next()?;
    matches.all(|candidate| candidate == first).then_some(first)
}

fn generation_relation(case: &LifecycleMatrixCase) -> Option<std::cmp::Ordering> {
    let before = case.before().observation().eligible_action()?.generation();
    let requested = assignment_action(case.action())?.generation();
    Some(requested.cmp(&before))
}

#[derive(Debug, PartialEq, Eq)]
struct MatrixTransitionShape {
    before: ObservationBehavior,
    revision_delta: i128,
    action: Option<(LifecycleAction, PathKind)>,
    result: Option<ResultClass>,
    rejection: Option<StableErrorCode>,
    next: ObservationBehavior,
    observation: ObservationBehavior,
}

fn matrix_transition_shape(case: &LifecycleMatrixCase) -> MatrixTransitionShape {
    MatrixTransitionShape {
        before: observation_behavior(&case.before().observation()),
        revision_delta: i128::from(case.expected_next().observation().lifecycle_revision())
            - i128::from(case.before().observation().lifecycle_revision()),
        action: oracle_action(case.action()).map(|(action, _, path)| (action, path)),
        result: transition_result_class(case),
        rejection: case.expected_rejection().map(|rejection| rejection.code()),
        next: observation_behavior(&case.expected_next().observation()),
        observation: observation_behavior(case.expected_observation()),
    }
}

#[derive(Debug, PartialEq, Eq)]
struct ObservationBehavior {
    stage: OracleStage,
    public_readback_stage: &'static str,
    eligible_action: Option<(
        OracleRole,
        ActionKind,
        OraclePath,
        WorkState,
        Option<PublicationAssignment>,
    )>,
    eligible_dependencies: Vec<OraclePath>,
    task_one: (bool, bool),
    task_two: (bool, bool),
    task_two_readiness: TaskReadiness,
    reservation: ReservationState,
    invalidated_paths: Vec<OraclePath>,
    cursor_effect: CursorEffect,
    last_error: Option<StableErrorCode>,
}

fn observation_behavior(observation: &PublicObservation) -> ObservationBehavior {
    let task_one = observation.task_one();
    let task_two = observation.task_two();
    ObservationBehavior {
        stage: observation.stage(),
        public_readback_stage: observation.public_readback_stage(),
        eligible_action: observation.eligible_action().map(|action| {
            (
                action.role(),
                action.kind(),
                action.path(),
                action.state(),
                action.publication_assignment(),
            )
        }),
        eligible_dependencies: observation.eligible_dependencies().to_vec(),
        task_one: (
            task_one.implementation_accepted(),
            task_one.review_accepted(),
        ),
        task_two: (
            task_two.implementation_accepted(),
            task_two.review_accepted(),
        ),
        task_two_readiness: observation.task_two_readiness(),
        reservation: observation.reservation(),
        invalidated_paths: observation.invalidated_paths().to_vec(),
        cursor_effect: observation.cursor_effect(),
        last_error: observation.last_error(),
    }
}

fn oracle_action_state(action: &OracleAction) -> Option<WorkState> {
    assignment_action(action).map(EligibleAction::state)
}

fn derive_authority_mode(
    authored_arguments: &serde_json::Map<String, Value>,
    arguments: &serde_json::Map<String, Value>,
    client_workspace: &str,
    ledger_entry: Option<&ReplayedAssignmentLedgerEntry>,
    ledger_ambiguous: bool,
    before: &LifecycleOracle,
) -> Option<AuthorityMode> {
    if ledger_ambiguous || ledger_entry.is_some_and(|entry| client_workspace != entry.workspace) {
        return Some(AuthorityMode::WrongWorkspace);
    }
    let authority = arguments
        .get("correction")
        .and_then(Value::as_object)
        .unwrap_or(arguments);
    let authored_authority = authored_arguments
        .get("correction")
        .and_then(Value::as_object)
        .unwrap_or(authored_arguments);
    let Some(path) = authority.get("path").and_then(Value::as_str) else {
        return Some(AuthorityMode::Authorized);
    };
    let Some(generation) = authority.get("generation").and_then(Value::as_u64) else {
        return Some(AuthorityMode::Authorized);
    };
    let Some(_context) = authority.get("context_digest").and_then(Value::as_str) else {
        return Some(AuthorityMode::Authorized);
    };
    let ledger_entry = ledger_entry?;
    let path_source = authored_authority
        .get("path")
        .and_then(|value| reference_source(value, "-path"));
    let context_source = authored_authority
        .get("context_digest")
        .and_then(|value| reference_source(value, "-context"));
    let current = ledger_entry.source.as_str();
    let action_key_matches = before.observation().eligible_action().is_none_or(|action| {
        action.path().normalized() == ledger_entry.path && action.kind() == ledger_entry.action_kind
    });
    if path_source != Some(current)
        || context_source != Some(current)
        || path != ledger_entry.path
        || !action_key_matches
    {
        return Some(AuthorityMode::WrongAssignmentKey);
    }
    if generation != ledger_entry.generation {
        return Some(AuthorityMode::StaleGeneration);
    }
    Some(AuthorityMode::Authorized)
}

#[cfg(test)]
fn derive_authority_mode_from_authored_sources(
    arguments: &serde_json::Map<String, Value>,
) -> Option<AuthorityMode> {
    let value = Value::Object(arguments.clone());
    let authority = value.get("correction").unwrap_or(&value);
    let Some(path) = authority.get("path") else {
        return Some(AuthorityMode::Authorized);
    };
    let Some(generation) = authority.get("generation") else {
        return Some(AuthorityMode::Authorized);
    };
    let Some(context) = authority.get("context_digest") else {
        return Some(AuthorityMode::Authorized);
    };
    let path_source = reference_source(path, "-path");
    let generation_source = reference_source(generation, "-generation");
    let context_source = reference_source(context, "-context");
    match (path_source, generation_source, context_source) {
        (Some(path), Some(generation), Some(context)) if path == context && path == generation => {
            Some(AuthorityMode::Authorized)
        }
        (Some(path), Some(generation), Some(context)) if path == context && path != generation => {
            Some(AuthorityMode::StaleGeneration)
        }
        (Some(_), Some(_), Some(_)) => Some(AuthorityMode::WrongAssignmentKey),
        (_, _, None) if context.as_str().is_some_and(is_canonical_digest) => {
            Some(AuthorityMode::WrongAssignmentKey)
        }
        (None, None, None)
            if path.as_str().and_then(OraclePath::normalize).is_some()
                && generation.as_u64().is_some()
                && context.as_str().is_some_and(is_canonical_digest) =>
        {
            Some(AuthorityMode::WrongAssignmentKey)
        }
        _ => None,
    }
}

fn reference_source<'a>(value: &'a Value, suffix: &str) -> Option<&'a str> {
    value
        .get("$ref")
        .and_then(Value::as_str)
        .and_then(|reference| reference.strip_suffix(suffix))
}

fn is_canonical_digest(value: &str) -> bool {
    value.strip_prefix("sha256:").is_some_and(|hex| {
        hex.len() == 64
            && hex
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    })
}

fn expected_result_class(
    transition: &LifecycleMatrixCase,
    authority: AuthorityMode,
) -> Option<ResultClass> {
    match authority {
        AuthorityMode::Authorized => transition_result_class(transition),
        AuthorityMode::StaleGeneration => Some(ResultClass::StaleGeneration),
        AuthorityMode::WrongWorkspace => Some(ResultClass::AuthorizationDenied),
        AuthorityMode::WrongAssignmentKey => Some(ResultClass::CoordinationRejected),
    }
}

fn transition_result_class(transition: &LifecycleMatrixCase) -> Option<ResultClass> {
    if transition.expected_result().is_some() {
        return Some(ResultClass::Success);
    }
    match transition.expected_rejection()?.code() {
        StableErrorCode::CoordinationRejected => Some(ResultClass::CoordinationRejected),
        StableErrorCode::StaleGeneration => Some(ResultClass::StaleGeneration),
        StableErrorCode::AuthorizationDenied => Some(ResultClass::AuthorizationDenied),
    }
}

fn call_effect_matches(
    contract: PublicCallContract<'_>,
    result: ResultClass,
    target: Option<PathKind>,
) -> bool {
    match (result, contract.state_effect()) {
        (
            ResultClass::Success,
            StateEffect::Readback {
                tool, arguments, ..
            },
        ) => tool == "coordinator_status" && target.is_some() && arguments.get("path").is_some(),
        (
            ResultClass::CoordinationRejected
            | ResultClass::StaleGeneration
            | ResultClass::AuthorizationDenied,
            StateEffect::Unchanged,
        ) => true,
        _ => false,
    }
}

fn readback_matches_transition(
    contract: PublicCallContract<'_>,
    transition: &LifecycleMatrixCase,
    target: Option<PathKind>,
    normalized_expectation: Option<&Value>,
) -> bool {
    let Some(target) = target else {
        return false;
    };
    let target = oracle_path_from_generated(target).normalized();
    let required_full_readback_fields = [
        "/structuredContent/workspace",
        "/structuredContent/scope/planning",
        "/structuredContent/scope/actions",
        "/structuredContent/scope/findings",
        "/structuredContent/scope/git_evidence",
        "/structuredContent/scope/generated_operation",
        "/structuredContent/scope/publication",
    ];
    let contradictory_full_readback_value = contract.assertions().iter().any(|assertion| {
        let Assertion::PointerEquals {
            pointer,
            value: Some(_),
            capture: None,
        } = assertion
        else {
            return false;
        };
        pointer != "/structuredContent/scope/scope"
            && pointer != "/structuredContent/scope/lifecycle_stage"
            && required_full_readback_fields
                .iter()
                .any(|root| pointer == root || pointer.starts_with(&format!("{root}/")))
    });
    let has_exact_object_keys = |pointer: &str, expected: &[&str]| {
        contract.assertions().iter().any(|assertion| {
            let Assertion::ObjectKeys {
                pointer: actual_pointer,
                keys,
            } = assertion
            else {
                return false;
            };
            actual_pointer == pointer
                && keys.iter().map(String::as_str).eq(expected.iter().copied())
        })
    };
    normalized_expectation.is_some()
        && !contradictory_full_readback_value
        && has_exact_object_keys("/structuredContent", &["scope", "workspace"])
        && has_exact_object_keys(
            "/structuredContent/scope",
            &[
                "actions",
                "findings",
                "generated_operation",
                "git_evidence",
                "lifecycle_stage",
                "planning",
                "publication",
                "scope",
            ],
        )
        && contract.readback_only()
        && contract.tool() == "coordinator_status"
        && contract.expected() == ExpectedResult::Success
        && contract.arguments().get("path").and_then(Value::as_str) == Some(target)
        && contract.assertions().iter().any(|assertion| {
            assertion.pointer_equals_literal("/structuredContent/scope/scope")
                == Some(&json!(target))
        })
        && contract.assertions().iter().any(|assertion| {
            assertion.pointer_equals_literal("/structuredContent/scope/lifecycle_stage")
                == Some(&json!(
                    transition.expected_observation().public_readback_stage()
                ))
        })
        && required_full_readback_fields.iter().all(|pointer| {
            contract
                .assertions()
                .iter()
                .any(|assertion| assertion.is_pointer_present(pointer))
        })
        && matches!(contract.state_effect(), StateEffect::None)
}

const fn oracle_path_from_generated(path: PathKind) -> OraclePath {
    match path {
        PathKind::Project => OraclePath::Project,
        PathKind::Initiative => OraclePath::Initiative,
        PathKind::Sequence => OraclePath::Sequence,
        PathKind::Cycle => OraclePath::Cycle,
        PathKind::FirstTask => OraclePath::TaskOne,
        PathKind::SecondTask => OraclePath::TaskTwo,
    }
}

fn classify_raw_result(expected: ExpectedResult, assertions: &[Assertion]) -> Option<ResultClass> {
    match expected {
        ExpectedResult::Success => assertions
            .iter()
            .any(|assertion| assertion.is_pointer_present("/structuredContent"))
            .then_some(ResultClass::Success),
        ExpectedResult::ToolError => {
            let mut code = None;
            for assertion in assertions {
                if let Some(candidate) = assertion.tool_error_code()
                    && code.replace(candidate).is_some()
                {
                    return None;
                }
            }
            match code? {
                "coordination_rejected" => Some(ResultClass::CoordinationRejected),
                "stale_generation" => Some(ResultClass::StaleGeneration),
                "authorization_denied" => Some(ResultClass::AuthorizationDenied),
                _ => None,
            }
        }
        ExpectedResult::ProtocolError | ExpectedResult::ProcessExit | ExpectedResult::Timeout => {
            None
        }
    }
}

fn oracle_action(action: &OracleAction) -> Option<(LifecycleAction, Role, PathKind)> {
    let fixed = |action, role, path| Some((action, role, path));
    match action {
        OracleAction::StartFresh => fixed(
            LifecycleAction::FreshStart,
            Role::Coordinator,
            PathKind::Project,
        ),
        OracleAction::StartImportedCandidate => fixed(
            LifecycleAction::ImportedCandidateStart,
            Role::Coordinator,
            PathKind::Project,
        ),
        OracleAction::Reserve(inner) => fixed(
            LifecycleAction::Reserve,
            oracle_role(inner.role()),
            oracle_path(inner.path()),
        ),
        OracleAction::Reseed(inner) => fixed(
            LifecycleAction::Reseed,
            oracle_role(inner.role()),
            oracle_path(inner.path()),
        ),
        OracleAction::RecordCompletion(inner) => fixed(
            LifecycleAction::RecordCompletion,
            oracle_role(inner.role()),
            oracle_path(inner.path()),
        ),
        OracleAction::Complete(inner) => fixed(
            if inner.publication_assignment() == Some(PublicationAssignment::AuthorizedPublication)
            {
                LifecycleAction::Publish
            } else {
                LifecycleAction::Complete
            },
            oracle_role(inner.role()),
            oracle_path(inner.path()),
        ),
        OracleAction::AcceptReview(inner) => fixed(
            LifecycleAction::AcceptReview,
            oracle_role(inner.role()),
            oracle_path(inner.path()),
        ),
        OracleAction::RequestCorrection(inner) => fixed(
            LifecycleAction::RequestCorrection,
            oracle_role(inner.role()),
            oracle_path(inner.path()),
        ),
        OracleAction::ReturnAssignment(inner) => fixed(
            LifecycleAction::ReturnAssignment,
            oracle_role(inner.role()),
            oracle_path(inner.path()),
        ),
        OracleAction::InvalidateFrom(path) => fixed(
            LifecycleAction::Invalidate,
            Role::Coordinator,
            oracle_path(*path),
        ),
        OracleAction::AttestPublication => fixed(
            LifecycleAction::AttestPublication,
            Role::Coordinator,
            PathKind::Project,
        ),
        OracleAction::Publish => fixed(
            LifecycleAction::Publish,
            Role::Coordinator,
            PathKind::Project,
        ),
    }
}

const fn oracle_stage(stage: OracleStage) -> Stage {
    match stage {
        OracleStage::NotStarted => Stage::NotStarted,
        OracleStage::AuthoredPlanning => Stage::AuthoredPlanning,
        OracleStage::PlanningReview => Stage::PlanningReview,
        OracleStage::Implementation => Stage::Implementation,
        OracleStage::TaskReview => Stage::TaskReview,
        OracleStage::HolisticReview => Stage::HolisticReview,
        OracleStage::PublicationEligible => Stage::PublicationEligible,
        OracleStage::Published => Stage::Published,
    }
}

const fn oracle_role(role: OracleRole) -> Role {
    match role {
        OracleRole::Coordinator => Role::Coordinator,
        OracleRole::Worker => Role::Worker,
        OracleRole::Reviewer => Role::Reviewer,
    }
}

const fn oracle_path(path: OraclePath) -> PathKind {
    match path {
        OraclePath::Project => PathKind::Project,
        OraclePath::Initiative => PathKind::Initiative,
        OraclePath::Sequence => PathKind::Sequence,
        OraclePath::Cycle => PathKind::Cycle,
        OraclePath::TaskOne => PathKind::FirstTask,
        OraclePath::TaskTwo => PathKind::SecondTask,
    }
}

fn authored_tuples(axes: GeneratedLifecycleAxes) -> Vec<AuthoredLifecycleTuple> {
    let mut tuples = Vec::new();
    let mut values = Axis::ALL.map(|axis| AxisValue::all_for(axis)[0]);
    enumerate_authored(axes, 0, &mut values, &mut tuples);
    tuples
}

fn authored_completions(
    axes: GeneratedLifecycleAxes,
    pair: CrossAxisPair,
) -> Vec<AuthoredLifecycleTuple> {
    authored_tuples(axes)
        .into_iter()
        .filter(|tuple| {
            tuple.values().contains(&pair.left()) && tuple.values().contains(&pair.right())
        })
        .collect()
}

#[cfg(test)]
pub(super) fn completion_evaluations_for_test(
    pair: CrossAxisPair,
    inputs: &CompatibilityInputs,
) -> Vec<(AuthoredLifecycleTuple, CompatibilityResult)> {
    authored_completions(GeneratedLifecycleAxes::new(inputs.seed), pair)
        .into_iter()
        .map(|authored| {
            let result = evaluate_authored_tuple(&authored, inputs);
            (authored, result)
        })
        .collect()
}

fn enumerate_authored(
    axes: GeneratedLifecycleAxes,
    position: usize,
    values: &mut [AxisValue; 6],
    tuples: &mut Vec<AuthoredLifecycleTuple>,
) {
    let Some(axis) = Axis::ALL.get(position).copied() else {
        tuples.push(
            axes.author(*values)
                .expect("closed inventory always authors in axis order"),
        );
        return;
    };
    for value in AxisValue::all_for(axis) {
        values[position] = *value;
        enumerate_authored(axes, position + 1, values, tuples);
    }
}

fn validate_inventories(inventory: &PairInventories) -> Result<(), CompatibilityBuildError> {
    let required_witnesses = inventory
        .required_witnesses
        .iter()
        .copied()
        .collect::<BTreeMap<_, _>>();
    let mut classifications = BTreeMap::<CrossAxisPair, usize>::new();
    for pair in &inventory.required_pairs {
        *classifications.entry(*pair).or_default() += 1;
        let Some(witness) = required_witnesses.get(pair) else {
            return Err(CompatibilityBuildError::RequiredPairWithoutWitness(*pair));
        };
        if !witness.values().contains(&pair.left()) || !witness.values().contains(&pair.right()) {
            return Err(CompatibilityBuildError::RequiredPairWithoutWitness(*pair));
        }
    }
    for excluded in &inventory.excluded_pairs {
        *classifications.entry(excluded.pair).or_default() += 1;
        if excluded.compatible_completion.is_some() {
            return Err(CompatibilityBuildError::DoubleClassifiedPair(excluded.pair));
        }
    }
    for pair in all_cross_axis_pairs() {
        match classifications.get(&pair).copied().unwrap_or(0) {
            0 => return Err(CompatibilityBuildError::UnclassifiedPair(pair)),
            1 => {}
            _ => return Err(CompatibilityBuildError::DoubleClassifiedPair(pair)),
        }
    }
    Ok(())
}

fn render_report(inventory: &PairInventories) -> String {
    let mut report = String::new();
    report.push_str("compatible\n");
    for case in &inventory.compatible_cases {
        write_tuple(&mut report, case.authored().values());
        writeln!(
            report,
            "|{}|{}|{}",
            case.prefix().family().as_str(),
            case.prefix().ordinal(),
            case.prefix().id()
        )
        .expect("writing to String cannot fail");
    }
    report.push_str("required\n");
    for (pair, witness) in &inventory.required_witnesses {
        write_pair(&mut report, *pair);
        report.push('|');
        write_tuple(&mut report, witness.values());
        report.push('\n');
    }
    report.push_str("excluded\n");
    for excluded in &inventory.excluded_pairs {
        write_pair(&mut report, excluded.pair);
        write!(
            report,
            "|{}|{}|{}|",
            excluded.reason.predicate(),
            excluded.reason.as_str(),
            excluded.completion_count
        )
        .expect("writing to String cannot fail");
        write_tuple(&mut report, excluded.reason_witness.values());
        report.push('\n');
    }
    report
}

fn write_pair(output: &mut String, pair: CrossAxisPair) {
    write_axis_value(output, pair.left());
    output.push('|');
    write_axis_value(output, pair.right());
}

fn write_tuple(output: &mut String, values: &[AxisValue; 6]) {
    for (index, value) in values.iter().copied().enumerate() {
        if index > 0 {
            output.push('|');
        }
        write_axis_value(output, value);
    }
}

fn write_axis_value(output: &mut String, value: AxisValue) {
    let (axis, value) = match value {
        AxisValue::LifecycleAction(value) => ("lifecycle_action", value.as_str()),
        AxisValue::Role(value) => ("role", value.as_str()),
        AxisValue::Stage(value) => ("stage", value.as_str()),
        AxisValue::PathKind(value) => ("path_kind", value.as_str()),
        AxisValue::AuthorityMode(value) => ("authority_mode", value.as_str()),
        AxisValue::ResultClass(value) => ("result_class", value.as_str()),
    };
    write!(output, "{axis}={value}").expect("writing to String cannot fail");
}

const fn action(cell: CapabilityCell) -> LifecycleAction {
    action_from_values(cell.axis_values())
}

const fn action_from_values(values: [AxisValue; 6]) -> LifecycleAction {
    let AxisValue::LifecycleAction(action) = values[0] else {
        unreachable!()
    };
    action
}

#[cfg(test)]
impl CompatibilityInputs {
    pub(super) fn remove_axis_value_for_test(&mut self, value: AxisValue) {
        self.cells.retain(|cell| !cell.values.contains(&value));
    }

    pub(super) fn reverse_for_test(&mut self) {
        self.cells.reverse();
    }
}
