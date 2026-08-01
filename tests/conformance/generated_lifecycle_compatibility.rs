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
        LifecycleAction as OracleAction, LifecycleMatrixCase, LifecycleOracle, OracleStage,
        Path as OraclePath, Role as OracleRole,
    },
    scenario_model::{Assertion, ExpectedResult},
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
    RequestMismatch {
        family: TemplateFamily,
        action: LifecycleAction,
    },
    OracleCellMissing {
        family: TemplateFamily,
        action: LifecycleAction,
    },
    RawResultMismatch {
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
    oracle_reachable: bool,
    request: Value,
    frozen_request: Value,
    lowered_action: LifecycleAction,
    request_role: Role,
    target_kind: PathKind,
    target_available: bool,
    authority_mode: AuthorityMode,
    authority_preserves_action: bool,
    result_class: ResultClass,
    raw_result_matches: bool,
    readback_closes: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CompatibilityInputs {
    seed: FrozenSeed,
    cells: Vec<StaticCompatibilityCell>,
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
        .filter(|cell| cell.oracle_reachable && cell.oracle_stage == stage)
        .collect::<Vec<_>>();
    if reachable.is_empty() {
        return Err(Incompatibility::UnreachablePreState);
    }
    let action_cells = reachable
        .into_iter()
        .filter(|cell| cell.request == cell.frozen_request && cell.lowered_action == action)
        .collect::<Vec<_>>();
    if action_cells.is_empty() {
        return Err(Incompatibility::ActionMismatch);
    }
    let role_cells = action_cells
        .into_iter()
        .filter(|cell| cell.request_role == role)
        .collect::<Vec<_>>();
    if role_cells.is_empty() {
        return Err(Incompatibility::RoleMismatch);
    }
    let target_cells = role_cells
        .into_iter()
        .filter(|cell| cell.target_available && cell.target_kind == path_kind)
        .collect::<Vec<_>>();
    if target_cells.is_empty() {
        return Err(Incompatibility::TargetUnavailable);
    }
    let authority_cells = target_cells
        .into_iter()
        .filter(|cell| cell.authority_preserves_action && cell.authority_mode == authority_mode)
        .collect::<Vec<_>>();
    if authority_cells.is_empty() {
        return Err(Incompatibility::AuthorityUnconstructible);
    }
    let result_cells = authority_cells
        .into_iter()
        .filter(|cell| cell.raw_result_matches && cell.result_class == result_class)
        .collect::<Vec<_>>();
    if result_cells.is_empty() {
        return Err(Incompatibility::ResultMismatch);
    }
    let selected = result_cells
        .into_iter()
        .filter(|cell| cell.readback_closes)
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
    let oracle_matrix = LifecycleOracle::closed_action_matrix();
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
            let readback_closes = prefix
                .document()
                .steps()
                .last()
                .is_some_and(|step| step.id() == capability.readback_id());
            if !readback_closes {
                return Err(CompatibilityBuildError::MissingReadback {
                    family: template.family(),
                    action: action(capability),
                });
            }
            let Some(request_contract) = call.mcp_call_contract() else {
                return Err(CompatibilityBuildError::MissingCall {
                    family: template.family(),
                    action: action(capability),
                });
            };
            if request_contract.client() != capability.client().id()
                || request_contract.tool() != capability.operation().tool()
            {
                return Err(CompatibilityBuildError::RequestMismatch {
                    family: template.family(),
                    action: action(capability),
                });
            }
            let result_class =
                classify_raw_result(request_contract.expected(), request_contract.assertions())
                    .ok_or(CompatibilityBuildError::RawResultMismatch {
                        family: template.family(),
                        action: action(capability),
                    })?;
            let values = capability.axis_values();
            if !values.contains(&AxisValue::ResultClass(result_class)) {
                return Err(CompatibilityBuildError::RawResultMismatch {
                    family: template.family(),
                    action: action(capability),
                });
            }
            let oracle_reachable = oracle_matrix
                .iter()
                .any(|case| oracle_cell_matches(case, capability));
            if !oracle_reachable {
                return Err(CompatibilityBuildError::OracleCellMissing {
                    family: template.family(),
                    action: action(capability),
                });
            }
            let request = json!({
                "tool": request_contract.tool(),
                "arguments": request_contract.arguments()
            });
            cells.push(StaticCompatibilityCell {
                values,
                family: template.family(),
                prefix: TemplatePrefix::from_compatibility(
                    template.family(),
                    index + 1,
                    prefix.document().id(),
                ),
                oracle_stage: stage(capability),
                oracle_reachable,
                frozen_request: request.clone(),
                request,
                lowered_action: action(capability),
                request_role: role(capability),
                target_kind: path_kind(capability),
                target_available: true,
                authority_mode: authority_mode(capability),
                authority_preserves_action: true,
                result_class,
                raw_result_matches: true,
                readback_closes,
            });
        }
    }
    Ok(CompatibilityInputs {
        seed: FrozenSeed::from_compatibility(),
        cells,
    })
}

