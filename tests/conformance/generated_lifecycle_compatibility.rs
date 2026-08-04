use std::{collections::BTreeMap, fmt::Write};

use serde_json::{Value, json};

use super::{
    generated_lifecycle_model::{
        AuthoredLifecycleCapability, AuthoredLifecycleTuple, AuthorityMode, Axis, AxisValue,
        CompatibilityResult, CompatibleLifecycleCase, CrossAxisPair, FrozenSeed,
        GeneratedLifecycleAxes, Incompatibility, LifecycleAction, PathKind,
        PublicSetupAvailability, ResultClass, Role, Stage, TemplateFamily, TemplatePrefix,
        all_cross_axis_pairs,
    },
    generated_lifecycle_templates::{
        CapabilityCell, GeneratedTemplates, GenerationError, generated_templates,
    },
    lifecycle_oracle::{
        ActionKind, EligibleAction, IntentLowering, LifecycleAction as OracleAction,
        LifecycleMatrixCase, LifecycleOracle, OracleStage, Path as OraclePath,
        PublicationAssignment, Role as OracleRole, StableErrorCode, lower_mcp_intent,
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
    CompatibleAxisValueWithoutAvailableCapability(AxisValue),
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
    result_contract_matches: bool,
    readback_closes: bool,
    request_shape: Value,
    oracle_before: LifecycleOracle,
    selected_action: Option<OracleAction>,
    matrix_transition: Option<LifecycleMatrixCase>,
}

impl StaticCompatibilityCell {
    fn exact_matrix_prestate_matches(&self) -> bool {
        self.matrix_transition
            .as_ref()
            .is_some_and(|transition| transition.before() == &self.oracle_before)
    }

    fn exact_matrix_action_matches(&self) -> bool {
        let (Some(selected), Some(transition)) = (&self.selected_action, &self.matrix_transition)
        else {
            return false;
        };
        oracle_action(selected).map(|(action, _, _)| action)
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
        let (Some(transition), Some(selected), Some(authority_mode)) = (
            &self.matrix_transition,
            &self.selected_action,
            self.authority_mode,
        ) else {
            return false;
        };
        let canonical = self
            .oracle_before
            .exact_matrix_case_for_compatibility(selected.clone());
        transition.expected_result() == canonical.expected_result()
            && transition.expected_rejection() == canonical.expected_rejection()
            && self.result_class == expected_result_class(transition, authority_mode)
    }

    fn static_request_is_complete(&self) -> bool {
        self.request_shape.get("tool").is_some_and(Value::is_string)
            && self
                .request_shape
                .get("arguments")
                .is_some_and(Value::is_object)
            && self.selected_action.is_some()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CompatibilityInputs {
    seed: FrozenSeed,
    cells: Vec<StaticCompatibilityCell>,
    authored_capabilities: Vec<AuthoredLifecycleCapability>,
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
    authored_capabilities: Vec<AuthoredLifecycleCapability>,
    available_capabilities: Vec<AuthoredLifecycleCapability>,
    deferred_capabilities: Vec<AuthoredLifecycleCapability>,
    required_pairs: Vec<CrossAxisPair>,
    required_witnesses: Vec<(CrossAxisPair, AuthoredLifecycleTuple)>,
    excluded_pairs: Vec<ExcludedPair>,
    report_bytes: Vec<u8>,
}

impl PairInventories {
    pub(super) fn compatible_cases(&self) -> &[CompatibleLifecycleCase] {
        &self.compatible_cases
    }

    pub(super) fn authored_capabilities(&self) -> &[AuthoredLifecycleCapability] {
        &self.authored_capabilities
    }

    pub(super) fn available_capabilities(&self) -> &[AuthoredLifecycleCapability] {
        &self.available_capabilities
    }

    pub(super) fn deferred_capabilities(&self) -> &[AuthoredLifecycleCapability] {
        &self.deferred_capabilities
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

pub(super) fn derive_pair_inventories_from(
    inputs: CompatibilityInputs,
) -> Result<PairInventories, CompatibilityBuildError> {
    let axes = GeneratedLifecycleAxes::new(inputs.seed);
    let authored_capabilities = inputs.authored_capabilities.clone();
    let available_capabilities = authored_capabilities
        .iter()
        .filter(|capability| capability.public_setup() == PublicSetupAvailability::Available)
        .cloned()
        .collect::<Vec<_>>();
    let deferred_capabilities = authored_capabilities
        .iter()
        .filter(|capability| {
            capability.public_setup() == PublicSetupAvailability::DeferredPlanningFinding
        })
        .cloned()
        .collect::<Vec<_>>();
    let mut compatible_cases = Vec::new();
    for authored in authored_tuples(axes) {
        if let Ok(compatible) = evaluate_authored_tuple(&authored, &inputs) {
            compatible_cases.push(compatible);
        }
    }

    for axis in Axis::ALL {
        for value in AxisValue::all_for(axis) {
            let is_available = available_capabilities
                .iter()
                .any(|capability| capability.authored().values().contains(value));
            let is_deferred = deferred_capabilities
                .iter()
                .any(|capability| capability.authored().values().contains(value));
            let is_compatible = compatible_cases
                .iter()
                .any(|case| case.authored().values().contains(value));
            if !is_available && !is_deferred || is_available && !is_compatible {
                return Err(CompatibilityBuildError::AxisValueWithoutCompatibleWitness(
                    *value,
                ));
            }
            if is_compatible && !is_available {
                return Err(
                    CompatibilityBuildError::CompatibleAxisValueWithoutAvailableCapability(*value),
                );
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
        authored_capabilities,
        available_capabilities,
        deferred_capabilities,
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
            cell.result_contract_matches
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
        .filter(|cell| cell.readback_closes && cell.static_request_is_complete())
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
    let mut authored_capabilities = Vec::new();
    let axes = GeneratedLifecycleAxes::new(FrozenSeed::from_compatibility());
    for template in templates.families() {
        let requires_unavailable_public_planning_finding = template
            .scenario()
            .document()
            .steps()
            .iter()
            .any(|step| step.id() == "request-correction-call");
        for (index, (capability, prefix)) in template
            .capabilities()
            .iter()
            .copied()
            .zip(template.prefixes())
            .enumerate()
        {
            let prefix_identity = TemplatePrefix::from_compatibility(
                template.family(),
                index + 1,
                prefix.document().id(),
            );
            let authored = axes
                .author(capability.axis_values())
                .expect("capability cells retain the canonical closed-axis order");
            let public_setup = if requires_unavailable_public_planning_finding {
                PublicSetupAvailability::DeferredPlanningFinding
            } else {
                PublicSetupAvailability::Available
            };
            authored_capabilities.push(AuthoredLifecycleCapability::from_authored_definition(
                authored,
                prefix_identity.clone(),
                capability.call_id(),
                public_setup,
            ));
            if public_setup == PublicSetupAvailability::DeferredPlanningFinding {
                continue;
            }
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
            let static_case = derive_static_case(prefix, capability.call_id()).ok_or(
                CompatibilityBuildError::OracleCellMissing {
                    family: template.family(),
                    action: action(capability),
                },
            )?;
            let lowered = lower_mcp_intent(
                request_contract.tool(),
                &static_case.lowering_arguments,
                &static_case.before,
            );
            let transition = static_case.selected_action.as_ref().map(|selected| {
                static_case
                    .before
                    .exact_matrix_case_for_compatibility(selected.clone())
            });
            let prestate_certified = transition.as_ref().is_none_or(|transition| {
                transition.is_self_consistent() && transition.before() == &static_case.before
            });
            let selected_oracle_action = static_case.selected_action.clone();
            let derived = static_case.selected_action.as_ref().and_then(oracle_action);
            let lowered_action = derived.map(|(action, _, _)| action);
            let request_role = derived.map(|(_, role, _)| role);
            let target_kind = derived.map(|(_, _, path)| path);
            let authority = Some(static_case.authority_mode);
            let authority_preserves_action = match static_case.authority_mode {
                AuthorityMode::Authorized => match &lowered {
                    IntentLowering::Action(_) => {
                        lowered_lifecycle_action(&lowered) == selected_oracle_action.as_ref()
                    }
                    IntentLowering::Rejected(rejection) => {
                        rejection.stable_rejection().is_some()
                            && rejection.requested_lifecycle_action()
                                == selected_oracle_action.as_ref()
                    }
                },
                AuthorityMode::StaleGeneration => matches!(
                    &lowered,
                    IntentLowering::Rejected(rejection)
                        if rejection.stable_rejection().is_some_and(|stable| {
                            stable.code() == StableErrorCode::StaleGeneration
                        }) && rejection.requested_lifecycle_action()
                            == selected_oracle_action.as_ref()
                ),
                AuthorityMode::WrongWorkspace | AuthorityMode::WrongAssignmentKey => {
                    explicit_lifecycle_action(&lowered).as_ref() == selected_oracle_action.as_ref()
                }
            };
            let action_certified = transition.as_ref().is_some_and(|transition| {
                oracle_action(transition.action()).map(|(action, _, _)| action) == lowered_action
            });
            let role_certified = transition.as_ref().is_some_and(|transition| {
                oracle_action(transition.action()).map(|(_, role, _)| role) == request_role
            });
            let result_class = transition.as_ref().and_then(|transition| {
                expected_result_class(transition, static_case.authority_mode)
            });
            let result_certified = transition
                .as_ref()
                .is_some_and(LifecycleMatrixCase::is_self_consistent);
            let result_contract_matches = result_certified
                && classify_expected_result_contract(
                    request_contract.expected(),
                    request_contract.assertions(),
                ) == result_class
                && result_class.is_some_and(|result| {
                    call_effect_matches(request_contract, result, target_kind)
                });
            let readback_closes = transition.as_ref().is_some_and(|transition| {
                readback_contract_closes(readback_contract, transition, target_kind)
            });
            let oracle_stage = oracle_stage(static_case.before.observation().stage());
            let values = capability.axis_values();
            let cell = StaticCompatibilityCell {
                values,
                family: template.family(),
                prefix: prefix_identity,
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
                result_contract_matches,
                readback_closes,
                request_shape: json!({
                    "tool": request_contract.tool(),
                    "arguments": request_contract.arguments(),
                }),
                oracle_before: static_case.before,
                selected_action: static_case.selected_action,
                matrix_transition: transition,
            };
            cells.push(cell);
        }
    }
    Ok(CompatibilityInputs {
        seed: FrozenSeed::from_compatibility(),
        cells,
        authored_capabilities,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct StaticAssignmentFact {
    workspace: String,
    path: String,
    action_kind: ActionKind,
    action_label: &'static str,
    generation: u64,
    path_reference: String,
    generation_reference: String,
    context_reference: String,
}

impl StaticAssignmentFact {
    fn is_complete(&self) -> bool {
        !self.workspace.is_empty()
            && !self.path.is_empty()
            && !self.path_reference.is_empty()
            && !self.generation_reference.is_empty()
            && !self.context_reference.is_empty()
            && matches!(
                self.action_label,
                "author"
                    | "planning_review"
                    | "implement"
                    | "task_review"
                    | "correct"
                    | "holistic_review"
                    | "initiative_sprawl_review"
                    | "semver_classification"
                    | "generated_planning_snapshot"
                    | "authorized_publication"
            )
            && self.generation > 0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum StaticReferenceFact {
    AssignmentPath(usize),
    AssignmentGeneration(usize),
    AssignmentContext(usize),
    Cursor(u64),
    Authorization(usize),
    Workspace(String),
    Opaque,
}

#[derive(Debug, Default)]
struct StaticReferenceLedger {
    assignments: Vec<StaticAssignmentFact>,
    references: BTreeMap<String, StaticReferenceFact>,
}

impl StaticReferenceLedger {
    fn register_assignment(
        &mut self,
        workspace: &str,
        action: &EligibleAction,
        declarations: &[super::scenario_model::Capture],
    ) -> Option<()> {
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
        if generation.id() != format!("{source}-generation")
            || context.id() != format!("{source}-context")
        {
            return None;
        }
        let fact = StaticAssignmentFact {
            workspace: workspace.to_owned(),
            path: action.path().normalized().to_owned(),
            action_kind: action.kind(),
            action_label: action.publication_assignment().map_or_else(
                || action_kind_label(action.kind()),
                publication_assignment_label,
            ),
            generation: action.generation(),
            path_reference: path.id().to_owned(),
            generation_reference: generation.id().to_owned(),
            context_reference: context.id().to_owned(),
        };
        if !fact.is_complete() {
            return None;
        }
        let index = self.assignments.len();
        for (reference, source) in [
            (
                fact.path_reference.clone(),
                StaticReferenceFact::AssignmentPath(index),
            ),
            (
                fact.generation_reference.clone(),
                StaticReferenceFact::AssignmentGeneration(index),
            ),
            (
                fact.context_reference.clone(),
                StaticReferenceFact::AssignmentContext(index),
            ),
        ] {
            if self.references.insert(reference, source).is_some() {
                return None;
            }
        }
        self.assignments.push(fact);
        Some(())
    }

    fn register_other(
        &mut self,
        declarations: &[super::scenario_model::Capture],
        authored_arguments: &serde_json::Map<String, Value>,
        oracle: &LifecycleOracle,
        request_workspace: &str,
    ) -> Option<()> {
        for declaration in declarations {
            if self.references.contains_key(declaration.id()) {
                continue;
            }
            let fact = if declaration
                .pointer()
                .ends_with("/expected_workspace_cursor")
            {
                StaticReferenceFact::Cursor(oracle.allocation_cursor()?)
            } else if declaration.pointer().ends_with("/authorization") {
                let reference = authored_arguments.get("path").and_then(capture_reference)?;
                let StaticReferenceFact::AssignmentPath(index) = self.references.get(reference)?
                else {
                    return None;
                };
                if self.assignment(*index)?.workspace != request_workspace {
                    return None;
                }
                StaticReferenceFact::Authorization(*index)
            } else if declaration.pointer().ends_with("/actor_workspace") {
                StaticReferenceFact::Workspace(request_workspace.to_owned())
            } else {
                StaticReferenceFact::Opaque
            };
            if self
                .references
                .insert(declaration.id().to_owned(), fact)
                .is_some()
            {
                return None;
            }
        }
        Some(())
    }

    fn assignment(&self, index: usize) -> Option<&StaticAssignmentFact> {
        self.assignments.get(index)
    }
}

#[derive(Debug)]
struct StaticCase {
    before: LifecycleOracle,
    lowering_arguments: Value,
    selected_action: Option<OracleAction>,
    authority_mode: AuthorityMode,
    assignment_facts: Vec<StaticAssignmentFact>,
}

fn derive_static_case(prefix: &ValidatedScenario, call_id: &str) -> Option<StaticCase> {
    derive_static_case_in_workspace(prefix, call_id, "fixture-workspace/matrix")
}

#[derive(Debug, Clone)]
pub(super) struct GeneratedAssignmentKeyInput {
    pub(super) repository: String,
    pub(super) path: String,
    pub(super) action: &'static str,
    pub(super) generation: u64,
    pub(super) context_reference: String,
}

#[derive(Debug, Clone)]
pub(super) struct GeneratedOracleInputs {
    pub(super) oracle: LifecycleOracle,
    pub(super) assignment_keys: Vec<GeneratedAssignmentKeyInput>,
    pub(super) authority_mode: AuthorityMode,
}

pub(super) fn generated_oracle_before_execution(
    prefix: &ValidatedScenario,
    call_id: &str,
    fixture_workspace: &str,
) -> Option<GeneratedOracleInputs> {
    derive_static_case_in_workspace(prefix, call_id, fixture_workspace).map(|case| {
        GeneratedOracleInputs {
            oracle: case.before,
            authority_mode: case.authority_mode,
            assignment_keys: case
                .assignment_facts
                .into_iter()
                .map(|fact| GeneratedAssignmentKeyInput {
                    repository: fact.workspace,
                    path: fact.path,
                    action: fact.action_label,
                    generation: fact.generation,
                    context_reference: fact.context_reference,
                })
                .collect(),
        }
    })
}

fn derive_static_case_in_workspace(
    prefix: &ValidatedScenario,
    call_id: &str,
    fixture_workspace: &str,
) -> Option<StaticCase> {
    let repository = prefix.document().repositories().first()?;
    let authority = prefix.import_authority(repository.id()).cloned();
    let mut oracle = LifecycleOracle::initial_for_fixture_authority(fixture_workspace, authority);
    let mut execution_bindings = BTreeMap::<String, Vec<String>>::new();
    let mut reference_ledger = StaticReferenceLedger::default();
    for step in prefix.document().steps() {
        let Some(contract) = step.public_call_contract() else {
            continue;
        };
        if contract.readback_only() {
            continue;
        }
        let arguments = statically_materialize_value(
            &Value::Object(contract.arguments().clone()),
            &reference_ledger,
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
        let before = if contract.expected() == ExpectedResult::Success
            && contract.tool() == "admin_correct"
            && arguments
                .pointer("/correction/operation")
                .and_then(Value::as_str)
                == Some("reopen_accepted")
        {
            oracle
                .clone()
                .into_generated_one_task_correction_prestate()?
        } else {
            oracle.clone()
        };
        let lowered = lower_mcp_intent(contract.tool(), &arguments, &before);
        if step.id() == call_id {
            let selected_action = explicit_lifecycle_action(&lowered);
            let argument_object = arguments.as_object()?;
            let ledger_ambiguous = execution_bindings
                .get(&request_workspace)
                .is_some_and(|owners| owners.len() > 1);
            let authority_mode = match selected_action.as_ref() {
                Some(selected) => derive_static_authority_mode(
                    contract.arguments(),
                    argument_object,
                    &request_workspace,
                    &reference_ledger,
                    ledger_ambiguous,
                    selected,
                )?,
                None => AuthorityMode::Authorized,
            };
            return Some(StaticCase {
                before,
                lowering_arguments: arguments,
                selected_action,
                authority_mode,
                assignment_facts: reference_ledger.assignments.clone(),
            });
        }
        if contract.expected() == ExpectedResult::Success
            && let IntentLowering::Action(action) = &lowered
            && let Some(effect) = action.mutation_effect()
            && let Some(next) = oracle.clone().apply_mutation_effect(effect)
        {
            oracle = next;
        }
        if contract.expected() == ExpectedResult::Success
            && contract.tool() == "coordinator_next"
            && let Some(action) = oracle.observation().eligible_action()
        {
            reference_ledger.register_assignment(
                &request_workspace,
                action,
                contract.captures(),
            )?;
        }
        reference_ledger.register_other(
            contract.captures(),
            contract.arguments(),
            &oracle,
            &request_workspace,
        )?;
    }
    None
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

const fn publication_assignment_label(assignment: PublicationAssignment) -> &'static str {
    match assignment {
        PublicationAssignment::InitiativeSprawlReview => "initiative_sprawl_review",
        PublicationAssignment::SemverClassification => "semver_classification",
        PublicationAssignment::GeneratedPlanningSnapshot => "generated_planning_snapshot",
        PublicationAssignment::AuthorizedPublication => "authorized_publication",
    }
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

fn statically_materialize_value(
    authored: &Value,
    ledger: &StaticReferenceLedger,
    oracle: &LifecycleOracle,
) -> Option<Value> {
    match authored {
        Value::Object(object) if object.len() == 1 && object.contains_key("$ref") => {
            let reference = object.get("$ref")?.as_str()?;
            static_reference_value(reference, ledger, oracle)
        }
        Value::Object(object) => object
            .iter()
            .map(|(key, value)| {
                Some((
                    key.clone(),
                    statically_materialize_value(value, ledger, oracle)?,
                ))
            })
            .collect::<Option<_>>()
            .map(Value::Object),
        Value::Array(items) => items
            .iter()
            .map(|value| statically_materialize_value(value, ledger, oracle))
            .collect::<Option<_>>()
            .map(Value::Array),
        _ => Some(authored.clone()),
    }
}

fn static_reference_value(
    reference: &str,
    ledger: &StaticReferenceLedger,
    oracle: &LifecycleOracle,
) -> Option<Value> {
    if let Some(fact) = ledger.references.get(reference) {
        return match fact {
            StaticReferenceFact::AssignmentPath(index) => {
                Some(json!(ledger.assignment(*index)?.path))
            }
            StaticReferenceFact::AssignmentGeneration(index) => {
                Some(json!(ledger.assignment(*index)?.generation))
            }
            StaticReferenceFact::AssignmentContext(index) => {
                Some(json!(ledger.assignment(*index)?.context_reference))
            }
            StaticReferenceFact::Cursor(cursor) => Some(json!(cursor)),
            StaticReferenceFact::Authorization(index) => {
                let assignment = ledger.assignment(*index)?;
                Some(json!({
                    "path": assignment.path,
                    "generation": assignment.generation,
                    "context_digest": assignment.context_reference,
                }))
            }
            StaticReferenceFact::Workspace(workspace) => Some(json!(workspace)),
            StaticReferenceFact::Opaque => Some(json!(reference)),
        };
    }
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
    Some(json!(reference))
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

fn capture_reference(value: &Value) -> Option<&str> {
    value.get("$ref").and_then(Value::as_str)
}

fn assignment_matches_selected_action(
    assignment: &StaticAssignmentFact,
    selected: &OracleAction,
) -> bool {
    if let Some(action) = assignment_action(selected) {
        return assignment.path == action.path().normalized()
            && assignment.action_kind == action.kind();
    }
    matches!(selected, OracleAction::InvalidateFrom(path) if assignment.path == path.normalized())
}

fn derive_static_authority_mode(
    authored_arguments: &serde_json::Map<String, Value>,
    lowering_arguments: &serde_json::Map<String, Value>,
    client_workspace: &str,
    ledger: &StaticReferenceLedger,
    ledger_ambiguous: bool,
    selected: &OracleAction,
) -> Option<AuthorityMode> {
    let authored = authority_arguments(authored_arguments);
    let lowering = authority_arguments(lowering_arguments);
    let Some(path) = lowering.get("path").and_then(Value::as_str) else {
        return Some(AuthorityMode::Authorized);
    };
    let Some(generation) = lowering.get("generation").and_then(Value::as_u64) else {
        return Some(AuthorityMode::Authorized);
    };
    let Some(context) = authored.get("context_digest") else {
        return Some(AuthorityMode::Authorized);
    };
    if ledger_ambiguous {
        return Some(AuthorityMode::WrongWorkspace);
    }
    let path_reference = authored.get("path").and_then(capture_reference);
    let generation_reference = authored.get("generation").and_then(capture_reference);
    let context_reference = capture_reference(context);
    let path_assignment = path_reference
        .and_then(|reference| ledger.references.get(reference))
        .and_then(|fact| match fact {
            StaticReferenceFact::AssignmentPath(index) => ledger.assignment(*index),
            _ => None,
        });
    let context_assignment = context_reference
        .and_then(|reference| ledger.references.get(reference))
        .and_then(|fact| match fact {
            StaticReferenceFact::AssignmentContext(index) => ledger.assignment(*index),
            _ => None,
        });
    if path_assignment
        .into_iter()
        .chain(context_assignment)
        .any(|assignment| assignment.workspace != client_workspace)
    {
        return Some(AuthorityMode::WrongWorkspace);
    }
    let (Some(path_assignment), Some(context_assignment)) = (path_assignment, context_assignment)
    else {
        return Some(AuthorityMode::WrongAssignmentKey);
    };
    if path_assignment != context_assignment
        || path_assignment.path != path
        || !assignment_matches_selected_action(path_assignment, selected)
    {
        return Some(AuthorityMode::WrongAssignmentKey);
    }
    let generation_assignment = generation_reference
        .and_then(|reference| ledger.references.get(reference))
        .and_then(|fact| match fact {
            StaticReferenceFact::AssignmentGeneration(index) => ledger.assignment(*index),
            _ => None,
        });
    if generation_assignment != Some(path_assignment) || path_assignment.generation != generation {
        return Some(AuthorityMode::StaleGeneration);
    }
    Some(AuthorityMode::Authorized)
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

fn readback_contract_closes(
    contract: PublicCallContract<'_>,
    transition: &LifecycleMatrixCase,
    target: Option<PathKind>,
) -> bool {
    let Some(target) = target else {
        return false;
    };
    full_readback_contract(contract, Some(target))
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
                pointer: asserted_pointer,
                keys,
            } = assertion
            else {
                return false;
            };
            asserted_pointer == pointer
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

fn classify_expected_result_contract(
    expected: ExpectedResult,
    assertions: &[Assertion],
) -> Option<ResultClass> {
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
    report.push_str("deferred\n");
    for capability in &inventory.deferred_capabilities {
        write_tuple(&mut report, capability.authored().values());
        writeln!(
            report,
            "|{}|{}|{}|{}|{}",
            capability.prefix().family().as_str(),
            capability.prefix().ordinal(),
            capability.prefix().id(),
            capability.call_id(),
            capability
                .public_setup()
                .deferral_reason()
                .expect("deferred capability has one stable reason")
        )
        .expect("writing to String cannot fail");
    }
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
        self.authored_capabilities
            .retain(|capability| !capability.authored().values().contains(&value));
    }

    pub(super) fn reverse_for_test(&mut self) {
        self.cells.reverse();
    }
}
