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
        ActionKind, EligibleAction, FixtureRequestAuthority, IntentLowering,
        LifecycleAction as OracleAction, LifecycleMatrixCase, LifecycleOracle,
        LifecycleRequestOutcome, OracleStage, Path as OraclePath, PublicationAssignment,
        Role as OracleRole, StableErrorCode, lower_mcp_intent,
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
    materialized_replay: Option<MaterializedReplayRecord>,
    matrix_transition: Option<LifecycleMatrixCase>,
    record_closed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct MaterializedReplayRecord {
    request: Value,
    client_workspace: String,
    assignment: Option<MaterializedAssignmentRecord>,
    ledger_workspace: String,
    authority_mode: AuthorityMode,
    before: LifecycleOracle,
    selected_action: Option<OracleAction>,
    after: LifecycleOracle,
    raw_result: Option<ResultClass>,
    normalized_readback: Value,
    readback_contract_closed: bool,
}

impl StaticCompatibilityCell {
    fn exact_matrix_prestate_matches(&self) -> bool {
        matches!(
            (&self.materialized_replay, &self.matrix_transition),
            (Some(record), Some(transition)) if transition.before() == &record.before
        )
    }

    fn exact_matrix_action_matches(&self) -> bool {
        let (Some(record), Some(transition)) = (&self.materialized_replay, &self.matrix_transition)
        else {
            return false;
        };
        record
            .selected_action
            .as_ref()
            .and_then(oracle_action)
            .map(|(action, _, _)| action)
            == oracle_action(transition.action()).map(|(action, _, _)| action)
            && oracle_action(transition.action()).map(|(action, _, _)| action)
                == self.lowered_action
    }

    fn exact_matrix_role_matches(&self) -> bool {
        self.matrix_transition.as_ref().is_some_and(|transition| {
            oracle_action(transition.action()).map(|(_, role, _)| role) == self.request_role
        })
    }

    fn exact_matrix_result_matches(&self) -> bool {
        let (Some(record), Some(transition), Some(selected)) = (
            &self.materialized_replay,
            &self.matrix_transition,
            self.materialized_replay
                .as_ref()
                .and_then(|record| record.selected_action.as_ref()),
        ) else {
            return false;
        };
        let canonical = record
            .before
            .exact_matrix_case_for_compatibility(selected.clone());
        transition.expected_result() == canonical.expected_result()
            && transition.expected_rejection() == canonical.expected_rejection()
            && self.result_class == expected_result_class(transition, record.authority_mode)
            && match record.authority_mode {
                AuthorityMode::Authorized => record.after == *transition.expected_next(),
                AuthorityMode::StaleGeneration
                | AuthorityMode::WrongWorkspace
                | AuthorityMode::WrongAssignmentKey => record.after == record.before,
            }
    }

    fn materialized_readback_matches_matrix(&self) -> bool {
        let (Some(record), Some(transition)) = (&self.materialized_replay, &self.matrix_transition)
        else {
            return false;
        };
        let authority_error = match record.authority_mode {
            AuthorityMode::Authorized => None,
            AuthorityMode::StaleGeneration => Some(StableErrorCode::StaleGeneration),
            AuthorityMode::WrongWorkspace => Some(StableErrorCode::AuthorizationDenied),
            AuthorityMode::WrongAssignmentKey => Some(StableErrorCode::CoordinationRejected),
        };
        record.normalized_readback
            == transition.normalized_readback_for_compatibility(
                record.request["tool"].as_str().unwrap_or_default(),
                &record.request["arguments"],
                Some(&record.ledger_workspace),
                authority_error,
            )
    }