fn classify_raw_result(expected: ExpectedResult, assertions: &[Assertion]) -> Option<ResultClass> {
    match expected {
        ExpectedResult::Success => Some(ResultClass::Success),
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

fn oracle_cell_matches(case: &LifecycleMatrixCase, capability: CapabilityCell) -> bool {
    let Some((action, role, _oracle_path_kind)) = oracle_action(case.action()) else {
        return false;
    };
    oracle_stage(case.before().observation().stage()) == stage(capability)
        && action == action_from_values(capability.axis_values())
        && role == role_from_values(capability.axis_values())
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
            LifecycleAction::Complete,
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

const fn role(cell: CapabilityCell) -> Role {
    role_from_values(cell.axis_values())
}

const fn stage(cell: CapabilityCell) -> Stage {
    let AxisValue::Stage(stage) = cell.axis_values()[2] else {
        unreachable!()
    };
    stage
}

const fn path_kind(cell: CapabilityCell) -> PathKind {
    path_from_values(cell.axis_values())
}

const fn authority_mode(cell: CapabilityCell) -> AuthorityMode {
    let AxisValue::AuthorityMode(authority) = cell.axis_values()[4] else {
        unreachable!()
    };
    authority
}

const fn action_from_values(values: [AxisValue; 6]) -> LifecycleAction {
    let AxisValue::LifecycleAction(action) = values[0] else {
        unreachable!()
    };
    action
}

const fn role_from_values(values: [AxisValue; 6]) -> Role {
    let AxisValue::Role(role) = values[1] else {
        unreachable!()
    };
    role
}

const fn path_from_values(values: [AxisValue; 6]) -> PathKind {
    let AxisValue::PathKind(path) = values[3] else {
        unreachable!()
    };
    path
}

#[cfg(test)]
impl CompatibilityInputs {
    pub(super) fn make_stage_unreachable_for_test(&mut self, stage: Stage) {
        for cell in self
            .cells
            .iter_mut()
            .filter(|cell| cell.oracle_stage == stage)
        {
            cell.oracle_reachable = false;
        }
    }

    pub(super) fn rewrite_request_action_for_test(
        &mut self,
        values: &[AxisValue; 6],
        action: LifecycleAction,
    ) {
        let cell = self.cell_mut(values);
        cell.request["tool"] = json!("changed-request");
        cell.lowered_action = action;
    }

    pub(super) fn rewrite_role_for_test(&mut self, values: &[AxisValue; 6], role: Role) {
        self.cell_mut(values).request_role = role;
    }

    pub(super) fn make_target_unavailable_for_test(&mut self, values: &[AxisValue; 6]) {
        self.cell_mut(values).target_available = false;
    }

    pub(super) fn rewrite_authority_for_test(&mut self, values: &[AxisValue; 6]) {
        self.cell_mut(values).authority_preserves_action = false;
    }

    pub(super) fn rewrite_result_for_test(&mut self, values: &[AxisValue; 6], result: ResultClass) {
        self.cell_mut(values).result_class = result;
    }

    pub(super) fn remove_readback_closure_for_test(&mut self, values: &[AxisValue; 6]) {
        self.cell_mut(values).readback_closes = false;
    }

    pub(super) fn remove_axis_value_for_test(&mut self, value: AxisValue) {
        self.cells.retain(|cell| !cell.values.contains(&value));
    }

    pub(super) fn reverse_for_test(&mut self) {
        self.cells.reverse();
    }

    fn cell_mut(&mut self, values: &[AxisValue; 6]) -> &mut StaticCompatibilityCell {
        self.cells
            .iter_mut()
            .find(|cell| &cell.values == values)
            .expect("exact compatibility cell")
    }
}