    fn authoritative_record_is_closed(&self) -> bool {
        let Some(record) = self.materialized_replay.as_ref() else {
            return false;
        };
        record.request.get("tool").is_some_and(Value::is_string)
            && record
                .request
                .get("arguments")
                .is_some_and(Value::is_object)
            && !record.client_workspace.is_empty()
            && record
                .assignment
                .as_ref()
                .is_none_or(MaterializedAssignmentRecord::is_complete)
            && record.selected_action.is_some()
            && record.raw_result.is_some()
            && record.readback_contract_closed
            && record.normalized_readback.is_object()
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

    pub(super) fn mutate_matrix_expected_result_for_test(
        &mut self,
        family: TemplateFamily,
        action: LifecycleAction,
    ) -> usize {
        self.mutate_matrix_cases_for_test(family, action, |case| {
            case.mutate_expected_result_for_test();
        })
    }

    pub(super) fn replace_matrix_before_for_test(
        &mut self,
        family: TemplateFamily,
        action: LifecycleAction,
        before: LifecycleOracle,
    ) -> usize {
        self.mutate_matrix_cases_for_test(family, action, |case| {
            case.replace_before_for_test(before.clone());
        })
    }

    pub(super) fn mutate_matrix_lifecycle_revision_for_test(
        &mut self,
        family: TemplateFamily,
        action: LifecycleAction,
    ) -> usize {
        self.mutate_matrix_cases_for_test(family, action, |case| {
            case.mutate_before_lifecycle_revision_for_test();
        })
    }

    pub(super) fn mutate_matrix_assignment_generation_for_test(
        &mut self,
        family: TemplateFamily,
        action: LifecycleAction,
    ) -> usize {
        self.mutate_matrix_cases_for_test(family, action, |case| {
            case.mutate_before_assignment_generation_for_test();
        })
    }

    pub(super) fn mutate_matrix_role_for_test(
        &mut self,
        family: TemplateFamily,
        action: LifecycleAction,
        role: super::lifecycle_oracle::Role,
    ) -> usize {
        self.mutate_matrix_cases_for_test(family, action, |case| {
            case.mutate_assignment_role_for_test(role);
        })
    }

    pub(super) fn mutate_materialized_readback_for_test(
        &mut self,
        family: TemplateFamily,
        action: LifecycleAction,
    ) -> usize {
        let mut mutations = 0;
        for cell in self
            .cells
            .iter_mut()
            .filter(|cell| cell.family == family && cell.lowered_action == Some(action))
        {
            if let Some(record) = cell.materialized_replay.as_mut() {
                record.normalized_readback["eligible_dependencies"] =
                    json!(["P01/I01/S01/C01/T99"]);
                mutations += 1;
            }
        }
        mutations
    }

    fn mutate_matrix_cases_for_test(
        &mut self,
        family: TemplateFamily,
        action: LifecycleAction,
        mut mutate: impl FnMut(&mut LifecycleMatrixCase),
    ) -> usize {
        let mut mutations = 0;
        for cell in self
            .cells
            .iter_mut()
            .filter(|cell| cell.family == family && cell.lowered_action == Some(action))
        {
            if let Some(case) = cell.matrix_transition.as_mut() {
                mutate(case);
                mutations += 1;
            }
        }
        mutations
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
    derive_pair_inventories_from(build_compatibility_inputs(generated_templates()?)?)
}

#[cfg(test)]
pub(super) fn compatibility_inputs_for_test() -> Result<CompatibilityInputs, CompatibilityBuildError>
{
    build_compatibility_inputs(generated_templates()?)
}

#[cfg(test)]
pub(super) fn compatibility_inputs_from_templates_for_test(
    templates: GeneratedTemplates,
) -> Result<CompatibilityInputs, CompatibilityBuildError> {
    build_compatibility_inputs(templates)
}

#[cfg(test)]
pub(super) fn derive_authority_mode_for_test(
    arguments: &serde_json::Map<String, Value>,
    request_client: &str,
    readback_client: &str,
    ledger_workspace: &str,
) -> Option<AuthorityMode> {
    let _ = arguments;
    let _ = readback_client;
    if request_client != ledger_workspace {
        return Some(AuthorityMode::WrongWorkspace);
    }
    Some(AuthorityMode::Authorized)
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
                && cell.exact_matrix_prestate_matches()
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
                && cell.exact_matrix_action_matches()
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
                && cell.exact_matrix_role_matches()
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
                && cell.exact_matrix_result_matches()
                && cell.result_class == Some(result_class)
                && cell.values[5] == AxisValue::ResultClass(result_class)
        })
        .collect::<Vec<_>>();
    if result_cells.is_empty() {
        return Err(Incompatibility::ResultMismatch);
    }
    let selected = result_cells
        .into_iter()
        .filter(|cell| {
            cell.readback_closes
                && cell.materialized_readback_matches_matrix()
                && cell.record_closed
        })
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
                materialize_replay_record(prefix, capability.call_id(), capability.readback_id())
                    .ok_or(CompatibilityBuildError::OracleCellMissing {
                    family: template.family(),
                    action: action(capability),
                })?;
            let actual_lowered = lower_mcp_intent(
                request_contract.tool(),
                &replay.request["arguments"],
                &replay.before,
            );
            let transition = replay.selected_action.as_ref().map(|selected| {
                replay
                    .before
                    .exact_matrix_case_for_compatibility(selected.clone())
            });
            let prestate_certified = transition.as_ref().is_none_or(|transition| {
                transition.is_self_consistent() && transition.before() == &replay.before
            });
            let selected_oracle_action = replay.selected_action.clone();
            let derived = replay.selected_action.as_ref().and_then(oracle_action);
            let lowered_action = derived.map(|(action, _, _)| action);
            let request_role = derived.map(|(_, role, _)| role);
            let target_kind = derived.map(|(_, _, path)| path);
            let authority = Some(replay.authority_mode);
            let authority_preserves_action = match replay.authority_mode {
                AuthorityMode::Authorized => match &actual_lowered {
                    IntentLowering::Action(_) => {
                        lowered_lifecycle_action(&actual_lowered) == selected_oracle_action.as_ref()
                    }
                    IntentLowering::Rejected(rejection) => {
                        rejection.stable_rejection().is_some()
                            && rejection.requested_lifecycle_action()
                                == selected_oracle_action.as_ref()
                    }
                },
                AuthorityMode::StaleGeneration => matches!(
                    &actual_lowered,
                    IntentLowering::Rejected(rejection)
                        if rejection.stable_rejection().is_some_and(|stable| {
                            stable.code() == StableErrorCode::StaleGeneration
                        }) && rejection.requested_lifecycle_action()
                            == selected_oracle_action.as_ref()
                ),
                AuthorityMode::WrongWorkspace | AuthorityMode::WrongAssignmentKey => {
                    explicit_lifecycle_action(&actual_lowered).as_ref()
                        == selected_oracle_action.as_ref()
                }
            };
            let action_certified = transition.as_ref().is_some_and(|transition| {
                oracle_action(transition.action()).map(|(action, _, _)| action) == lowered_action
            });
            let role_certified = transition.as_ref().is_some_and(|transition| {
                oracle_action(transition.action()).map(|(_, role, _)| role) == request_role
            });
            let result_class = transition
                .as_ref()
                .and_then(|transition| expected_result_class(transition, replay.authority_mode));
            let result_certified = transition
                .as_ref()
                .is_some_and(LifecycleMatrixCase::is_self_consistent);
            let raw_result_matches = result_certified
                && replay.raw_result == result_class
                && result_class.is_some_and(|result| {
                    call_effect_matches(request_contract, result, target_kind)
                });
            let authority_error = match replay.authority_mode {
                AuthorityMode::Authorized => None,
                AuthorityMode::StaleGeneration => Some(StableErrorCode::StaleGeneration),
                AuthorityMode::WrongWorkspace => Some(StableErrorCode::AuthorizationDenied),
                AuthorityMode::WrongAssignmentKey => Some(StableErrorCode::CoordinationRejected),
            };
            let matrix_readback = transition.as_ref().map(|transition| {
                transition.normalized_readback_for_compatibility(
                    request_contract.tool(),
                    &replay.request["arguments"],
                    Some(&replay.ledger_workspace),
                    authority_error,
                )
            });
            let readback_closes = transition.as_ref().is_some_and(|transition| {
                readback_matches_transition(
                    readback_contract,
                    transition,
                    target_kind,
                    &replay.normalized_readback,
                    matrix_readback.as_ref(),
                )
            });
            let oracle_stage = oracle_stage(replay.before.observation().stage());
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
                materialized_replay: Some(replay),
                matrix_transition: transition,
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

#[derive(Debug, Clone, PartialEq, Eq)]
struct MaterializedAssignmentRecord {
    workspace: String,
    path: String,
    action_kind: ActionKind,
    generation: u64,
    context_digest: String,
}

impl MaterializedAssignmentRecord {
    fn is_complete(&self) -> bool {
        !self.workspace.is_empty()
            && !self.path.is_empty()
            && is_canonical_digest(&self.context_digest)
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

#[derive(Debug, Default)]
struct MaterializedAssignmentLedger {
    by_workspace_and_context: BTreeMap<(String, String), MaterializedAssignmentRecord>,
}

impl MaterializedAssignmentLedger {
    fn insert(&mut self, record: MaterializedAssignmentRecord) -> Option<()> {
        let key = (record.workspace.clone(), record.context_digest.clone());
        match self.by_workspace_and_context.get(&key) {
            Some(existing) if existing != &record => None,
            Some(_) => Some(()),
            None => {
                self.by_workspace_and_context.insert(key, record);
                Some(())
            }
        }
    }

    fn get(&self, workspace: &str, context_digest: &str) -> Option<&MaterializedAssignmentRecord> {
        self.by_workspace_and_context
            .get(&(workspace.to_owned(), context_digest.to_owned()))
    }

    fn find_context(&self, context_digest: &str) -> Option<&MaterializedAssignmentRecord> {
        let mut matches = self
            .by_workspace_and_context
            .values()
            .filter(|record| record.context_digest == context_digest);
        let first = matches.next()?;
        matches.all(|candidate| candidate == first).then_some(first)
    }

    fn find_action(
        &self,
        workspace: &str,
        action: &EligibleAction,
    ) -> Option<&MaterializedAssignmentRecord> {
        self.by_workspace_and_context.values().find(|record| {
            record.workspace == workspace
                && record.path == action.path().normalized()
                && record.action_kind == action.kind()
                && record.generation == action.generation()
        })
    }
}

fn materialize_replay_record(
    prefix: &ValidatedScenario,
    call_id: &str,
    readback_id: &str,
) -> Option<MaterializedReplayRecord> {
    let repository = prefix.document().repositories().first()?;
    let authority = prefix.import_authority(repository.id()).cloned();
    let mut oracle =
        LifecycleOracle::initial_for_fixture_authority("fixture-workspace/matrix", authority);
    let mut captures = BTreeMap::<String, Value>::new();
    let mut execution_bindings = BTreeMap::<String, Vec<String>>::new();
    let mut assignment_ledger = MaterializedAssignmentLedger::default();
    let mut replay: Option<MaterializedReplayRecord> = None;
    for step in prefix.document().steps() {
        let Some(contract) = step.public_call_contract() else {
            continue;
        };
        if contract.readback_only() {
            if step.id() == readback_id {
                let mut record = replay?;
                record.readback_contract_closed = full_readback_contract(
                    contract,
                    record
                        .selected_action
                        .as_ref()
                        .and_then(oracle_action)
                        .map(|(_, _, path)| path),
                );
                return Some(record);
            }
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
        let before = oracle.clone();
        let lowered = lower_mcp_intent(contract.tool(), &arguments, &before);
        if step.id() == call_id {
            let selected_action = explicit_lifecycle_action(&lowered);
            let argument_object = arguments.as_object()?;
            let ledger_ambiguous = execution_bindings
                .get(&request_workspace)
                .is_some_and(|owners| owners.len() > 1);
            let authority_mode = match selected_action.as_ref() {
                Some(selected) => derive_authority_mode(
                    argument_object,
                    &request_workspace,
                    &assignment_ledger,
                    ledger_ambiguous,
                    selected,
                )?,
                None => AuthorityMode::Authorized,
            };
            let assignment = materialized_request_assignment(argument_object, &assignment_ledger);
            let ledger_workspace = assignment.as_ref().map_or_else(
                || request_workspace.clone(),
                |record| record.workspace.clone(),
            );
            let raw_result = classify_raw_result(contract.expected(), contract.assertions());
            let (after, normalized_readback) = materialized_call_outcome(
                &before,
                contract.tool(),
                &arguments,
                authority_mode,
                &ledger_workspace,
            )
            .unwrap_or_else(|| (before.clone(), json!({})));
            oracle = after.clone();
            replay = Some(MaterializedReplayRecord {
                request: json!({"tool": contract.tool(), "arguments": arguments.clone()}),
                client_workspace: request_workspace.clone(),
                assignment,
                ledger_workspace,
                authority_mode,
                before: before.clone(),
                selected_action,
                after,
                raw_result,
                normalized_readback,
                readback_contract_closed: false,
            });
        } else if contract.expected() == ExpectedResult::Success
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
            materialized_assignment_record(&request_workspace, action, contract.captures())
        } else {
            None
        };
        if let Some(entry) = captured_assignment.as_ref() {
            assignment_ledger.insert(entry.clone())?;
        }
        publish_materialized_captures(
            &mut captures,
            contract.captures(),
            &oracle,
            &lowered,
            &request_workspace,
            captured_assignment.as_ref(),
            &assignment_ledger,
        );
    }
    None
}

fn materialized_assignment_record(
    workspace: &str,
    action: &EligibleAction,
    declarations: &[super::scenario_model::Capture],
) -> Option<MaterializedAssignmentRecord> {
    let path = declarations
        .iter()
        .find(|capture| capture.pointer() == "/structuredContent/path")?;
    let generation = declarations
        .iter()
        .find(|capture| capture.pointer() == "/structuredContent/generation")?;
    let context = declarations
        .iter()
        .find(|capture| capture.pointer() == "/structuredContent/context_digest")?;
    let source = path.id().strip_suffix("-path")?;
    (generation.id() == format!("{source}-generation")
        && context.id() == format!("{source}-context"))
    .then(|| MaterializedAssignmentRecord {
        workspace: workspace.to_owned(),
        path: action.path().normalized().to_owned(),
        action_kind: action.kind(),
        generation: action.generation(),
        context_digest: materialized_context_digest(workspace, action),
    })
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
                .or_else(|| materialized_fixture_reference(reference, oracle))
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

fn materialized_fixture_reference(reference: &str, oracle: &LifecycleOracle) -> Option<Value> {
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
        return None;
    }
    Some(json!(format!("fixture-value:{reference}")))
}

fn publish_materialized_captures(
    captures: &mut BTreeMap<String, Value>,
    declarations: &[super::scenario_model::Capture],
    after: &LifecycleOracle,
    lowered: &IntentLowering,
    request_workspace: &str,
    captured_assignment: Option<&MaterializedAssignmentRecord>,
    assignment_ledger: &MaterializedAssignmentLedger,
) {
    let action = match lowered {
        IntentLowering::Action(action) => action.lifecycle_action().and_then(assignment_action),
        IntentLowering::Rejected(_) => None,
    };
    let after_observation = after.observation();
    let eligible = after_observation.eligible_action().or(action);
    for declaration in declarations {
        let pointer = declaration.pointer();
        let value = if captured_assignment.is_some() && pointer == "/structuredContent/path" {
            captured_assignment.map(|entry| json!(entry.path))
        } else if captured_assignment.is_some() && pointer == "/structuredContent/generation" {
            captured_assignment.map(|entry| json!(entry.generation))
        } else if captured_assignment.is_some() && pointer == "/structuredContent/context_digest" {
            captured_assignment.map(|entry| json!(entry.context_digest))
        } else if pointer.ends_with("/path") {
            eligible.map(|action| json!(action.path().normalized()))
        } else if pointer.ends_with("/generation") {
            eligible.map(|action| json!(action.generation()))
        } else if pointer.ends_with("/expected_workspace_cursor") {
            Some(json!(after.allocation_cursor().unwrap_or(0)))
        } else if pointer.ends_with("/authorization") {
            eligible
                .and_then(|action| assignment_ledger.find_action(request_workspace, action))
                .map(|entry| {
                    json!({
                        "path": entry.path,
                        "generation": entry.generation,
                        "context_digest": entry.context_digest,
                    })
                })
        } else if pointer.ends_with("/actor_workspace") {
            Some(json!(request_workspace))
        } else {
            Some(json!(format!("fixture-value:{}", declaration.id())))
        };
        if let Some(value) = value {
            captures.insert(declaration.id().to_owned(), value);
        }
    }
}

fn materialized_context_digest(workspace: &str, action: &EligibleAction) -> String {
    let mut lanes = [
        0xcbf2_9ce4_8422_2325_u64,
        0x8422_2325_cbf2_9ce4_u64,
        0x9e37_79b9_7f4a_7c15_u64,
        0x517c_c1b7_2722_0a95_u64,
    ];
    let material = format!(
        "{workspace}|{}|{:?}|{}",
        action.path().normalized(),
        action.kind(),
        action.generation()
    );
    for (index, byte) in material.bytes().enumerate() {
        for (lane_index, lane) in lanes.iter_mut().enumerate() {
            *lane ^= u64::from(byte).wrapping_add((index + lane_index) as u64);
            *lane = lane.wrapping_mul(0x0000_0100_0000_01b3_u64);
            *lane ^= lane.rotate_left(13 + lane_index as u32);
        }
    }
    format!(
        "sha256:{:016x}{:016x}{:016x}{:016x}",
        lanes[0], lanes[1], lanes[2], lanes[3]
    )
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

fn explicit_lifecycle_action(lowered: &IntentLowering) -> Option<OracleAction> {
    match lowered {
        IntentLowering::Action(action) => action.lifecycle_action().cloned(),
        IntentLowering::Rejected(rejection) if rejection.stable_rejection().is_some() => {
            rejection.requested_lifecycle_action().cloned()
        }
        IntentLowering::Rejected(_) => None,
    }
}

fn authority_arguments(
    arguments: &serde_json::Map<String, Value>,
) -> &serde_json::Map<String, Value> {
    arguments
        .get("correction")
        .and_then(Value::as_object)
        .unwrap_or(arguments)
}

fn materialized_request_assignment(
    arguments: &serde_json::Map<String, Value>,
    ledger: &MaterializedAssignmentLedger,
) -> Option<MaterializedAssignmentRecord> {
    let context_digest = authority_arguments(arguments)
        .get("context_digest")?
        .as_str()?;
    ledger.find_context(context_digest).cloned()
}

fn assignment_matches_selected_action(
    assignment: &MaterializedAssignmentRecord,
    selected: &OracleAction,
) -> bool {
    if let Some(action) = assignment_action(selected) {
        return assignment.path == action.path().normalized()
            && assignment.action_kind == action.kind();
    }
    matches!(selected, OracleAction::InvalidateFrom(path) if assignment.path == path.normalized())
}

fn derive_authority_mode(
    arguments: &serde_json::Map<String, Value>,
    client_workspace: &str,
    ledger: &MaterializedAssignmentLedger,
    ledger_ambiguous: bool,
    selected: &OracleAction,
) -> Option<AuthorityMode> {
    let authority = authority_arguments(arguments);
    let Some(path) = authority.get("path").and_then(Value::as_str) else {
        return Some(AuthorityMode::Authorized);
    };
    let Some(generation) = authority.get("generation").and_then(Value::as_u64) else {
        return Some(AuthorityMode::Authorized);
    };
    let Some(context_digest) = authority.get("context_digest").and_then(Value::as_str) else {
        return Some(AuthorityMode::Authorized);
    };
    if ledger_ambiguous {
        return Some(AuthorityMode::WrongWorkspace);
    }
    if let Some(other) = ledger.find_context(context_digest)
        && other.workspace != client_workspace
    {
        return Some(AuthorityMode::WrongWorkspace);
    }
    let Some(assignment) = ledger.get(client_workspace, context_digest) else {
        return Some(AuthorityMode::WrongAssignmentKey);
    };
    if assignment.context_digest != context_digest
        || assignment.path != path
        || !assignment_matches_selected_action(assignment, selected)
    {
        return Some(AuthorityMode::WrongAssignmentKey);
    }
    if assignment.generation != generation {
        return Some(AuthorityMode::StaleGeneration);
    }
    Some(AuthorityMode::Authorized)
}

fn materialized_call_outcome(
    before: &LifecycleOracle,
    tool: &str,
    arguments: &Value,
    authority: AuthorityMode,
    ledger_workspace: &str,
) -> Option<(LifecycleOracle, Value)> {
    let authority_error = match authority {
        AuthorityMode::Authorized => None,
        AuthorityMode::StaleGeneration => Some(StableErrorCode::StaleGeneration),
        AuthorityMode::WrongWorkspace => Some(StableErrorCode::AuthorizationDenied),
        AuthorityMode::WrongAssignmentKey => Some(StableErrorCode::CoordinationRejected),
    };
    if let Some(error) = authority_error {
        return Some((
            before.clone(),
            before.normalized_authority_rejection_readback_for_compatibility(
                tool,
                arguments,
                Some(ledger_workspace),
                error,
            ),
        ));
    }
    let expectation = before.prepare_request(tool, arguments, FixtureRequestAuthority::TestOwned);
    match expectation.outcome() {
        LifecycleRequestOutcome::Accepted {
            successor,
            readback,
            ..
        } => Some((
            successor.clone(),
            materialized_readback_value(readback.comparison_value(), ledger_workspace),
        )),
        LifecycleRequestOutcome::Rejected { readback, .. } => Some((
            before.clone(),
            materialized_readback_value(readback.comparison_value(), ledger_workspace),
        )),
        LifecycleRequestOutcome::Untracked => None,
    }
}

fn materialized_readback_value(mut value: Value, ledger_workspace: &str) -> Value {
    if value.get("reservation").is_some_and(Value::is_boolean) {
        value["assignment_workspace"] = json!(ledger_workspace);
    }
    value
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
    actual_normalized_readback: &Value,
    normalized_expectation: Option<&Value>,
) -> bool {
    let Some(target) = target else {
        return false;
    };
    let generated_target = target;
    let exact_normalized_readback =
        normalized_expectation.is_some_and(|expectation| expectation == actual_normalized_readback);
    full_readback_contract(contract, Some(generated_target))
        && exact_normalized_readback
        && contract.assertions().iter().any(|assertion| {
            assertion.pointer_equals_literal("/structuredContent/scope/lifecycle_stage")
                == Some(&json!(
                    transition.expected_observation().public_readback_stage()
                ))
        })
}

fn full_readback_contract(contract: PublicCallContract<'_>, target: Option<PathKind>) -> bool {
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
    !contradictory_full_readback_value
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
        && contract.arguments().get("format").and_then(Value::as_str) == Some("json")
        && contract.arguments().get("path").and_then(Value::as_str) == Some(target)
        && contract.assertions().iter().any(|assertion| {
            assertion.pointer_equals_literal("/structuredContent/scope/scope")
                == Some(&json!(target))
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
